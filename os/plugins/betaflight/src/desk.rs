//! The service's page: what is on it, and what a pressed row does. Nothing here talks to the flight controller: a press
//! changes a draft, and only a "Yes" on a page that lists everything makes a [`Task`].

use tg_air::{Air, Question};
use tg_plugin::{Page, Row};

use crate::backup_page::{
    self, backup_rows, full_question, interrupted_rows, kind, look_rows, next_piece, piece,
    plan_items, Kind, INTERRUPTED, RESTORE, RESTORE_YES,
};
use crate::list::{changes, place, Item};
use crate::profiles::Profiles;
use crate::rows::{number_rows, profile_row, row, says, spot_id, spot_row, vtx_rows};
use crate::state::{is_all_known, is_left, may_write, needs_backup, unfinished};
use crate::values::{is_name, shown, Rates, Spot, Values, Vtx, AXES};
use crate::work::{Edit, Full, Seen, Task};

/// Home shows 12 rows, the note among them.
const ITEMS: usize = 7;
/// Before MSP 1.45 small flight controllers had 3 rate profiles; since then all have 4.
const RATE_PROFILES: [u8; 2] = [3, 4];
const READ_ONLY: &str = "Battery limits: read only with this Betaflight version";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Vtx,
    Rates,
    RatesOf(usize),
    Pids,
    PidsOf(usize),
    Battery,
    Actions,
    Number(Spot),
    /// What is only shown.
    Look,
    Show(Kind),
    Backups,
}

#[derive(Clone, Debug, PartialEq)]
struct Asking {
    task: Task,
    items: Vec<Item>,
    /// Which of them are shown.
    from: usize,
    note: String,
    yes: &'static str,
    air: Option<Question>,
}

/// What the user has done so far.
#[derive(Clone, Debug, Default)]
pub struct Desk {
    path: Vec<Place>,
    /// Where a list longer than the page begins.
    from: usize,
    draft: Values,
    asking: Option<Asking>,
    /// For the note, until the next press.
    said: String,
    /// How the last order went wrong, shown until a flight controller is there again.
    lost: String,
    pub busy: bool,
}

/// A yes.
#[derive(Debug, PartialEq)]
pub struct Yes {
    pub task: Task,
    pub answered: Option<Question>,
}

impl Desk {
    /// Another flight controller, or none.
    pub fn clear(&mut self) {
        *self = Desk::default();
    }

    /// Another profile is active, by a switch or the stick menu: the draft and the question were about the last one.
    pub fn moved(&mut self) {
        (self.draft, self.asking) = (Values::default(), None);
        if !self.busy {
            self.said = "Active profile changed on the flight controller".into();
        }
    }

    /// How an order ended.
    /// `is_begun`: half of a change is there, and only finishing or restoring it goes on.
    pub fn done(&mut self, said: &Result<String, String>, is_begun: bool) {
        self.busy = false;
        if said.is_ok() || is_begun {
            self.draft = Values::default();
        }
        self.lost = said.clone().err().unwrap_or_default();
        self.said = said.clone().unwrap_or_else(|why| why);
    }

    /// A backup was compared: now the user sees what it would change.
    pub fn propose(&mut self, seen: &Seen, air: Air) {
        let Some((plan, craft)) = seen.plan.as_ref().zip(seen.craft.as_ref()) else {
            return;
        };
        self.asking = Some(Asking {
            task: Task::Full(Full::Restore(Box::new(plan.clone()))),
            items: plan_items(plan, &craft.identity),
            from: 0,
            note: RESTORE.into(),
            yes: RESTORE_YES,
            air: air.question(),
        });
    }

    fn wanted(&self, seen: &Seen) -> Values {
        let now = seen.craft.as_ref().map(|c| c.values.clone());
        now.unwrap_or_default().with(&self.draft)
    }

    fn open_changes(&self, seen: &Seen) -> Vec<Item> {
        let craft = seen.craft.as_ref();
        craft.map_or(vec![], |c| changes(c, &c.values, &self.draft))
    }

    // ---- presses

