//! Starts plugins, watches them and stops them. Nothing else does.

mod comes_back;
mod rest;
mod unsure;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tg_plugin::wire::{self, ToCore, ToPlugin};
use tg_plugin::NETWORK_OFF_KEY;
use tg_plugin::{login, Info, Kind, Need, Network, Page, Setting, Settings, Status, INTERFACE};

use crate::clearing::{self, Clearing};
use crate::device_login;
use crate::family;
use crate::limit::Limit;
use crate::memory::Memory;
use crate::needs::{Needs, CARD_GOES, LOOKS_EVERY};
use crate::running::{Errors, Heard, Program, Running};
use crate::store::{Found, Store};
use rest::Rest;

/// Messages that may wait for the core; a plugin that says more has to wait itself.
const QUEUE: usize = 256;

/// The network makes room once in this time for one that comes before it, unless the user presses for it.
const AGAIN: Duration = Duration::from_secs(600);
/// Why it does not make room now, for the log. The last time was this long ago.
fn no_room(since: Duration) -> Option<String> {
    let left = AGAIN.checked_sub(since).filter(|left| !left.is_zero())?;
    let minutes = |time: Duration| time.as_secs().div_ceil(60);
    Some(format!(
        "Network not restarted: once in {} min, next in {} min",
        minutes(AGAIN),
        minutes(left)
    ))
}
/// The program of the video feed (not in this source) gets so much longer to end: DJI's encoder may take 20 s to open or close, and a hard end in between can
/// leave it unusable until the goggles start again. Not when the goggles go off.
const ENDS_SLOWLY: (&str, Duration) = ("feed", Duration::from_secs(10));
/// One that works for others and failed is started again after this.
const FOLLOWS_AGAIN: Duration = Duration::from_secs(10);
/// How long the network waits for one that comes before it. More than such a plugin takes at power-on.
const FIRST: Duration = Duration::from_secs(20);

/// In the log behind the name of a plugin; such a line is a warning, so that it is found among the problems.
pub const FAILED: &str = "failed: ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Off,
    /// Until what it needs is there.
    Waiting,
    Starting,
    On,
    Stopping,
    /// Why, for the user.
    Failed(String),
}

impl Phase {
    pub fn is_on(&self) -> bool {
        matches!(self, Phase::Waiting | Phase::Starting | Phase::On)
    }
}

/// For the user: what needs it did not start at power-on.
const NETWORK_OFF: &str = "Wi-Fi off";

/// As a switch in the settings.
fn switched(on: bool) -> &'static str {
    if on {
        "on"
    } else {
        "off"
    }
}

#[derive(Clone, Copy)]
pub struct Limits {
    /// Without a sign of life; more than [`wire::ALIVE`].
    pub hang: Duration,
    pub stop: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            hang: wire::HANG,
            stop: Duration::from_secs(20),
        }
    }
}

/// Where everything is.
#[derive(Clone)]
pub struct Places {
    /// `<id>.json` for each plugin in `pack`; a folder `<id>` with `info.json` and `program` for one with a file of its own.
    pub plugins: PathBuf,
    /// The file with many plugins: `<pack> <id>`.
    pub pack: PathBuf,
    pub choices: PathBuf,
    /// Each plugin gets a folder in it for its own files.
    pub folders: PathBuf,
    /// Where the errors of plugins go; `None`: where ours go.
    pub errors: Option<PathBuf>,
}

struct Entry {
    id: String,
    info: Info,
    program: Program,
    phase: Phase,
    /// The one the log knows.
    logged: Phase,
    /// After this stop it waits for what it needs again.
    again: bool,
    /// The user has it on, also while it waits or has failed. Not of one that follows others.
    wanted: bool,
    /// The user switched it off since the goggles are on.
    off_by_hand: bool,
    /// It starts by itself in a moment, see `comes_back`.
    queued: bool,
    /// It was on when the network was switched off: it comes back with it, or goes off then when it sends the picture.
    with_network: bool,
    status: Status,
    page: Page,
    running: Option<Running>,
    /// What it needs and is not there, for the user; without the network.
    missing: Option<Status>,
    /// When it crashed, until the user does something.
    crashed: Option<Instant>,
    /// There was a card when it started.
    had_card: bool,
    /// It did not end in order, and this gives back what it had.
    clearing: Option<Clearing>,
    /// That is still to begin.
    due: bool,
    /// What it asked us to log.
    said: Limit,
    rest: Rest,
    /// When it was last started for those that it follows.
    begun: Option<Instant>,
    /// The one of an earlier core still ends in order.
    earlier: Option<JoinHandle<()>>,
}

