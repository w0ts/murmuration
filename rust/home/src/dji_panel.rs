//! Our panels at the edge of a DJI aircraft's picture (core.display, edge.h, off unless its setting says so). Up: the recorder.
//! Down: brightness, defog and the aircraft's camera, the aircraft and DJI's own menus. Right: DJI's channel and band, and the other
//! aircraft. Left: DJI legacy, which takes all of this away, and Settings.
//!
//! core.display asks for a panel and takes it back; it shows only what answers its wish and is small enough. While the aircraft is
//! armed, or nobody knows, everything that needs a whole page or the radio is locked and says why.

use home_ui::{Canvas, Font, Key};

use crate::behind::Tint;
use crate::channels::Source;
use crate::dji_set::{Choice, DjiSet, CAMERA, GOGGLES, KINDS, LINK, NOT_BUILT, ON_GROUND};
use crate::fleet::Craft;
use crate::home::Wish;
use crate::kit::{self, area, Area, BUSY, TEXT, WARN};
use crate::link::DjiLink;
use crate::notes::field;
use crate::panel::{self, clock, Focus, Over, Signs, Tile, DIM_OVER, PAD, ROW_H, TILE_H};
use crate::recorder::{News, Recorder};
use crate::scan::number;
use crate::sections;

/// How the recorder calls DJI's own link
pub const SOURCE: &str = "dji";
pub const ARMED: &str = "Not available: drone armed";
pub const UNKNOWN: &str = "Arm state unknown";

/// DJI's battery, signal and distance are below (EDGE_FOOT in edge.h, not measured yet)
const FOOT: i32 = 920;
const LIST_H: i32 = FOOT - panel::MARGIN;
const GAP: i32 = 12;
/// All the sections fit
const ROW: i32 = 72;
/// At the bottom of a list: what the buttons do, and why something is locked
const LINES: i32 = 84;
const IDLE_MS: i64 = 15_000;
const TICK_MS: i64 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Up,
    Down,
    Left,
    Right,
}

/// What core.display wants
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Asked {
    pub seq: u32,
    /// `None`: it was taken back
    pub side: Option<Side>,
    /// It has to be there by then, on the clock of tg::now()
    pub until: i64,
}

impl Asked {
    /// `None`: nothing that can be read
    pub fn parse(text: &str) -> Option<Self> {
        let n = |key: &str| Some(number(field(text, key)?)?.0);
        let side = match field(text, "side")? {
            "up" => Some(Side::Up),
            "down" => Some(Side::Down),
            "left" => Some(Side::Left),
            "right" => Some(Side::Right),
            "none" => None,
            _ => return None,
        };
        let seq = u32::try_from(n("seq")?).ok().filter(|s| *s != 0)?;
        Some(Self { seq, side, until: n("until")? })
    }
}

/// What it knows of Home
#[derive(Default)]
pub struct Sees<'a> {
    pub now: i64,
    pub link: DjiLink,
    /// Seconds, where they are told
    pub lost_for: Option<i64>,
    pub crafts: &'a [Craft],
    /// Percent, of the goggles
    pub battery: Option<i32>,
    /// The same, only when it is low: the strip, which says so otherwise, is away while a panel is open
    pub low: Option<i32>,
    pub card: bool,
    /// Why nothing can be recorded on it
    pub cannot_write: Option<&'static str>,
    /// Which of dji_set::SWITCHES are on
    pub on: [bool; 3],
    /// Settings has Drone Setup
    pub drone: bool,
    /// The ground of a panel, as over the receivers
    pub tint: Tint,
}

impl Sees<'_> {
    /// "Signal lost", also where nobody tells for how long. One that was never there is not lost
    fn lost(&self) -> Option<i64> {
        let is = self.link.linked == Some(false) && self.link.lost.is_some_and(|n| n != 0);
        is.then(|| self.lost_for.unwrap_or(0))
    }

    /// Why nothing may open that is larger than a panel, or needs the radio
    fn locked(&self) -> Option<&'static str> {
        match (self.link.linked, self.link.armed) {
            (_, Some(true)) => Some(ARMED),
            // a lost one may be flying home
            (Some(false), _) if self.link.lost == Some(0) => None,
            (Some(true), _) => Some(ON_GROUND),
            _ => Some(UNKNOWN),
        }
    }
}