    pub fn pressed(&mut self, seen: &Seen, air: Air, name: &str, id: &str) -> Option<Yes> {
        if self.busy || seen.craft.is_none() {
            return None;
        }
        self.said.clear();
        if let Some(asking) = self.asking.clone() {
            return self.answer(asking, air, id);
        }
        let before = self.draft.clone();
        match id {
            "back" => {
                self.path.pop();
                self.from = 0;
            }
            "more" if matches!(self.path.last(), Some(Place::Show(_) | Place::Backups)) => {
                let all = match (self.path.last(), &seen.craft) {
                    (Some(Place::Show(kind)), Some(craft)) => {
                        backup_page::shown(&craft.look, *kind).len()
                    }
                    _ => seen.backups.len(),
                };
                self.from = next_piece(self.from, all);
            }
            "look" => self.path.push(Place::Look),
            "backups" => {
                (self.from, self.busy) = (0, true);
                self.path.push(Place::Backups);
                return Some(Yes {
                    task: Task::Full(Full::List),
                    answered: None,
                });
            }
            "vtx" => self.path.push(Place::Vtx),
            "rates" => self.path.push(Place::Rates),
            "pids" => self.path.push(Place::Pids),
            "battery" => self.path.push(Place::Battery),
            "actions" => self.path.push(Place::Actions),
            "name" => self.name(name),
            "write" | "save" | "put_back" | "finish" | "calibrate" | "restart" | "update_mode"
            | "backup" | "verify" | "end_restore" | "again" | "previous" => self.ask(seen, air, id),
            _ if id.starts_with("backup.") => self.ask(seen, air, id),
            "rate_profile" | "pid_profile" => self.profile(seen, air, id == "rate_profile"),
            "band" | "channel" | "power" | "pit" => self.vtx(seen, id),
            _ => match kind(id) {
                Some(kind) => {
                    self.from = 0;
                    self.path.push(Place::Show(kind));
                }
                None => self.numbers(seen, id),
            },
        }
        if self.draft != before {
            // said at the first press, not after all of them
            if let Err(why) = self.may_write(seen) {
                (self.draft, self.said) = (before, why);
            }
        }
        None
    }

    fn may_write(&self, seen: &Seen) -> Result<(), String> {
        may_write(seen.kept.as_ref(), seen.backed, &self.draft, false)
    }

    fn name(&mut self, name: &str) {
        match name {
            "" => self.said = "Enter \"New craft name\" above, then press".into(),
            name if is_name(name) => self.draft.name = Some(name.into()),
            _ => self.said = "Up to 16 characters, no accents, # or ?".into(),
        }
    }

    fn vtx(&mut self, seen: &Seen, what: &str) {
        let Some((craft, vtx)) = seen.craft.as_ref().zip(self.wanted(seen).vtx) else {
            return;
        };
        let bands = craft.bands.len() as u8;
        let has = |v: &Vtx| craft.mhz(v.band, v.channel) != 0;
        // the next one that the table has
        let next_band = |v: &Vtx| Vtx {
            band: v.band % bands.max(1) + 1,
            channel: v.channel.max(1),
            ..v.clone()
        };
        let next_channel = |v: &Vtx| Vtx {
            channel: v.channel % 8 + 1,
            ..v.clone()
        };
        let find = |step: &dyn Fn(&Vtx) -> Vtx| {
            std::iter::successors(Some(step(&vtx)), |v| Some(step(v)))
                .take(8)
                .find(|v| has(v))
        };
        let new = match what {
            "band" => find(&next_band),
            "channel" if vtx.band == 0 => None,
            "channel" => find(&next_channel),
            "power" if craft.powers.is_empty() => None,
            "power" => Some(Vtx {
                power: vtx.power % craft.powers.len() as u8 + 1,
                ..vtx.clone()
            }),
            _ => Some(Vtx {
                pit: !vtx.pit,
                ..vtx.clone()
            }),
        };
        match new {
            Some(new) => self.draft.vtx = Some(new),
            None => self.said = "No other values in the VTX table".into(),
        }
    }

    /// Its values are another profile's: so it is written alone, and at once.
    fn profile(&mut self, seen: &Seen, air: Air, is_rates: bool) {
        let Some(craft) = &seen.craft else {
            return;
        };
        if !self.open_changes(seen).is_empty() {
            self.said = "Write or discard changes first".into();
            return;
        }
        let next =
            |now: Option<u8>, count: u8| Some(now.unwrap_or(0).wrapping_add(1) % count.max(1));
        let new = craft.identity.api.1 >= 45;
        self.draft = if is_rates {
            Values {
                rate_profile: next(craft.values.rate_profile, RATE_PROFILES[usize::from(new)]),
                ..Values::default()
            }
        } else {
            Values {
                pid_profile: next(craft.values.pid_profile, craft.status.pid_profiles),
                ..Values::default()
            }
        };
        self.ask(seen, air, "write");
        if self.asking.is_none() {
            // it was refused: nothing is left of it
            self.draft = Values::default();
        }
    }