/// What a page can show of a plugin.
pub struct View<'a> {
    pub id: &'a str,
    pub info: &'a Info,
    pub phase: &'a Phase,
    pub status: &'a Status,
    pub page: &'a Page,
    pub at_power_on: bool,
}

pub struct Supervisor {
    plugins: Vec<Entry>,
    places: Places,
    store: Store,
    limits: Limits,
    /// All of it ends now.
    hurries: bool,
    memory: Option<Memory>,
    needs: Option<Needs>,
    looked: Instant,
    network: Option<Network>,
    /// The user switched it off by hand, and nobody switched it on since. Not kept: at power-on its own choice counts.
    network_off: bool,
    /// What those that also run without it know: it is off, not only out of reach.
    told_off: bool,
    /// Since when the network's start waits for one that comes before it.
    held: Option<Instant>,
    /// For this start of the network those that watch over it were started.
    guards_asked: bool,
    /// What one says that starts in a moment.
    queued: Status,
    /// When it last made room, see [`AGAIN`].
    made_room: Option<Instant>,
    runs: u64,
    tell: SyncSender<Heard>,
    told: Receiver<Heard>,
    /// See [`Self::was_damaged`].
    was_damaged: bool,
    /// When the choices that cannot be read were last tried.
    tried: Instant,
    unsure: unsure::Says,
}

impl Supervisor {
    /// Nothing starts yet, and what plugins of an earlier core left running ends.
    pub fn open(places: Places, limits: Limits) -> io::Result<Self> {
        fs::create_dir_all(&places.folders)?;
        let mut plugins = vec![];
        for item in fs::read_dir(&places.plugins)? {
            let item = item?.path();
            if !item.is_dir() && item.extension() != Some("json".as_ref()) {
                continue;
            }
            match load(&places, &item) {
                Ok(mut entry) => {
                    if entry.id == ENDS_SLOWLY.0 {
                        let longest = limits.stop + ENDS_SLOWLY.1;
                        entry.earlier = family::end_later(&entry.program.mark, longest);
                    } else {
                        family::end(&entry.program.mark);
                    }
                    entry.due = clearing::is_due(&places.folders.join(&entry.id));
                    plugins.push(entry);
                }
                Err(e) => eprintln!("{}: left out: {e}", item.display()),
            }
        }
        plugins.sort_by(|a, b| a.id.cmp(&b.id));
        let (tell, told) = mpsc::sync_channel(QUEUE);
        let store = Store::open(&places.choices);
        let mut core = Supervisor {
            plugins,
            places,
            store,
            limits,
            hurries: false,
            memory: None,
            needs: None,
            looked: Instant::now(),
            network: None,
            network_off: false,
            told_off: true,
            held: None,
            guards_asked: false,
            queued: comes_back::queued(),
            made_room: None,
            runs: 0,
            tell,
            told,
            was_damaged: false,
            tried: Instant::now(),
            unsure: unsure::Says::new(),
        };
        core.settle();
        Ok(core)
    }

    /// From now on services end before DJI's programs when memory runs out, and none starts when little is left; both only
    /// while that is switched on.
    pub fn watch_memory(&mut self, memory: Memory) {
        self.memory = Some(memory);
    }

    /// From now on a service that needs the card, USB or the screen waits until that is there.
    pub fn watch_needs(&mut self, needs: Needs) {
        self.needs = Some(needs);
    }