/// The cursor is on nothing: what it was on has gone
const NOWHERE: usize = usize::MAX;
const NOT_THERE: &str = "Not available";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Does {
    Nothing,
    Record,
    /// DJI has the directions for a while: this one opens its own menu
    Dji(&'static str),
    Wish(Box<Wish>),
    /// Up and Down change it, OK brings the old value back
    Step(usize),
    /// The list of what it can be
    List(usize),
    Pick(usize, usize),
}

#[derive(Debug)]
struct Item {
    label: String,
    value: String,
    color: Option<u32>,
    locked: Option<&'static str>,
    /// Percent of a line below its value
    part: Option<i32>,
    does: Does,
}

impl Item {
    fn new(label: impl Into<String>, value: impl Into<String>, does: Does) -> Self {
        Self { label: label.into(), value: value.into(), color: None, locked: None, part: None, does }
    }
}

/// What follows from a button, or from the time
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Then {
    Stay,
    Close,
    /// It closes, and then this is done
    CloseAnd(Wish),
    /// It closes, and DJI has the directions until its menu is open
    Dji,
}

/// The panel that is open
#[derive(Clone, Debug)]
pub struct Panel {
    pub side: Side,
    pub at: usize,
    /// What the cursor is on, wherever that is in the list by now
    on: Option<(String, Does)>,
    first: usize,
    pub recorder: Recorder,
    set: DjiSet,
    /// The setting whose list is open
    list: Option<usize>,
    note: String,
    idle_at: i64,
    tick_at: i64,
}

impl Panel {
    pub fn open(side: Side, recorder: Recorder, now: i64) -> Self {
        let set = DjiSet::new(&recorder.root, &recorder.boot);
        Self { side, at: 0, on: None, first: 0, recorder, set, list: None, note: String::new(), idle_at: now + IDLE_MS, tick_at: now }
    }

    /// Where it is on the screen: never over DJI's line at the foot
    pub fn place(&self) -> Area {
        let (side, w, h) = match self.side {
            Side::Up => (panel::Side::Top, 1000, ROW_H),
            Side::Down => (panel::Side::Foot, 1736, ROW_H),
            Side::Left => (panel::Side::Left, 620, LIST_H),
            Side::Right => (panel::Side::Right, 800, LIST_H),
        };
        panel::place(side, w, h, FOOT)
    }

    fn is_list(&self) -> bool {
        matches!(self.side, Side::Left | Side::Right)
    }

    fn shown(&self) -> usize {
        if self.is_list() {
            ((self.place().h - 2 * PAD - LINES + GAP) / (ROW + GAP)) as usize
        } else {
            5
        }
    }

    fn record(&self, s: &Sees) -> Item {
        let r = &self.recorder;
        let (value, color) = match r.asked {
            Some(true) => ("Starting".into(), None),
            Some(false) => ("Stopping".into(), None),
            None if r.on => (clock((s.now - r.since) / 1000), Some(BUSY)),
            None if !r.known => ("Not ready".into(), Some(DIM_OVER)),
            None => ("Start".into(), None),
        };
        Item { color, ..Item::new(if r.on { "Recording" } else { "Record" }, value, Does::Record) }
    }

    /// All that there can be, in the same order for as long as the panel is open: a row that comes or goes must not move another
    /// one under the cursor. `None`: DJI does not say it now
    fn rows<'a>(&'a self, s: &Sees, file: usize) -> impl Iterator<Item = (usize, Option<&'a Choice>)> {
        let on = s.on[file];
        KINDS.iter().enumerate().filter(move |(_, k)| on && k.file == file).map(|(kind, _)| (kind, self.set.find(kind)))
    }

    fn missing(kind: usize, does: Does) -> Item {
        Item { color: Some(DIM_OVER), locked: Some(NOT_THERE), ..Item::new(KINDS[kind].label, "Not available", does) }
    }

    /// Changed on its tile
    fn tile_of(&self, kind: usize, c: Option<&Choice>) -> Item {
        let Some(c) = c else { return Self::missing(kind, Does::Step(kind)) };
        let (value, waits) = self.set.shown(c);
        let color = if waits { Some(WARN) } else { c.locked.map(|_| DIM_OVER) };
        Item { color, part: self.set.part(c), ..Item::new(KINDS[c.kind].label, value, Does::Step(c.kind)) }
    }

    /// DJI's radio: each opens a list. The transmit power is only shown
    fn link(&self, s: &Sees) -> Vec<Item> {
        let mut items: Vec<Item> = self
            .rows(s, LINK)
            .map(|(kind, c)| match c {
                Some(c) => Item { locked: s.locked().or(c.locked), ..Item::new(KINDS[kind].label, self.set.shown(c).0, Does::List(kind)) },
                None => Self::missing(kind, Does::List(kind)),
            })
            .collect();
        let power = self.set.power.map_or("Not available".into(), |n| format!("Step {n}"));
        items.extend(s.on[LINK].then(|| Item::new("Transmit power", power, Does::Nothing)));
        items
    }

    fn picks(&self, c: &Choice, s: &Sees) -> Vec<Item> {
        let (shown, waits) = self.set.shown(c);
        let one = |(i, name): (usize, &String)| {
            let is = if *name != shown {
                ""
            } else if waits {
                "Set"
            } else {
                "Actual"
            };
            Item { locked: s.locked().or(c.locked), ..Item::new(name, is, Does::Pick(c.kind, i)) }
        };
        c.names.iter().enumerate().map(one).collect()
    }

    fn listed(&self) -> Option<&Choice> {
        self.set.find(self.list?)
    }

    fn aircraft(s: &Sees) -> Vec<Item> {
        let l = &s.link;
        let name = if l.aircraft.is_empty() { "DJI" } else { &l.aircraft };
        let (armed, color) = match l.armed {
            Some(true) => ("Armed", Some(WARN)),
            // it is linked or was lost: "disarmed" is never sure
            Some(false) | None => ("Unknown", Some(DIM_OVER)),
        };
        let signal = l.signal.map_or("Unknown".into(), |n| format!("{n} of 4"));
        let battery = s.battery.map_or("Unknown".into(), |n| format!("{n}%"));
        vec![
            Item::new("Drone", name, Does::Nothing),
            Item { color, ..Item::new("Motors", armed, Does::Nothing) },
            Item::new("Signal", signal, Does::Nothing),
            Item::new("Goggles", battery, Does::Nothing),
        ]
    }

    fn items(&self, s: &Sees) -> Vec<Item> {
        let locked = s.locked();
        let opens = |label: &str, value: String, wish: Wish| Item { locked, ..Item::new(label, value, Does::Wish(Box::new(wish))) };
        match self.side {
            Side::Up => {
                let camera = Does::Dji("OK, then Up: DJI's camera settings. Back: close");
                vec![self.record(s), Item::new("DJI's camera settings", "Open", camera)]
            }
            Side::Down => {
                // first what Up and Down do not change: Down has just opened the panel, and may be pressed once more
                let shortcuts = Item::new("DJI's shortcuts", "Open", Does::Dji("OK, then Down: DJI's shortcuts. Back: close"));
                let tiles = self.rows(s, GOGGLES).chain(self.rows(s, CAMERA)).map(|(kind, c)| self.tile_of(kind, c));
                std::iter::once(shortcuts).chain(tiles).chain(Self::aircraft(s)).collect()
            }
            Side::Left => {
                // never locked: it opens nothing, and touches neither the link nor the picture
                let legacy = Item::new("DJI legacy", "Original DJI screen", Does::Wish(Box::new(Wish::DjiLegacy)));
                let sections = sections::all(s.drone).into_iter().map(|(name, place, at)| opens(name, String::new(), Wish::Section(place, at)));
                std::iter::once(legacy).chain(sections).collect()
            }
            Side::Right => {
                if let Some(c) = self.listed() {
                    return self.picks(c, s);
                }
                let others = s.crafts.iter().filter(|c| c.source != Source::Dji);
                self.link(s).into_iter().chain(others.map(|c| opens(c.said(), c.sub(), Wish::Start(c.clone())))).collect()
            }
        }
    }

    /// `None`: another key
    fn move_to(&self, key: Key, n: usize) -> Option<usize> {
        let (back, on) = if self.is_list() { (Key::Up, Key::Down) } else { (Key::Left, Key::Right) };
        if self.at == NOWHERE && (key == back || key == on) {
            Some(0)
        } else if key == back {
            Some(self.at.saturating_sub(1))
        } else if key == on {
            Some((self.at + 1).min(n.saturating_sub(1)))
        } else {
            None
        }
    }

    pub fn key(&mut self, s: &Sees, key: Key) -> Then {
        self.follow(s);
        let then = self.press(s, key);
        self.on = self.items(s).get(self.at).map(|i| (i.label.clone(), i.does.clone()));
        then
    }

    /// Items come and go with DJI's word: the cursor stays on its own, and never gets to another by itself
    fn follow(&mut self, s: &Sees) {
        let items = self.items(s);
        let Some((label, does)) = &self.on else {
            if self.at != NOWHERE {
                self.on = items.get(self.at).map(|i| (i.label.clone(), i.does.clone()));
            }
            return;
        };
        match items.iter().position(|i| i.does == *does && (i.label == *label || i.does == Does::Record)) {
            Some(at) => self.go(at),
            None => self.nowhere(),
        }
    }

    fn nowhere(&mut self) {
        (self.at, self.on, self.first) = (NOWHERE, None, 0);
    }

    fn press(&mut self, s: &Sees, key: Key) -> Then {
        self.idle_at = s.now + IDLE_MS;
        if key == Key::Back {
            if let Some(kind) = self.list.take() {
                self.note.clear();
                let at = self.items(s).iter().position(|i| i.does == Does::List(kind));
                match at {
                    Some(at) => self.go(at),
                    None => self.nowhere(),
                }
                return Then::Stay;
            }
        }
        if matches!(key, Key::Back | Key::Exit) {
            return Then::Close;
        }
        self.note.clear();
        let mut items = self.items(s);
        if let (Some(Item { does: Does::Step(kind), .. }), Key::Up | Key::Down | Key::Ok) = (items.get(self.at), key) {
            if self.set.find(*kind).is_some() {
                self.step(*kind, key, s.now);
            } else {
                self.note = NOT_THERE.into();
            }
            return Then::Stay;
        }
        if let Some(at) = self.move_to(key, items.len()) {
            self.go(at);
            return Then::Stay;
        }
        if key != Key::Ok || self.at >= items.len() {
            return Then::Stay;
        }
        let item = items.swap_remove(self.at);
        if let Some(why) = item.locked {
            self.note = why.into();
            return Then::Stay;
        }
        match item.does {
            Does::Nothing | Does::Step(_) => Then::Stay,
            Does::List(kind) => {
                self.list = Some(kind);
                self.go(self.listed().and_then(|c| c.row).unwrap_or(0));
                Then::Stay
            }
            Does::Pick(kind, row) => {
                let why = self.set.ask(kind, row, s.now).err();
                self.say(why);
                Then::Stay
            }
            Does::Record => {
                self.press_record(s);
                Then::Stay
            }
            Does::Dji(_) => Then::Dji,
            Does::Wish(wish) => Then::CloseAnd(*wish),
        }
    }

    fn go(&mut self, at: usize) {
        self.at = at;
        self.first = self.first.min(at).max((at + 1).saturating_sub(self.shown()));
    }

    fn say(&mut self, why: Option<&str>) {
        if let Some(why) = why {
            self.note = why.into();
        }
    }

    fn step(&mut self, kind: usize, key: Key, now: i64) {
        let old = self.set.find(kind).and_then(|c| self.set.before(c));
        let done = match (key, old) {
            (Key::Ok, Some(old)) => self.set.ask(kind, old, now),
            (Key::Ok, None) => Ok(()),
            _ => self.set.step(kind, key == Key::Up, now),
        };
        self.say(done.err());
    }

    /// Whether a key that is held goes on by itself
    pub fn goes_on(&self, s: &Sees, key: Key) -> bool {
        let amount =
            || matches!(self.items(s).get(self.at), Some(Item { does: Does::Step(kind), .. }) if self.set.find(*kind).is_some_and(|c| c.names.len() > 3));
        matches!(key, Key::Up | Key::Down) && (self.is_list() || amount())
    }

    fn press_record(&mut self, s: &Sees) {
        let r = &mut self.recorder;
        if r.asked.is_some() {
            return;
        }
        if !r.known {
            self.note = "Recorder not ready".into();
        } else if !r.on && !s.card {
            self.note = "No SD card".into();
        } else if let Some(why) = s.cannot_write.filter(|_| !r.on) {
            self.note = why.into();
        } else if r.ask(SOURCE, !r.on, s.now).is_err() {
            self.note = crate::bar::NOT_SAVED.into();
        }
    }

    /// Every round. Whether it is to be drawn anew
    pub fn tick(&mut self, s: &Sees) -> (bool, Then) {
        if s.now >= self.idle_at {
            return (false, Then::Close);
        }
        if s.now < self.tick_at {
            return (false, Then::Stay);
        }
        self.tick_at = s.now + TICK_MS;
        let news = self.recorder.look(SOURCE, s.now);
        let why = std::mem::take(&mut self.recorder.why);
        if !why.is_empty() {
            self.note = why;
        } else if news == News::Failed {
            self.note = if self.recorder.on { "Recording not stopped" } else { "Recording not started" }.into();
        }
        let files = match self.side {
            Side::Down => &[GOGGLES, CAMERA][..],
            Side::Right => &[LINK][..],
            _ => &[],
        };
        let on: Vec<usize> = files.iter().copied().filter(|f| s.on[*f]).collect();
        let said = self.set.look(&on, s.now);
        self.say(said);
        if self.list.is_some() && self.listed().is_none() {
            self.list = None;
            self.nowhere();
        }
        self.follow(s);
        // the aircraft may have been armed since
        (true, Then::Stay)
    }

    /// Nobody softens DJI's picture behind it: only the receivers do that with their own
    fn ground(&self, tint: Tint) -> u32 {
        tint.of(if self.side == Side::Left { panel::LEFT_GROUND } else { panel::GROUND })
    }

    pub fn draw(&self, c: &mut impl Canvas, s: &Sees) {
        let b = self.place();
        panel::ground(c, b, true, self.ground(s.tint));
        let c = &mut Over { tint: s.tint, ..Over::new(c, self.is_list()) };
        let items = self.items(s);
        let shown = self.shown();
        for (place, (i, item)) in (0..).zip(items.iter().enumerate().skip(self.first).take(shown)) {
            let focus = i == self.at;
            if self.is_list() {
                draw_row(c, area(b.x + PAD, b.y + PAD + place * (ROW + GAP), b.w - 2 * PAD, ROW), item, focus);
            } else {
                let n = items.len().min(shown) as i32;
                let w = (b.w - 2 * PAD - (n - 1) * GAP) / n;
                let tile = Tile { label: item.label.clone(), value: item.value.clone(), color: item.color, part: item.part, ..Tile::default() };
                panel::tile(c, area(b.x + PAD + place * (w + GAP), b.y + PAD, w, TILE_H), &tile, if focus { Focus::Yes } else { Focus::No }, Font::Strong);
            }
        }
        let track =
            if self.is_list() { area(b.x + b.w - 14, b.y + PAD, 8, b.h - 2 * PAD - LINES) } else { area(b.x + PAD, b.y + PAD + TILE_H + 4, b.w - 2 * PAD, 6) };
        kit::scroll(c, track, self.first as i32, shown as i32, items.len() as i32);
        self.draw_lines(c, b, items.get(self.at), s);
    }

    fn draw_lines(&self, c: &mut impl Canvas, b: Area, item: Option<&Item>, s: &Sees) {
        let back = match item {
            Some(Item { does: Does::Step(kind), .. }) => self.set.find(*kind).and_then(|c| c.names.get(self.set.before(c)?)),
            _ => None,
        };
        let back = back.map(|name| format!("Left, Right: choose. Up, Down: change. OK: {name} again. Back: close"));
        let keys = match (self.side, item) {
            _ if back.is_some() => back.as_deref().unwrap_or_default(),
            (_, Some(Item { does: Does::Step(_), .. })) => "Left, Right: choose. Up, Down: change. Back: close",
            (_, Some(Item { does: Does::Pick(..), locked: None, .. })) => "Back: to the list",
            (_, Some(Item { does: Does::Pick(..), .. })) => "Back: to the list",
            (Side::Right, Some(Item { does: Does::Nothing, .. })) => "Display only. Back: close",
            (_, Some(Item { does: Does::Dji(how), .. })) => how,
            (Side::Up, _) if self.recorder.on => "OK: stop. Back: close",
            (Side::Up, _) => "OK: start. Back: close",
            (Side::Down, _) => "Left, Right: choose. Back: close",
            (_, None) if self.at == NOWHERE => "Changed. Choose again. Back: close",
            (Side::Right, None) => "No other drone. Back: close",
            (_, Some(Item { locked: Some(_), .. })) => "Back: close",
            _ => "OK: open. Back: close",
        };
        let step = match item {
            Some(Item { does: Does::Step(kind), .. }) => self.set.find(*kind).and_then(|c| c.locked),
            _ => None,
        };
        // said before anything is chosen: nobody shall think that the radio was changed
        let empty = self.list.map(|_| NOT_BUILT);
        let why = item.and_then(|i| i.locked).or(step).or(empty).unwrap_or_default();
        let say = if self.note.is_empty() { (why, DIM_OVER) } else { (&*self.note, WARN) };
        let lines = 2;
        let h = panel::foot_h(lines);
        let line = area(b.x + PAD, b.y + b.h - h - 2, b.w - 2 * PAD, h);
        panel::foot(c, line, lines, say, keys, self.signs(s));
    }

    fn signs(&self, s: &Sees) -> Signs {
        let recording = self.recorder.on.then_some((s.now - self.recorder.since) / 1000).filter(|_| self.side != Side::Up);
        Signs { recording, battery: s.low, lost: s.lost() }
    }
}