    fn numbers(&mut self, seen: &Seen, id: &str) {
        let axis = |prefix: &str| {
            id.strip_prefix(prefix)
                .and_then(|a| AXES.iter().position(|x| *x == a))
        };
        if let Some(a) = axis("rates.") {
            return self.path.push(Place::RatesOf(a));
        }
        if let Some(a) = axis("pids.") {
            return self.path.push(Place::PidsOf(a));
        }
        if let Some(spot) = Spot::all().find(|s| id == spot_id(*s)) {
            match spot {
                _ if self.wanted(seen).get(spot).is_none() => self.said = READ_ONLY.into(),
                Spot::ThrottleKind => self.step(seen, spot, "next"),
                _ => self.path.push(Place::Number(spot)),
            }
            return;
        }
        if let Some(Place::Number(spot)) = self.path.last().copied() {
            self.step(seen, spot, id);
        }
    }

    fn step(&mut self, seen: &Seen, spot: Spot, how: &str) {
        let now = self.wanted(seen);
        let (Some(value), Some(craft)) = (now.get(spot), &seen.craft) else {
            return;
        };
        let (low, high) = now.limits(spot, craft.identity.api.1);
        let (small, big) = spot.steps();
        let new = match how {
            "more" => value.saturating_add(small),
            "much_more" => value.saturating_add(big),
            "less" => value.saturating_sub(small),
            "much_less" => value.saturating_sub(big),
            "next" if value >= high => low,
            "next" => value + 1,
            _ => return,
        };
        // low above high: its neighbours leave no room
        let new = new.max(low).min(high);
        if low > high || new == value {
            self.said = "Limit reached".into();
            return;
        }
        let new = now.set(spot, new);
        match spot.profile_kind() {
            None => self.draft.battery = new.battery,
            Some(true) => self.draft.rates = active(new.rate_profile, new.rates),
            Some(false) => self.draft.pids = active(new.pid_profile, new.pids),
        }
    }

    // ---- questions

    fn ask(&mut self, seen: &Seen, air: Air, id: &str) {
        let Some(craft) = &seen.craft else {
            return;
        };
        if let Some(why) = refuses(craft.status.armed, air) {
            self.said = why.into();
            return;
        }
        let unsaved = seen.kept.as_ref().filter(|k| !k.saved && k.is_changed());
        let settles = matches!(id, "finish" | "put_back" | "restart" | "update_mode");
        let is_begun = seen.kept.as_ref().is_some_and(|k| k.begun.is_some());
        if is_begun && settles {
            // what was begun goes first: a draft beside it cannot be written anyway
            self.draft = Values::default();
        }
        let open = !self.open_changes(seen).is_empty();
        if open && id != "write" {
            self.said = "Write or discard changes first".into();
            return;
        }
        if let (Err(why), false) = (is_left(seen.kept.as_ref(), false), settles) {
            self.said = why;
            return;
        }
        if id == "calibrate" && unsaved.is_some() {
            self.said = "Calibration saves all values. Save or restore changes first".into();
            return;
        }
        if let (Err(why), "write") = (self.may_write(seen), id) {
            (self.draft, self.said) = (Values::default(), why);
            return;
        }
        let now = craft.values.clone();
        if let (Err(why), "save" | "calibrate") = (is_all_known(seen.kept.as_ref(), &now), id) {
            self.said = why;
            return;
        }
        let entry = id
            .strip_prefix("backup.")
            .and_then(|n| seen.backups.get(n.parse::<usize>().ok()?));
        let is_full = full_question(seen, id).is_some();
        let refused = entry.and_then(|e| e.about.refuses(&craft.identity));
        let is_open = is_left(seen.kept.as_ref(), true).err().filter(|_| is_full);
        if let Some(why) = refused.or(is_open) {
            self.said = why;
            return;
        }
        let Some((task, items, note, yes)) = question(seen, &self.draft, id) else {
            return;
        };
        let is_first = matches!(task, Task::Write(_) | Task::Calibrate(_));
        let note = match &task {
            _ if is_first && needs_backup(seen.kept.as_ref(), seen.backed) => {
                format!("First a full backup to SD card. The restart drops unsaved changes. {note}")
            }
            // the restart for one would lose what is to be kept
            Task::Save(_) | Task::Write(_) if !seen.backed => {
                format!("No full backup since connecting. {note}")
            }
            _ => note.into(),
        };
        self.asking = Some(Asking {
            task,
            items,
            from: 0,
            note,
            yes,
            air: air.question(),
        });
    }