    pub fn view(&self) -> impl Iterator<Item = View<'_>> {
        self.plugins.iter().map(|p| View {
            id: &p.id,
            info: &p.info,
            phase: p.shown_phase(),
            status: if p.is_queued() {
                &self.queued
            } else {
                self.says(p).unwrap_or(&p.status)
            },
            page: &p.page,
            at_power_on: self.store.now.at_power_on.contains(&p.id),
        })
    }

    pub fn network(&self) -> Option<&Network> {
        self.network.as_ref()
    }

    /// Whether nobody has chosen anything on these goggles yet.
    pub fn is_new(&self) -> bool {
        self.store.found == Found::New
    }

    /// From now on it is not new, also when all of it is the default.
    pub fn keep_all(&mut self) -> io::Result<()> {
        self.store.keep(self.store.now.clone())
    }

    /// Everything off. What is not gone by then is ended.
    pub fn shut_down(&mut self, within: Duration) {
        let by = Instant::now() + within;
        self.limits.stop = self.limits.stop.min(within);
        self.hurries = true;
        for i in 0..self.plugins.len() {
            self.plugins[i].again = false;
            self.stop(i, false);
        }
        while self.plugins.iter().any(Entry::is_busy) && Instant::now() < by {
            self.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        let mut late: Vec<_> = self
            .plugins
            .iter_mut()
            .filter_map(|p| p.running.take())
            .collect();
        // all of them first: tinkerglass may end us while we wait for one
        late.iter_mut().for_each(Running::kill);
        for running in late {
            running.end();
        }
        for p in &mut self.plugins {
            if let Some(clearing) = p.clearing.take() {
                clearing.end(&p.id, &p.program);
            }
        }
        self.plugins.iter_mut().for_each(Entry::log_phase);
    }

    pub fn keep_at_power_on(&mut self, id: &str, on: bool) -> io::Result<()> {
        let i = self.find(id).ok_or(io::ErrorKind::NotFound)?;
        let mut new = self.store.now.clone();
        if on {
            new.at_power_on.insert(id.into());
            new.lost &= !self.plugins[i].info.gives.contains(&Need::Network);
        } else {
            new.at_power_on.remove(id);
        }
        self.store.keep(new)?;
        if on {
            let chosen = self.plugins.iter_mut().filter(|p| p.id == id);
            chosen.for_each(|p| p.off_by_hand = false);
        }
        Ok(())
    }

    /// Stored, and told to the plugin when it runs.
    pub fn set(&mut self, id: &str, key: &str, value: &str) -> io::Result<()> {
        self.set_all(id, Settings::from([(key.into(), value.into())]))
    }

    /// Of the whole device, see [`tg_plugin::login`]. `Err`: why not, for the user.
    pub fn set_login(&mut self, key: &str, value: &str) -> Result<(), String> {
        login::check(key, value)?;
        self.give_up_for(key, value);
        let mut new = self.store.now.clone();
        let ours = new.settings.entry(login::ID.into()).or_default();
        let is_other = ours.insert(key.into(), value.into()).as_deref() != Some(value);
        let kept = if is_other {
            self.store.keep_and_clear(new)
        } else {
            self.store.keep(new)
        };
        kept.map_err(|e| format!("Not saved: {e}"))?;
        let given = device_login::given(&self.store.now);
        let is_it = |k: &String| k.strip_prefix("login.") == Some(key);
        for (key, value) in given.into_iter().filter(|(k, _)| is_it(k)) {
            for p in self.plugins.iter_mut().filter(|p| p.info.login) {
                p.send(&ToPlugin::Setting {
                    key: key.clone(),
                    value: value.clone(),
                });
            }
        }
        Ok(())
    }

    /// The user name of the whole device, and whether there is a password.
    pub fn login(&self) -> (String, bool) {
        let now = &self.store.now;
        (device_login::user(now), device_login::read(now).is_some())
    }

    /// What a plugin starts with.
    fn given(&self, i: usize) -> Settings {
        let p = &self.plugins[i];
        let mut all = self.settings(&p.id);
        if p.info.login {
            all.extend(device_login::given(&self.store.now));
        }
        if p.info.uses_network {
            all.insert(NETWORK_OFF_KEY.into(), switched(self.told_off).into());
        }
        all
    }

    /// All of them or none.
    fn set_all(&mut self, id: &str, mut changes: Settings) -> io::Result<()> {
        let i = self.find(id).ok_or(io::ErrorKind::NotFound)?;
        let all = &self.plugins[i].info.settings;
        for (key, value) in &changes {
            let setting = all.iter().find(|s| s.key == *key);
            if !setting.ok_or(io::ErrorKind::NotFound)?.allows(value) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
        }
        let is_emptied = |key: &String| changes.get(key).is_some_and(String::is_empty);
        // a yes was for what was there before
        let is_yes = |s: &Setting| s.kind == Kind::Switch;
        let now = self.settings(id);
        let is_other = |key: &String| {
            changes
                .get(key)
                .is_some_and(|new| now.get(key) != Some(new))
        };
        let along: Vec<&Setting> = all
            .iter()
            .filter(|s| is_emptied(&s.goes_with) || is_yes(s) && is_other(&s.goes_with))
            .filter(|s| !changes.contains_key(&s.key))
            .collect();
        let mut new = self.store.now.clone();
        let chosen = new.settings.entry(id.into()).or_default();
        chosen.extend(changes.clone());
        for gone in &along {
            chosen.remove(&gone.key);
        }
        new.lost &= !self.plugins[i].info.gives.contains(&Need::Network);
        let forgotten: Settings = along
            .iter()
            .map(|s| (s.key.clone(), s.default.clone()))
            .collect();
        changes.extend(forgotten);
        if drops_a_secret(all, self.store.now.settings.get(id), &changes) {
            self.store.keep_and_clear(new)?;
        } else {
            self.store.keep(new)?;
        }
        for (key, value) in changes {
            self.plugins[i].send(&ToPlugin::Setting { key, value });
        }
        Ok(())
    }

    /// Every setting of a plugin: what the user chose. Where that is not allowed: its closed value if it has one, else the default.
    pub fn settings(&self, id: &str) -> Settings {
        let chosen = self.store.now.settings.get(id);
        let Some(i) = self.find(id) else {
            return Settings::new();
        };
        let all = self.plugins[i].info.settings.iter();
        all.map(|s| {
            let closed = || s.unsure.as_ref().unwrap_or(&s.default);
            let value = match chosen.and_then(|c| c.get(&s.key)) {
                Some(value) if s.allows(value) => value,
                Some(_) => closed(),
                None => &s.default,
            };
            (s.key.clone(), value.clone())
        })
        .collect()
    }

    /// As the user chose it, unchecked; `None`: nobody did.
    pub fn chosen(&self, id: &str, key: &str) -> Option<&str> {
        let value = self.store.now.settings.get(id)?.get(key)?;
        Some(value)
    }

    /// Whether there is anything to press.
    pub fn press(&mut self, id: &str, row: &str) -> bool {
        let Some(i) = self
            .find(id)
            .filter(|i| self.plugins[*i].phase == Phase::On)
        else {
            return false;
        };
        self.press_one(i, row)
    }

    /// Whether it has no switch: it is on with others.
    pub fn follows(&self, id: &str) -> bool {
        let found = self.find(id).map(|i| &self.plugins[i].info.follows);
        found.is_some_and(|others| !others.is_empty())
    }

    pub fn has(&self, id: &str) -> bool {
        self.find(id).is_some()
    }

    /// On: first what it needs, and what went off with it. Off: also what needs it, see `step`.
    pub fn switch(&mut self, id: &str, on: bool) {
        let Some(i) = self.find(id) else { return };
        let gives = self.giver() == Some(i);
        let p = &mut self.plugins[i];
        (p.wanted, p.off_by_hand) = (on, !on);
        if gives {
            self.network_off = !on;
        }
        if gives && !on {
            let network = self.network.is_some();
            for p in &mut self.plugins {
                let uses = p.info.needs.contains(&Need::Network) || p.info.sends_screen && network;
                p.with_network |= uses && p.phase.is_on();
            }
        }
        self.switch_one(i, on);
        if !on {
            self.forget_failure(i);
        }
        if gives && on {
            for other in 0..self.plugins.len() {
                if self.plugins[other].with_network {
                    let sends = self.plugins[other].info.sends_screen;
                    self.plugins[other].wanted = !sends;
                    self.switch_one(other, !sends);
                }
            }
        }
    }

    /// Off, and no longer failed: who needs it waits for one that failed.
    fn forget_failure(&mut self, i: usize) {
        let p = &mut self.plugins[i];
        if matches!(p.phase, Phase::Failed(_)) {
            // it may still be busy with its end
            p.phase = match p.running {
                Some(_) => Phase::Stopping,
                None => Phase::Off,
            };
            p.status = Status::default();
        }
    }

    /// To those that also run without it: they say why there is none.
    fn tell_network_off(&mut self) {
        let off = self
            .giver()
            .is_some_and(|g| self.plugins[g].phase == Phase::Off);
        if self.told_off == off {
            return;
        }
        self.told_off = off;
        let value = switched(off);
        for p in self.plugins.iter_mut().filter(|p| p.info.uses_network) {
            p.send(&ToPlugin::Setting {
                key: NETWORK_OFF_KEY.into(),
                value: value.into(),
            });
        }
    }

    fn switch_one(&mut self, i: usize, on: bool) {
        // a new start of the network, not one more who needs it
        if self.giver() == Some(i) && !(on && self.plugins[i].phase.is_on()) {
            self.guards_asked = false;
            self.held = None;
        }
        let p = &mut self.plugins[i];
        p.crashed = None;
        p.with_network = false;
        p.queued = false;
        if !on {
            p.again = false;
            if p.phase == Phase::Off {
                p.status = Status::default();
            }
            self.stop(i, false);
        } else if p.running.is_some() && !matches!(p.phase, Phase::Starting | Phase::On) {
            // still busy with its end
            p.phase = Phase::Stopping;
            p.again = true;
        } else if !p.phase.is_on() {
            p.phase = Phase::Waiting;
            p.status = Status::default();
            if p.info.needs.contains(&Need::Network) && self.network.is_none() {
                self.switch_giver_on(i);
            } else if p.info.uses_network && self.network.is_none() && !self.network_off {
                self.switch_giver_on_if_any();
            }
            self.look(i);
            if self.plugins[i].info.before_network {
                self.network_again();
            }
        }
    }

    /// The network that runs is put behind the one that is switched on now.
    fn network_again(&mut self) {
        if let Some(g) = self.giver() {
            if matches!(self.plugins[g].phase, Phase::Starting | Phase::On) {
                self.stop(g, true);
            }
        }
    }

    /// One that comes before the network waits until that has let the Wi-Fi go, and the network waits for its first status.
    fn has_its_turn(&mut self, i: usize) -> bool {
        let p = &self.plugins[i];
        if p.info.before_network {
            let stops = |g: usize| self.plugins[g].phase == Phase::Stopping;
            return !self.giver().is_some_and(stops);
        }
        if self.giver() != Some(i) {
            return true;
        }
        self.start_guards();
        let is_open = |p: &Entry| {
            let is_there = if p.info.guards_network {
                p.phase == Phase::On
            } else {
                !p.status.text.is_empty()
            };
            let starts = p.phase.is_on() && p.missing.is_none() && !is_there;
            starts || p.phase == Phase::Stopping || p.clearing.is_some() || p.due
        };
        let first = |p: &&Entry| p.info.before_network || p.info.guards_network;
        if !self.plugins.iter().filter(first).any(is_open) {
            self.held = None;
            return true;
        }
        let since = *self.held.get_or_insert_with(Instant::now);
        let is_late = since.elapsed() >= FIRST;
        if is_late {
            self.held = None;
        }
        is_late
    }

    /// For one that also runs without it.
    fn switch_giver_on_if_any(&mut self) {
        if let Some(g) = self.giver() {
            let id = self.plugins[g].id.clone();
            self.switch(&id, true);
        }
    }

    fn switch_giver_on(&mut self, i: usize) {
        match self.giver() {
            Some(g) if g != i => {
                let id = self.plugins[g].id.clone();
                self.switch(&id, true);
            }
            _ => self.plugins[i].phase = Phase::Failed("No network".into()),
        }
    }

    /// Call it often. True: something the user can see changed.
    pub fn step(&mut self) -> bool {
        let mut changed = self.read_again();
        for _ in 0..QUEUE {
            let Ok((run, message)) = self.told.try_recv() else {
                break;
            };
            let from = |p: &Entry| p.running.as_ref().is_some_and(|r| r.run == run);
            if let Some(i) = self.plugins.iter().position(from) {
                changed |= self.hear(i, message);
            }
        }
        let looks = self.looked.elapsed() >= LOOKS_EVERY;
        if looks {
            self.looked = Instant::now();
        }
        for i in 0..self.plugins.len() {
            let was = self.plugins[i].phase.clone();
            if looks {
                self.look(i);
            }
            changed |= self.follow_needs(i);
            self.follow_others(i);
            self.watch(i);
            self.follow_network(i);
            changed |= self.plugins[i].phase != was;
            self.plugins[i].log_phase();
        }
        self.tell_network_off();
        changed
    }

    fn hear(&mut self, i: usize, message: Option<ToCore>) -> bool {
        let p = &mut self.plugins[i];
        if let Some(running) = &mut p.running {
            running.heard = Instant::now();
        }
        match message {
            None => self.gone(i),
            Some(ToCore::Started) if p.phase == Phase::Starting => p.phase = Phase::On,
            Some(ToCore::Started) if p.phase == Phase::On => {
                p.is_awake();
                return false;
            }
            Some(ToCore::Started | ToCore::Alive) => return false,
            Some(ToCore::Failed(why)) => self.failed(i, why),
            Some(ToCore::NotGivenBack(why)) => {
                // it is about to end, and is not started again by itself
                p.again = false;
                p.phase = Phase::Failed(why);
            }
            Some(ToCore::Status(status)) => p.status = status,
            Some(ToCore::Page(page)) => p.page = page,
            Some(ToCore::Network(network)) if p.info.gives.contains(&Need::Network) => {
                self.set_network(network)
            }
            Some(ToCore::Network(_)) => eprintln!("{}: it does not make the network", p.id),
            Some(ToCore::Settings(changes)) => {
                let id = p.id.clone();
                if let Err(e) = self.set_all(&id, changes) {
                    eprintln!("{id}: its settings stay as they are: {e}");
                }
            }
            Some(ToCore::Log(text)) => {
                p.said.say(&p.id, &text);
                return false;
            }
            Some(ToCore::Again { pressed }) if p.info.before_network && p.phase == Phase::On => {
                let last = self.made_room.filter(|_| !pressed);
                if let Some(why) = last.and_then(|at| no_room(at.elapsed())) {
                    p.said.say(&p.id, &why);
                    return false;
                }
                self.made_room = Some(Instant::now());
                self.stop(i, true);
                self.network_again();
            }
            Some(ToCore::Again { .. }) => return false,
            Some(ToCore::Rest { pressed }) => {
                self.rest(i, pressed);
                return false;
            }
            Some(ToCore::Close) => {
                p.wanted = false;
                self.stop(i, false)
            }
        }
        true
    }

    /// It said so itself, and has the time of a stop to give everything back.
    fn failed(&mut self, i: usize, why: String) {
        let by = Instant::now() + self.time_to_end(i);
        let p = &mut self.plugins[i];
        if p.phase == Phase::Stopping {
            return;
        }
        p.phase = Phase::Failed(why);
        if let Some(running) = &mut p.running {
            running.stop_by = Some(by);
        }
    }

    fn gone(&mut self, i: usize) {
        let p = &mut self.plugins[i];
        let Some(running) = p.running.take() else {
            return;
        };
        let (killed, was_told) = (running.killed, running.stop_by.is_some());
        let well = running.end() && !killed;
        if well {
            clearing::unmark(&self.places.folders.join(&p.id));
            if was_told && self.rested(i) {
                return;
            }
        }
        let p = &mut self.plugins[i];
        p.rest = Rest::default();
        p.page = Page::default();
        p.status = Status::default();
        p.phase = match std::mem::replace(&mut p.phase, Phase::Off) {
            Phase::Failed(why) => Phase::Failed(why),
            Phase::Stopping if std::mem::take(&mut p.again) => Phase::Waiting,
            Phase::Stopping => Phase::Off,
            _ if well => {
                p.wanted = false;
                Phase::Off
            }
            _ => {
                p.crashed = Some(Instant::now());
                Phase::Failed("Crashed".into())
            }
        };
        if !well && p.info.clears {
            p.due = true;
        }
        if p.info.gives.contains(&Need::Network) {
            self.set_network(None);
        }
        // before it starts again: while it stopped nobody looked
        self.look(i);
    }

    fn set_network(&mut self, network: Option<Network>) {
        if self.network == network {
            return;
        }
        self.network = network;
        let message = ToPlugin::Network(self.network.clone());
        for p in &mut self.plugins {
            p.send(&message);
        }
    }

    /// Whether what it needs is there. Only for one that is on, or that crashed because the card went.
    fn look(&mut self, i: usize) {
        let p = &mut self.plugins[i];
        let Some(needs) = &self.needs else { return };
        let runs = matches!(p.phase, Phase::Starting | Phase::On);
        p.missing = (runs || p.phase == Phase::Waiting)
            .then(|| needs.missing(&p.info, runs))
            .flatten();
        let went = p.crashed.is_some_and(|at| at.elapsed() < CARD_GOES)
            // without a card at its start it crashed for another reason, and would do so again and again
            && (p.info.needs.contains(&Need::Card) || p.info.reads_card && p.had_card)
            && !needs.has_card();
        if went {
            p.crashed = None;
            p.phase = Phase::Waiting;
            p.missing = needs.missing(&p.info, false);
        }
    }

    /// It says what it waits for, or stops until that is back. True: that is another text than before.
    fn follow_needs(&mut self, i: usize) -> bool {
        let p = &mut self.plugins[i];
        match p.phase {
            Phase::Waiting => {
                let says = p.missing.clone().unwrap_or_default();
                std::mem::replace(&mut p.status, says) != p.status
            }
            Phase::Starting | Phase::On if p.missing.is_some() => {
                self.stop(i, true);
                false
            }
            _ => false,
        }
    }

    /// It is on while one of them is that it works for.
    fn follow_others(&mut self, i: usize) {
        let p = &self.plugins[i];
        if p.info.follows.is_empty() {
            return;
        }
        let runs = |p: &Entry| matches!(p.phase, Phase::Starting | Phase::On);
        let is_wanted = |p: &&Entry| self.plugins[i].info.follows.contains(&p.id) && runs(p);
        let is_wanted = self.plugins.iter().any(|p| is_wanted(&p));
        let may_again = p.begun.is_none_or(|at| at.elapsed() >= FOLLOWS_AGAIN);
        match p.phase {
            Phase::Off if is_wanted => {}
            Phase::Stopping if is_wanted && !p.again => {}
            Phase::Failed(_) if is_wanted && may_again && p.running.is_none() => {}
            Phase::Failed(_) if !is_wanted && p.running.is_none() => {
                self.plugins[i].phase = Phase::Off;
                return;
            }
            _ if !is_wanted && (p.phase.is_on() || p.again) => return self.switch_one(i, false),
            _ => return,
        }
        self.plugins[i].begun = Some(Instant::now());
        self.switch_one(i, true);
    }

    /// Time that ran out, and a start that can go ahead
    fn watch(&mut self, i: usize) {
        let (now, limits) = (Instant::now(), self.limits);
        let network = self.network.is_some();
        let has_turn =
            self.plugins[i].phase != Phase::Waiting || !self.holds(i) && self.has_its_turn(i);
        let p = &mut self.plugins[i];
        if let Some(clearing) = p.clearing.take() {
            p.clearing = clearing.step(&p.id, &p.program);
        } else if std::mem::take(&mut p.due) {
            p.clear_up(&self.places, self.memory.as_ref().and_then(Memory::score));
        }
        if let Some(running) = &mut p.running {
            if running.killed {
                // the reader says when it is gone
            } else if running.stop_by.is_some_and(|by| now >= by) {
                running.kill();
            } else if running.stop_by.is_none() && now.duration_since(running.heard) > limits.hang {
                running.kill();
                p.phase = Phase::Failed("Not responding".into());
            }
        } else if p.phase == Phase::Waiting
            && p.clearing.is_none()
            && p.missing.is_none()
            && p.earlier.as_ref().is_none_or(JoinHandle::is_finished)
            && has_turn
            && (network || !p.info.needs.contains(&Need::Network))
        {
            self.launch(i);
        }
    }

    /// The network went: who needs it stops, and waits unless the user switched the network off. One that failed comes back when
    /// it is tried again, and is its own fault, not theirs
    fn follow_network(&mut self, i: usize) {
        if !self.plugins[i].info.needs.contains(&Need::Network) {
            return;
        }
        let comes_back = self.giver().is_some_and(|g| {
            let p = &self.plugins[g];
            p.phase.is_on() || p.again || matches!(p.phase, Phase::Failed(_))
        });
        let gone = self.network.is_none();
        let p = &mut self.plugins[i];
        if p.phase == Phase::Off && p.wanted && !p.queued && !comes_back {
            // it ran until then; the user has it on
            p.status.text = NETWORK_OFF.into();
        }
        if !gone {
            return;
        }
        p.with_network |= p.phase.is_on() && !comes_back;
        match p.phase {
            Phase::Waiting if !comes_back => {
                p.phase = Phase::Off;
                p.status.text = NETWORK_OFF.into();
            }
            Phase::Starting | Phase::On => self.stop(i, comes_back),
            _ => {}
        }
    }

    fn launch(&mut self, i: usize) {
        if let Some(why) = self.memory.as_ref().and_then(Memory::too_little) {
            self.plugins[i].phase = Phase::Failed(why);
            return;
        }
        self.launch_now(i);
    }

    /// However little memory is left.
    fn launch_now(&mut self, i: usize) {
        self.runs += 1;
        if self.giver() == Some(i) {
            self.guards_asked = false;
            self.tell_unguarded();
        }
        let id = &self.plugins[i].id;
        let folder = self.places.folders.join(id);
        let made = if self.plugins[i].info.clears {
            clearing::mark(&folder)
        } else {
            fs::create_dir_all(&folder)
        };
        let first = ToPlugin::Start {
            settings: self.given(i),
            network: self.network.clone(),
            folder,
        };
        let has_card = self.needs.as_ref().is_some_and(Needs::has_card);
        let p = &mut self.plugins[i];
        p.had_card = has_card;
        let file = self.places.errors.as_deref();
        let errors = file.map(|file| Errors { id: &p.id, file });
        match made.and_then(|()| {
            Running::launch(
                &p.program,
                self.memory.as_ref().and_then(Memory::score),
                errors,
                self.runs,
                &first,
                self.tell.clone(),
            )
        }) {
            Ok(running) => {
                p.running = Some(running);
                p.phase = Phase::Starting;
            }
            Err(e) => {
                eprintln!("{}: {e}", p.id);
                p.phase = Phase::Failed("Start failed".into());
            }
        }
    }

    fn time_to_end(&self, i: usize) -> Duration {
        let is_slow = self.plugins[i].id == ENDS_SLOWLY.0 && !self.hurries;
        self.limits.stop
            + if is_slow {
                ENDS_SLOWLY.1
            } else {
                Duration::ZERO
            }
    }

    fn stop(&mut self, i: usize, again: bool) {
        let by = Instant::now() + self.time_to_end(i);
        let p = &mut self.plugins[i];
        if !p.phase.is_on() {
            return;
        }
        p.rest = Rest::default();
        let Some(running) = &mut p.running else {
            p.phase = if again { Phase::Waiting } else { Phase::Off };
            p.status = Status::default();
            p.page = Page::default();
            return;
        };
        running.stop_by = Some(by);
        running.send(&ToPlugin::Stop);
        p.phase = Phase::Stopping;
        p.again = again;
    }

    fn giver(&self) -> Option<usize> {
        self.plugins
            .iter()
            .position(|p| p.info.gives.contains(&Need::Network))
    }

    fn find(&self, id: &str) -> Option<usize> {
        self.plugins.iter().position(|p| p.id == id)
    }
}