fn draw_row(c: &mut impl Canvas, b: Area, item: &Item, focus: bool) {
    kit::tile(c, b, 18, focus);
    let locked = item.locked.is_some();
    let half = b.w / 2;
    let font = if focus { Font::Strong } else { Font::Body };
    kit::left(c, font, area(b.x, b.y, half + 60, b.h), 24, &item.label, if locked { DIM_OVER } else { TEXT });
    // what DJI's radio is set to is worth reading also while it cannot be changed
    let value = if locked && !matches!(item.does, Does::List(_) | Does::Pick(..)) { "Locked" } else { &item.value };
    kit::right(c, Font::Small, area(b.x + half, b.y, half, b.h), 24, value, DIM_OVER);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::Place;
    use home_ui::WIDTH;

    /// `Some(false)`: nobody is there. A linked one is armed, or nobody knows
    fn sees(armed: Option<bool>) -> Sees<'static> {
        Sees { link: DjiLink { linked: Some(armed != Some(false)), armed, lost: Some(0), ..DjiLink::default() }, card: true, ..Sees::default() }
    }

    fn panel(side: Side) -> Panel {
        Panel::open(side, Recorder { root: "/nowhere".into(), ..Recorder::default() }, 0)
    }

    #[test]
    fn what_is_asked_for() {
        assert_eq!(Asked::parse("seq=7\nside=left\nuntil=5000\n"), Some(Asked { seq: 7, side: Some(Side::Left), until: 5000 }));
        assert_eq!(Asked::parse("seq=8\nside=none\nuntil=0\n").map(|a| a.side), Some(None));
        for text in ["", "seq=0\nside=up\nuntil=1\n", "seq=1\nside=over\nuntil=1\n", "seq=1\nside=up\n"] {
            assert_eq!(Asked::parse(text), None, "{text}");
        }
    }

    /// edge_fits() in core.display
    #[test]
    fn core_display_shows_them_all() {
        for side in [Side::Up, Side::Down, Side::Left, Side::Right] {
            let b = panel(side).place();
            assert!(b.x >= 0 && b.y >= 0 && b.x + b.w <= WIDTH && b.y + b.h <= FOOT, "{side:?}");
            assert!(b.w * b.h * 100 <= WIDTH * home_ui::HEIGHT * 40, "{side:?}");
        }
    }

    #[test]
    fn as_dark_as_over_a_receiver() {
        for side in [Side::Up, Side::Down, Side::Left, Side::Right] {
            let of = |tint| panel(side).ground(tint);
            let receivers = if side == Side::Left { panel::LEFT_GROUND } else { crate::bar::BAR };
            for tint in [Tint::default(), Tint::from_settings("0", "100"), Tint::from_settings("100", "0")] {
                assert_eq!(of(tint), tint.of(receivers), "{side:?} {tint:?}");
            }
        }
    }

    #[test]
    fn a_low_battery_is_said_in_each() {
        for side in [Side::Up, Side::Down, Side::Left, Side::Right] {
            let said = |low| panel(side).signs(&Sees { battery: Some(12), low, ..Sees::default() });
            assert_eq!((said(Some(12)).battery, said(None).battery), (Some(12), None), "{side:?}");
        }
    }

    #[test]
    fn locked_unless_nobody_is_there() {
        for armed in [Some(true), None, Some(false)] {
            assert_eq!(panel(Side::Left).key(&sees(armed), Key::Ok), Then::CloseAnd(Wish::DjiLegacy), "one press, always");
        }
        assert_eq!(panel(Side::Left).key(&Sees::default(), Key::Ok), Then::CloseAnd(Wish::DjiLegacy));
        let mut p = panel(Side::Left);
        p.key(&sees(Some(true)), Key::Down);
        assert_eq!((p.key(&sees(Some(true)), Key::Ok), &*p.note), (Then::Stay, ARMED));
        assert_eq!((p.key(&sees(None), Key::Ok), &*p.note), (Then::Stay, ON_GROUND));
        assert_eq!(p.key(&sees(Some(false)), Key::Ok), Then::CloseAnd(Wish::Section(Place::Status, 0)));
        let linked = Sees { link: DjiLink { linked: Some(true), armed: Some(false), lost: Some(0), ..DjiLink::default() }, ..Sees::default() };
        assert_eq!((linked.locked(), &*Panel::aircraft(&linked)[1].value), (Some(ON_GROUND), "Unknown"), "linked, and not said to be armed");
        let lost = |linked, lost| Sees { link: DjiLink { linked, lost, ..DjiLink::default() }, ..Sees::default() }.lost();
        assert_eq!((lost(Some(false), Some(1)), lost(Some(false), Some(0)), lost(Some(false), None), lost(Some(true), Some(1))), (Some(0), None, None, None));
        let gone = |lost, armed| Sees { link: DjiLink { linked: Some(false), armed, lost, ..DjiLink::default() }, ..Sees::default() }.locked();
        assert_eq!(
            (gone(Some(0), None), gone(Some(1), None), gone(None, None), gone(Some(1), Some(false))),
            (None, Some(UNKNOWN), Some(UNKNOWN), Some(UNKNOWN))
        );
        let crafts = [Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() }];
        let mut p = panel(Side::Right);
        assert_eq!(p.key(&Sees { crafts: &crafts, ..sees(Some(true)) }, Key::Ok), Then::Stay);
        assert_eq!(p.key(&Sees { crafts: &crafts, ..sees(Some(false)) }, Key::Ok), Then::CloseAnd(Wish::Start(crafts[0].clone())));
    }

    #[test]
    fn djis_own_menus_and_back_are_always_there() {
        let s = sees(Some(true));
        let mut p = panel(Side::Up);
        p.key(&s, Key::Right);
        assert_eq!(p.key(&s, Key::Ok), Then::Dji);
        assert_eq!(panel(Side::Down).key(&s, Key::Ok), Then::Dji);
        for side in [Side::Up, Side::Down, Side::Left, Side::Right] {
            assert_eq!(panel(side).key(&s, Key::Back), Then::Close);
        }
    }

    #[test]
    fn the_camera_in_down_and_the_radio_in_right() {
        use crate::testing::Folder;
        let d = Folder::new("dji-panel");
        d.put("run/radio/dji_camera", crate::dji_set::tests::CAM, 1);
        d.put("run/radio/dji_link", "boot=b\nseq=0\ntried=0\nband=0\nband.all=Both|2.4 GHz|5.8 GHz\npower=3\nat=1000\n", 1);
        let s = |armed, on| Sees { now: 1000, on, ..sees(Some(armed)) };
        let open = |side, s: &Sees| {
            let mut p = Panel::open(side, Recorder { root: d.path(""), boot: "b".into(), ..Recorder::default() }, 1000);
            p.tick(s);
            p
        };
        let labels = |p: &Panel, s: &Sees| p.items(s).iter().map(|i| i.label.clone()).collect::<Vec<_>>();
        // also armed: DJI lets it be changed in flight
        let on = s(true, [true; 3]);
        let mut p = open(Side::Down, &on);
        assert_eq!(labels(&p, &on)[..6], ["DJI's shortcuts", "Brightness", "Defog", "Exposure", "Correction", "ISO"]);
        assert_eq!((p.key(&on, Key::Down), p.at, p.set.is_waiting()), (Then::Stay, 0, false), "the key that opened it, once more");
        (0..2).for_each(|_| _ = p.key(&on, Key::Right));
        assert_eq!((p.key(&on, Key::Up), &*p.note, &*p.items(&on)[2].value), (Then::Stay, NOT_THERE, "Not available"));
        (0..2).for_each(|_| _ = p.key(&on, Key::Right));
        assert_eq!((p.key(&on, Key::Up), &*p.note), (Then::Stay, "Only in automatic exposure"));
        p.key(&on, Key::Right);
        p.key(&on, Key::Up);
        assert_eq!((&*p.items(&on)[5].value, p.items(&on)[5].color, &*p.note), ("800", Some(WARN), ""));
        // each has its own switch
        let off = s(false, [true, false, false]);
        assert_eq!(labels(&open(Side::Down, &off), &off)[0], "DJI's shortcuts");
        assert_eq!(open(Side::Right, &off).items(&off).len(), 0);

        let free = s(false, [true; 3]);
        let mut p = open(Side::Right, &free);
        assert_eq!(labels(&p, &free), ["Channel", "Mode", "Band", "Bandwidth", "Race mode", "Transmit power"]);
        assert_eq!((p.key(&free, Key::Ok), &*p.note, p.list), (Then::Stay, NOT_THERE, None));
        (0..2).for_each(|_| _ = p.key(&free, Key::Down));
        assert_eq!((p.key(&free, Key::Ok), labels(&p, &free).len()), (Then::Stay, 3));
        p.key(&free, Key::Down);
        p.key(&free, Key::Ok);
        assert_eq!(p.items(&free)[1].value, "Set");
        assert_eq!((p.key(&free, Key::Back), p.at, labels(&p, &free).len()), (Then::Stay, 2, 6));
        assert_eq!(p.key(&free, Key::Back), Then::Close);
        let mut p = open(Side::Right, &on);
        (0..2).for_each(|_| _ = p.key(&on, Key::Down));
        p.key(&on, Key::Ok);
        assert_eq!((&*p.note, p.list), (ARMED, None));
    }

    #[test]
    fn nothing_moves_under_the_cursor() {
        use crate::testing::Folder;
        const LINK: &str = "boot=b
seq=0
tried=0
band=0
band.all=Both|2.4 GHz|5.8 GHz
power=3
at=1000
";
        let d = Folder::new("dji-panel-moves");
        let open = |side| Panel::open(side, Recorder { root: d.path(""), boot: "b".into(), ..Recorder::default() }, 1000);
        let crafts = [Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() }];
        let s = |now| Sees { now, on: [true; 3], crafts: &crafts, ..sees(Some(false)) };
        let labels = |p: &Panel| p.items(&s(1000)).iter().map(|i| i.label.clone()).collect::<Vec<_>>();
        // DJI's values come after the panel, and go when they are old
        for (side, name, text) in [(Side::Down, "run/radio/dji_camera", crate::dji_set::tests::CAM), (Side::Right, "run/radio/dji_link", LINK)] {
            let mut p = open(side);
            p.tick(&s(1000));
            let was = (labels(&p), p.at);
            d.put(name, text, 1);
            p.tick(&s(1000 + TICK_MS));
            assert_eq!((labels(&p), p.at), was, "{side:?}");
            assert!(p.items(&s(1000)).iter().any(|i| i.locked == Some(NOT_THERE)) && !p.set.choices.is_empty());
            p.idle_at = 60_000;
            p.tick(&s(20_000));
            assert!((labels(&p), p.at) == was && p.set.choices.is_empty(), "{side:?}");
        }
        // an open list goes with its values: OK starts no receiver
        d.put("run/radio/dji_link", LINK, 1);
        let mut p = open(Side::Right);
        p.tick(&s(1000));
        [Key::Down, Key::Down, Key::Ok].into_iter().for_each(|k| _ = p.key(&s(1000), k));
        assert!(p.list.is_some());
        p.idle_at = 60_000;
        p.tick(&s(20_000));
        assert_eq!((p.list, p.at), (None, NOWHERE));
        assert_eq!((p.key(&s(20_000), Key::Ok), p.at), (Then::Stay, NOWHERE));
        assert_eq!((p.key(&s(20_000), Key::Down), p.at), (Then::Stay, 0));
        // an aircraft leaves the list
        let mut p = open(Side::Right);
        let two = [crafts[0].clone(), Craft { source: Source::Hdzero, channel: "R1".into(), ..Craft::default() }];
        let all = Sees { now: 1000, crafts: &two, ..sees(Some(false)) };
        assert_eq!(p.key(&all, Key::Ok), Then::CloseAnd(Wish::Start(two[0].clone())));
        assert_eq!(p.key(&Sees { crafts: &two[1..], ..sees(Some(false)) }, Key::Ok), Then::Stay);
    }

    #[test]
    fn it_closes_by_itself() {
        let mut p = panel(Side::Left);
        assert_eq!(p.tick(&Sees { now: IDLE_MS - 1, ..sees(None) }).1, Then::Stay);
        assert_eq!(p.tick(&Sees { now: IDLE_MS, ..sees(None) }).1, Then::Close);
    }

    #[test]
    fn why_it_cannot_record() {
        let mut p = panel(Side::Up);
        p.key(&sees(None), Key::Ok);
        assert_eq!(p.note, "Recorder not ready");
        p.recorder.known = true;
        p.key(&Sees { card: false, ..sees(None) }, Key::Ok);
        assert_eq!(p.note, "No SD card");
        p.key(&Sees { cannot_write: Some("SD card write-protected"), ..sees(None) }, Key::Ok);
        assert_eq!(p.note, "SD card write-protected");
    }
}