    fn answer(&mut self, asking: Asking, air: Air, id: &str) -> Option<Yes> {
        let more = asking.from + ITEMS;
        match id {
            "more" if more < asking.items.len() => {
                self.asking = Some(Asking {
                    from: more,
                    ..asking
                })
            }
            "no" => {
                self.asking = None;
                // chosen with one press, so it goes with one
                if self.draft.rate_profile.or(self.draft.pid_profile).is_some() {
                    self.draft = Values::default();
                }
            }
            "forget" => (self.asking, self.draft) = (None, Values::default()),
            "yes" if more >= asking.items.len() => {
                self.asking = None;
                if !air.allows(asking.air) {
                    self.said = "Another drone may be flying. Check again".into();
                    return None;
                }
                self.busy = true;
                return Some(Yes {
                    task: asking.task,
                    answered: asking.air,
                });
            }
            _ => {}
        }
        None
    }

    // ---- the page

    pub fn page(&self, seen: &Seen, air: Air) -> Page {
        let Some(craft) = &seen.craft else {
            let note = match seen.missing.as_str() {
                "" if !self.lost.is_empty() => &self.lost,
                "" => "Connect flight controller to USB-C. Propellers and transmitter off",
                missing => missing,
            };
            return Page {
                note: note.into(),
                rows: vec![],
            };
        };
        if let Some(asking) = &self.asking {
            return asking.page(
                matches!(asking.task, Task::Write(_)) && !self.open_changes(seen).is_empty(),
            );
        }
        let mut rows = match self.path.last() {
            None if seen.restore.is_some() => {
                [self.top(seen)[..1].to_vec(), interrupted_rows(seen)].concat()
            }
            None => self.top(seen),
            Some(place) => self.inner(seen, *place),
        };
        if !self.path.is_empty() {
            rows.push(row("back", "Back", "", ""));
        }
        let still = refuses(craft.status.armed, air).or(craft.only_shown());
        let note = match (self.said.as_str(), self.busy) {
            (_, true) if seen.doing.is_empty() => "Working. Do not unplug".into(),
            (_, true) => seen.doing.clone(),
            ("", _) if seen.restore.is_some() => INTERRUPTED.into(),
            ("", _) => unfinished(seen.kept.as_ref(), &craft.values)
                .unwrap_or_else(|| still.unwrap_or(self.hint(seen)).into()),
            (said, _) => said.into(),
        };
        Page { note, rows }
    }