impl Entry {
    fn is_busy(&self) -> bool {
        self.running.is_some() || self.clearing.is_some() || self.due
    }

    fn clear_up(&mut self, places: &Places, score: Option<i32>) {
        let folder = places.folders.join(&self.id);
        match Clearing::start(&self.id, &self.program, score, &folder) {
            Ok(clearing) => self.clearing = Some(clearing),
            Err(e) => eprintln!("{}: it cannot be cleared up after: {e}", self.id),
        }
    }

    /// What became of it, and why, is in the log also when nobody looked at the page.
    fn log_phase(&mut self) {
        if self.logged == self.phase {
            return;
        }
        match &self.phase {
            Phase::Off => eprintln!("{}: off", self.id),
            Phase::Waiting => {
                let what = self.missing.as_ref().map(|m| m.text.as_str());
                let network = self.info.needs.contains(&Need::Network);
                let what = what.or(network.then_some("the network"));
                eprintln!("{}: waits: {}", self.id, what.unwrap_or("not ready"))
            }
            Phase::Starting => eprintln!("{}: starting", self.id),
            Phase::On => eprintln!("{}: on", self.id),
            Phase::Stopping => eprintln!("{}: stopping", self.id),
            Phase::Failed(why) => eprintln!("{}: {FAILED}{why}", self.id),
        }
        self.logged = self.phase.clone();
    }