    fn hint(&self, seen: &Seen) -> &'static str {
        let craft = seen.craft.as_ref();
        match self.path.last() {
            Some(Place::Vtx) if craft.is_some_and(|c| !c.has_vtx) => {
                "No VTX response. Connect the drone battery"
            }
            Some(Place::Pids | Place::PidsOf(_)) if craft.is_some_and(|c| c.has_sliders) => {
                "PID sliders active: Betaflight Configurator may overwrite the PIDs"
            }
            Some(Place::Battery) if craft.is_some_and(|c| c.values.battery.is_none()) => READ_ONLY,
            Some(Place::Look | Place::Show(_)) => "View only. To change: Betaflight Configurator",
            Some(Place::Backups) if seen.backups.is_empty() => "No backups on the SD card",
            Some(Place::Backups) => "Backups on the SD card, newest first",
            Some(_) => "Bench only. Changes are written after confirmation",
            None => "Bench only: propellers and transmitter off",
        }
    }

    fn top(&self, seen: &Seen) -> Vec<Row> {
        let Some(craft) = &seen.craft else {
            return vec![];
        };
        let why = craft.status.why_not_armed().join(", ");
        let arming = if why.is_empty() {
            String::new()
        } else {
            format!("Arming disabled: {why}")
        };
        let volts = if craft.voltage == 0 {
            String::new()
        } else {
            format!("{}.{:02} V", craft.voltage / 100, craft.voltage % 100)
        };
        let about = format!("{}, {}", craft.identity.name(), craft.identity.board);
        let mut rows = vec![says(row("about", &about, &volts, ""), &arming)];
        if craft.only_shown().is_some() {
            return rows;
        }
        let open = self.open_changes(seen).len();
        if open > 0 {
            rows.push(row(
                "write",
                "Write the changes",
                &open.to_string(),
                "Review before writing",
            ));
        }
        let kept = seen.kept.as_ref();
        let begun = kept.and_then(|k| k.begun.as_ref()).map(|b| b.back);
        if let Some(back) = begun {
            let label = if back {
                "Finish restore"
            } else {
                "Finish the last change"
            };
            rows.push(says(row("finish", label, "", ""), "Interrupted"));
        }
        if let Some(kept) = kept.filter(|k| k.is_changed()) {
            if !kept.saved && begun.is_none() {
                let save = row("save", "Save to flight controller", "", "");
                rows.push(says(save, "Unsaved changes are lost at power-off"));
            }
            // one that stopped goes on: "finish" is the same then
            if kept.differs_now() && begun != Some(true) {
                rows.push(row(
                    "put_back",
                    "Restore previous values",
                    "",
                    "Undo of written changes",
                ));
            }
        }
        let v = self.wanted(seen);
        let channel = v.vtx.as_ref().map_or("none".into(), |x| place(craft, x));
        let profile = |p: Option<u8>| p.map_or(String::new(), |p| format!("profile {}", shown(p)));
        rows.extend([
            row("vtx", "VTX", &channel, ""),
            row("rates", "Rates", &profile(v.rate_profile), ""),
            row("pids", "PIDs", &profile(v.pid_profile), ""),
            row("battery", "Battery limits", "", ""),
            row(
                "name",
                "Craft name",
                v.name.as_deref().unwrap_or(""),
                "Source: New craft name",
            ),
            row("look", "Filters, modes, failsafe, ports", "", "View only"),
            row("actions", "Backup, calibrate, restart", "", ""),
        ]);
        rows
    }

    fn inner(&self, seen: &Seen, at: Place) -> Vec<Row> {
        let v = &self.wanted(seen);
        let spots = |all: &[Spot]| {
            all.iter()
                .filter_map(|s| spot_row(v, *s))
                .collect::<Vec<_>>()
        };
        match at {
            Place::Vtx => vtx_rows(seen, v),
            Place::Rates => {
                let kind = v
                    .rate_profile
                    .and_then(|p| v.rates.get(p))
                    .map_or("", Rates::kind_name);
                let mut rows = vec![profile_row("rate_profile", v.rate_profile, kind)];
                rows.extend(axis_rows(v, "rates", rates_of));
                rows.extend(spots(&[Spot::ThrottleKind, Spot::ThrottleLimit]));
                rows
            }
            Place::Pids => {
                let mut rows = vec![profile_row("pid_profile", v.pid_profile, "")];
                rows.extend(axis_rows(v, "pids", pids_of));
                rows
            }
            Place::RatesOf(a) => spots(&rates_of(a)),
            Place::PidsOf(a) => spots(&pids_of(a)),
            Place::Battery => {
                let shown = seen.craft.as_ref().and_then(|c| c.battery.clone());
                let v = Values {
                    battery: v.battery.clone().or(shown),
                    ..Values::default()
                };
                let all = [
                    Spot::CellLowest,
                    Spot::CellWarning,
                    Spot::CellFull,
                    Spot::Capacity,
                ];
                all.iter().filter_map(|s| spot_row(&v, *s)).collect()
            }
            Place::Look => look_rows(),
            Place::Show(kind) => {
                let look = seen
                    .craft
                    .as_ref()
                    .map(|c| backup_page::shown(&c.look, kind));
                piece(look.unwrap_or_default(), self.from)
            }
            Place::Backups => {
                let fc = seen.craft.as_ref().map(|c| &c.identity);
                piece(
                    fc.map_or(vec![], |fc| backup_rows(&seen.backups, fc)),
                    self.from,
                )
            }
            Place::Actions => vec![
                row("backup", "Full backup", "", "All settings to the SD card"),
                row("backups", "Restore full backup", "", "From the SD card"),
                row(
                    "calibrate",
                    "Calibrate accelerometer",
                    "",
                    "Drone level and motionless",
                ),
                row("restart", "Restart flight controller", "", ""),
                row(
                    "update_mode",
                    "Update mode (DFU)",
                    "",
                    "Firmware flashing over USB",
                ),
            ],
            Place::Number(spot) => number_rows(v, spot),
        }
    }
}

fn rates_of(axis: usize) -> [Spot; 3] {
    [Spot::RcRate(axis), Spot::Super(axis), Spot::Expo(axis)]
}

fn pids_of(axis: usize) -> [Spot; 3] {
    [Spot::P(axis), Spot::I(axis), Spot::D(axis)]
}