    fn send(&mut self, message: &ToPlugin) {
        if let Some(running) = self.running.as_mut().filter(|r| r.stop_by.is_none()) {
            running.send(message);
        }
    }
}

/// Whether a password that was kept is deleted or changed with these, or the name that it goes with. One that belongs to no name (a login,
/// a phrase) counts also when none is known: it may be in a copy. A network that is added drops nothing.
fn drops_a_secret(all: &[Setting], was: Option<&Settings>, changes: &Settings) -> bool {
    let is_secret = |s: &Setting| s.kind == Kind::Text { secret: true };
    let names_one = |key: &str| all.iter().any(|s| is_secret(s) && s.goes_with == key);
    let mut concerned = all
        .iter()
        .filter(|s| is_secret(s) || names_one(&s.key))
        .filter_map(|s| Some((s, changes.get(&s.key)?)));
    concerned.any(|(s, new)| {
        let old = was.and_then(|w| w.get(&s.key)).unwrap_or(&s.default);
        let is_alone = is_secret(s) && s.goes_with.is_empty();
        old != new && (is_alone || !old.is_empty())
    })
}

fn load(places: &Places, item: &Path) -> Result<Entry, Box<dyn std::error::Error>> {
    let alone = item.is_dir();
    let name = if alone {
        item.file_name()
    } else {
        item.file_stem()
    };
    let id = name
        .and_then(|n| n.to_str())
        .ok_or("invalid name")?
        .to_string();
    let info = if alone {
        item.join("info.json")
    } else {
        item.into()
    };
    let info: Info = serde_json::from_slice(&fs::read(info)?)?;
    if info.interface != INTERFACE {
        return Err(format!("made for interface {}, this is {INTERFACE}", info.interface).into());
    }
    // the same in every version, so that one of an earlier version is found too
    let mark = family::mark(&places.folders, &id);
    let program = if alone {
        Program {
            file: item.join("program"),
            args: vec![],
            mark,
        }
    } else {
        Program {
            file: places.pack.clone(),
            args: vec![id.clone()],
            mark,
        }
    };
    Ok(Entry {
        id,
        info,
        program,
        phase: Phase::Off,
        logged: Phase::Off,
        again: false,
        status: Status::default(),
        page: Page::default(),
        running: None,
        missing: None,
        crashed: None,
        had_card: false,
        wanted: false,
        off_by_hand: false,
        queued: false,
        with_network: false,
        clearing: None,
        due: false,
        said: Limit::new(Instant::now()),
        begun: None,
        earlier: None,
        rest: Rest::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_restart_of_network_is_said() {
        let at = |s| no_room(Duration::from_secs(s));
        let said = |left| {
            Some(format!(
                "Network not restarted: once in 10 min, next in {left} min"
            ))
        };
        assert_eq!((at(0), at(241), at(599)), (said(10), said(6), said(1)));
        assert_eq!((at(600), at(5000)), (None, None));
    }
}