/// A row for each axis, with its three numbers.
fn axis_rows(values: &Values, prefix: &str, of: fn(usize) -> [Spot; 3]) -> Vec<Row> {
    let numbers = |axis| {
        let all = of(axis)
            .into_iter()
            .filter_map(|s| values.get(s))
            .map(|n| n.to_string());
        all.collect::<Vec<_>>().join(" / ")
    };
    let make = |(a, axis): (usize, &&str)| row(&format!("{prefix}.{axis}"), axis, &numbers(a), "");
    AXES.iter().enumerate().map(make).collect()
}

/// Only the profile that is in use.
fn active<T: Clone>(profile: Option<u8>, all: Profiles<T>) -> Profiles<T> {
    all.only(|p, _| Some(p) == profile)
}

fn refuses(armed: bool, air: Air) -> Option<&'static str> {
    if armed {
        return Some("Drone armed. Read only");
    }
    (air == Air::Armed).then_some("Drone armed. Read only")
}

type Question4 = (Task, Vec<Item>, &'static str, &'static str);

fn question(seen: &Seen, draft: &Values, id: &str) -> Option<Question4> {
    let craft = seen.craft.as_ref()?;
    let kept = seen.kept.as_ref();
    if let Some((task, note, yes)) = full_question(seen, id) {
        return Some((Task::Full(task), vec![], note, yes));
    }
    Some(match id {
        "write" => {
            let items = changes(craft, &craft.values, draft);
            let task = Task::Write(Box::new(Edit { from: craft.values.clone(), to: draft.clone(), back: false }));
            (!items.is_empty()).then_some((task, items, "Write to flight controller:", "Write"))?
        }
        "put_back" => {
            let kept = kept?;
            let now = kept.now.with(&craft.values);
            let items = changes(craft, &now, &kept.old);
            let task = Task::Write(Box::new(Edit { from: now, to: kept.old.clone(), back: true }));
            (task, items, "Restore on flight controller:", "Restore")
        }
        "finish" => {
            let kept = kept?;
            let begun = kept.begun.clone()?;
            let now = kept.now.with(&craft.values);
            let items = changes(craft, &now, &begun.to);
            let task = Task::Write(Box::new(Edit { from: now, to: begun.to, back: begun.back }));
            (task, items, "Remaining changes:", "Finish")
        }
        "save" => {
            let kept = kept?;
            let now = kept.now.with(&craft.values);
            let mut items = changes(craft, kept.stored.as_ref().unwrap_or(&kept.old), &now);
            // a save without an answer: perhaps that is stored, perhaps the one before
            let tried = kept.tried.as_ref().map_or(vec![], |t| changes(craft, t, &now));
            let more: Vec<Item> = tried.into_iter().filter(|i| !items.contains(i)).collect();
            items.extend(more);
            (Task::Save(Box::new(craft.values.clone())), items, "Permanent save. Includes all unsaved settings:", "Save")
        }
        "calibrate" => (
            Task::Calibrate(Box::new(craft.values.clone())),
            vec![],
            "Calibrate accelerometer? Drone level and motionless. Saves all unsaved settings",
            "Calibrate",
        ),
        "restart" => (Task::Restart, vec![], "Restart flight controller? Unsaved changes are lost", "Restart"),
        "update_mode" => (
            Task::UpdateMode,
            vec![],
            "Start update mode (DFU)? For flashing from a computer. Drone not usable meanwhile. To exit: disconnect USB and battery",
            "Start update mode",
        ),
        _ => return None,
    })
}

impl Asking {
    fn page(&self, can_forget: bool) -> Page {
        let shown = self.items.iter().skip(self.from).take(ITEMS);
        let mut rows: Vec<Row> = shown
            .enumerate()
            .map(|(i, (what, how))| row(&format!("item.{i}"), what, how, ""))
            .collect();
        let left = self.items.len().saturating_sub(self.from + ITEMS);
        if left > 0 {
            let more = row("more", "Show all", &left.to_string(), "");
            rows.push(says(more, "Required before confirming"));
        } else {
            let air = self
                .air
                .map(|q| format!("{}. Confirm only if no drone is flying", q.text()));
            rows.push(says(row("yes", self.yes, "", ""), &air.unwrap_or_default()));
        }
        rows.push(row("no", "Cancel", "", ""));
        if can_forget {
            rows.push(row("forget", "Discard changes", "", ""));
        }
        Page {
            note: self.note.clone(),
            rows,
        }
    }
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
