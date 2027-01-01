//! What tinkerglass keeps and says about each part: its settings, its switches, its status file. And what a press asks of it.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use home_ui::contract::{FILE_GUI_HIDE, FILE_LAUNCH, FILE_POPUP_LOCK, FILE_STATUS, PATH_CONFIG, PATH_RUN};
use home_ui::tg;

use super::files::switch;
use super::{Entry, Part, Parts, Peer, Press, Status, Tone, HOME};
use crate::behind::ROOM;
use crate::field::{Field, Kind};
use crate::fpvos::power::{self, Shown};
use crate::fpvos::ME;
use crate::notes::{self, OnDisk};
use crate::own_set::Values;
use crate::region;
use crate::scan::cut;

/// A switch that does not do what it was asked is believed again after this
const WANT_MS: i64 = 8000;
/// TG_HOME_STATUS_MAX
const STATUS_MOST: u64 = 2048;
const PEERS: usize = 8;
/// tgc_cfg_set reads no more of a part's settings
const SETTINGS: u64 = 8191;

/// HDZero's DVR format: "Both", or a choice from before it had this name, still works there but is no option any more, and
/// tinkerglass says the default for it. So: as the file has it (forks/open_ofdm, view/rec_mode.h)
fn recording(file: &str) -> Option<&'static str> {
    let has = |line: &str| file.split('\n').any(|l| l == line);
    if file.split('\n').any(|l| l.starts_with("recording=")) {
        return has("recording=Both").then_some("Both");
    }
    let old = [("cells=Off", "DJI (30 fps)"), ("cells=Lossless only", "Lossless (60 fps)"), ("cells=Both", "Both")];
    old.into_iter().find(|(line, _)| has(line)).map(|(_, value)| value)
}

/// Whether Home's file says what the front camera is. That is on as delivered, and the core takes a file that it cannot read, or a value that
/// it does not know, as the delivered one: where nobody can tell what was in it, somebody may have turned the camera off
fn tells_of_room(was: &OnDisk) -> bool {
    let OnDisk::Text(text) = was else { return *was == OnDisk::Missing };
    let is_line = |l: &str| l.trim().is_empty() || l.trim_start().starts_with('#') || l.contains('=');
    let can_be = |v: &str| matches!(v, "0" | "false" | "off" | "1" | "true" | "on");
    text.split('\n').all(is_line) && notes::field(text, ROOM).is_none_or(can_be)
}

impl Field {
    /// As it is kept
    fn kept<'v>(&self, value: &'v str) -> &'v str {
        match (self.kind, value) {
            (Kind::Switch, "on" | "1") => "1",
            (Kind::Switch, _) => "0",
            _ => value,
        }
    }

    /// As it is kept, when it can be a value of this one
    pub(crate) fn kept_if_right(&self, value: &str) -> Option<String> {
        let is_right = match self.kind {
            Kind::Switch => matches!(value, "0" | "1"),
            Kind::Choice => self.choices.iter().any(|c| c == value),
            Kind::Number => value.parse().is_ok_and(|n: i32| (self.min..=self.max).contains(&n)),
            Kind::Text | Kind::Secret => false,
        };
        is_right.then(|| value.to_owned())
    }

    fn take(&mut self, value: &str) {
        self.value = match self.kind {
            Kind::Switch => switch(value),
            Kind::Secret => if value.is_empty() { "" } else { "set" }.into(),
            _ => cut(value, 127).to_owned(),
        };
    }
}

impl Part {
    /// Its settings as they are kept now
    pub fn look_at_settings(&mut self) {
        self.look_at_kept();
        if let Err(why) = self.shut_room() {
            tg::log('W', &format!("front camera off, not saved: {why}"));
        }
    }

    /// The front camera is off where nobody can tell what it was (`tells_of_room`). It is written, too: whoever writes the next setting
    /// leaves a whole file, which would say nothing of it. Not over a file that the storage does not give
    fn shut_room(&mut self) -> io::Result<()> {
        let Some(f) = self.fields.iter_mut().find(|f| f.key == ROOM).filter(|_| self.id == HOME) else { return Ok(()) };
        let file = tg::path(&format!("{PATH_CONFIG}/{HOME}.conf"));
        let was = notes::on_disk(&file, SETTINGS, |_| true);
        if tells_of_room(&was) {
            return Ok(());
        }
        f.take("0");
        if was == OnDisk::Unreadable {
            return Ok(());
        }
        notes::make_way_for_anything(&file, SETTINGS)?;
        tg::set(HOME, ROOM, "0")
    }

    fn look_at_kept(&mut self) {
        if self.id == ME {
            self.region = Some(region::look(&tg::path(region::FILE), &tg::path(region::CHOSEN)));
            self.lay_held();
        }
        // the core knows only its own
        let is_kept = |f: &Field| power::what(&f.key).is_none();
        let keys: Vec<&str> = self.fields.iter().filter(|f| is_kept(f)).map(|f| &*f.key).collect();
        let Some(values) = tg::settings(&self.id, &keys) else { return };
        self.fields.iter_mut().filter(|f| is_kept(f)).zip(values).for_each(|(f, value)| f.take(&value));
        for (key, value) in &self.moved {
            self.fields.iter_mut().filter(|f| f.key == *key).for_each(|f| f.take(value));
        }
        self.lay_own_over();
        if self.id == "open_ofdm" {
            let file = notes::beginning(&tg::path(&format!("{PATH_CONFIG}/open_ofdm.conf")), 8190).unwrap_or_default();
            if let (Some(f), Some(value)) = (self.fields.iter_mut().find(|f| f.key == "recording"), recording(&file)) {
                f.value = value.into();
            }
        }
    }

    /// What fpvOS's session says now
    pub fn holds(&mut self, shown: Shown) {
        self.held = shown;
        self.lay_held();
    }

    fn lay_held(&mut self) {
        for f in &mut self.fields {
            let Some(what) = power::what(&f.key) else { continue };
            let held = self.held.field(what);
            *f = self.region.as_ref().map_or_else(|| held.clone(), |r| r.cut(&held));
            let news = self.held.news(what);
            if !news.is_empty() {
                f.help = news.into();
            }
        }
    }

    fn lay_own_over(&mut self) {
        self.common.clear();
        for (key, value) in &self.own {
            let Some(f) = self.fields.iter_mut().find(|f| f.key == *key) else { continue };
            self.common.push((key.clone(), f.kept(&f.value).to_owned()));
            if let Some(value) = value {
                f.take(value);
            }
        }
    }

    /// The drone that is on keeps these settings for itself. One that cannot be is as for all drones, alone
    pub fn lend(&mut self, keys: &[&str], values: &Values) {
        let right = |key: &str| self.field(key).and_then(|f| f.kept_if_right(values.get(key)?));
        let own: Vec<_> = keys.iter().filter(|k| self.field(k).is_some()).map(|k| ((*k).to_owned(), right(k))).collect();
        if own != self.own {
            self.give_back();
            self.own = own;
            self.lay_own_over();
        }
    }

    /// The kept values count again
    fn give_back(&mut self) {
        for (key, value) in std::mem::take(&mut self.common) {
            self.fields.iter_mut().filter(|f| f.key == key).for_each(|f| f.take(&value));
        }
        self.own.clear();
    }

    /// What this one of the drone is now. `None`: the common one counts
    pub fn own_value(&self, key: &str) -> Option<&str> {
        self.own.iter().find(|(k, _)| k == key)?.1.as_deref()
    }

    /// As it is kept: with a drone's own it is what counts for the others
    pub fn value(&self, key: &str, common: bool) -> Option<String> {
        let kept = self.common.iter().find(|(k, _)| k == key).filter(|_| common).map(|(_, v)| v.clone());
        kept.or_else(|| self.field(key).map(|f| f.kept(&f.value).to_owned()))
    }

    /// Whether it is one of the drone's
    fn set_own(&mut self, key: &str, value: &str) -> bool {
        let (Some(own), Some(f)) = (self.own.iter_mut().find(|(k, _)| k == key), self.fields.iter_mut().find(|f| f.key == key)) else { return false };
        // as with tinkerglass: what it cannot be is not taken
        if let Some(value) = f.kept_if_right(f.kept(value)) {
            f.take(&value);
            own.1 = Some(value);
        }
        true
    }

    /// It counts from now on, and is written by [`Part::keep_moved`]
    pub fn slide(&mut self, key: &str, value: &str) {
        if self.set_own(key, value) {
            return;
        }
        let Some(f) = self.fields.iter_mut().find(|f| f.key == key) else { return };
        let kept = f.kept(value);
        f.take(kept);
        self.moved.retain(|(k, _)| k != key);
        self.moved.push((key.into(), kept.into()));
    }

    /// For the panel: a value that the receiver has now and that is not the one that is set
    pub fn has_now(mut self, key: &str, value: &str) -> Self {
        self.fields.iter_mut().filter(|f| f.key == key).for_each(|f| f.take(value));
        self
    }

    /// What could not be saved is again as it was
    pub fn keep_moved(&mut self, key: &str) -> io::Result<()> {
        let Some((_, value)) = self.moved.iter().find(|(k, _)| k == key).cloned() else { return Ok(()) };
        let done = self.set(key, &value);
        if done.is_err() {
            self.look_at_settings();
        }
        done
    }

    /// When it cannot be saved the old value stands. A slider that was moved before it counts no more
    pub fn set(&mut self, key: &str, value: &str) -> io::Result<()> {
        // only its session has them (fpvos/held.rs)
        if self.id == ME && power::what(key).is_some() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        self.moved.retain(|(k, _)| k != key);
        if self.set_own(key, value) {
            return Ok(());
        }
        if key != ROOM {
            self.shut_room()?;
        }
        let Some(f) = self.fields.iter_mut().find(|f| f.key == key) else { return Err(io::ErrorKind::NotFound.into()) };
        // the core takes what it cannot read as empty, and writes over it
        notes::make_way_for_anything(&tg::path(&format!("{PATH_CONFIG}/{}.conf", self.id)), SETTINGS)?;
        tg::set(&self.id, key, f.kept(value))?;
        // tinkerglass keeps only what the setting can be
        f.take(&tg::setting(&self.id, key).unwrap_or_default());
        Ok(())
    }

    /// Whether something changed
    fn look_at_status(&mut self) -> bool {
        let text = run_file(&format!("{}/{}", self.folder(), self.status_file), STATUS_MOST);
        let said = text.map(|t| Said::parse(&t)).filter(Said::is_true);
        let (live, status) = (said.is_some(), said.map(|s| s.status).unwrap_or_default());
        let changed = (live, &status) != (self.live, &self.status);
        (self.live, self.status) = (live, status);
        changed
    }
}

fn run_file(name: &str, most: u64) -> Option<String> {
    let file = tg::open(&tg::path(&format!("{PATH_RUN}/{name}"))).ok()?;
    notes::beginning_of(file, most)
}

/// A status file (device/sdk/tg_status.h)
#[derive(Debug, Default, PartialEq)]
struct Said {
    /// None: not said, so it always counts. Some(0): nonsense
    pid: Option<i32>,
    start: u64,
    status: Status,
}

impl Said {
    fn parse(text: &str) -> Self {
        let mut out = Self::default();
        let digits = |v: &str| v.bytes().all(|b| b.is_ascii_digit()).then(|| v.parse::<u64>().ok()).flatten();
        let short = |v: &str, room: usize| cut(v, room).to_owned();
        for line in text.split('\n') {
            let Some((key, v)) = line.split_once('=') else { continue };
            let v = v.strip_suffix('\r').unwrap_or(v);
            let s = &mut out.status;
            match key {
                "pid" => out.pid = (digits(v) != Some(0)).then(|| digits(v).and_then(|n| n.try_into().ok()).unwrap_or(0)),
                "start" => out.start = digits(v).unwrap_or(0),
                "level" => s.level = digits(v).map_or(0, |n| n.min(4) as i32),
                "tone" => s.tone = tone(v),
                "value" => s.value = short(v, 95),
                "detail" => s.detail = short(v, 95),
                "tag" => s.tag = short(v, 15),
                "device" | "viewer" if s.peers.len() < PEERS => {
                    let (address, name) = v.split_once(['\t', '\r']).unwrap_or((v, ""));
                    if !address.is_empty() {
                        s.peers.push(Peer { address: short(address, 47), name: short(name, 47), views: key == "viewer" });
                    }
                }
                _ => {}
            }
        }
        out
    }

    /// The one that wrote it still runs
    fn is_true(&self) -> bool {
        self.pid.is_none_or(|pid| tg::lives(pid, self.start))
    }
}

fn tone(name: &str) -> Tone {
    match name {
        "green" => Tone::Green,
        "amber" => Tone::Amber,
        "red" => Tone::Red,
        "blue" => Tone::Blue,
        _ => Tone::Grey,
    }
}

impl Entry {
    /// Its program runs, by the file that this one keeps
    fn runs(&self) -> bool {
        let Some(text) = run_file(&self.state, 1023) else { return false };
        let said = Said::parse(&text);
        let alone = || crate::scan::number(&text).and_then(|(n, _)| n.try_into().ok());
        said.pid.or_else(alone).is_some_and(|pid| tg::lives(pid, said.start))
    }

    /// Whether something changed
    fn look(&mut self, now: i64) -> bool {
        let was = (self.on, self.want);
        self.on = self.runs();
        self.want = self.want.filter(|want| *want != self.on && now < self.until);
        was != (self.on, self.want)
    }

    /// Asks core.menu, which starts it as a tap in the goggles' menu does. "settings" is the console's name there: with it a
    /// program knows that a hand on the goggles asked
    pub fn press(&mut self, now: i64) -> io::Result<()> {
        if self.want.is_some() {
            return Ok(());
        }
        ask(&tg::path(&format!("{PATH_RUN}/{FILE_LAUNCH}")), "settings", &format!("{}\n", self.id))?;
        if self.kind == Press::Switch {
            (self.want, self.until) = (Some(!self.on), now + WANT_MS);
        }
        Ok(())
    }
}

/// A request in a file of its own, which appears whole (device/sdk/tg_request.h)
pub(crate) fn ask(prefix: &Path, writer: &str, text: &str) -> io::Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(1);
    let (Some(folder), Some(base)) = (prefix.parent(), prefix.file_name()) else { return Err(io::ErrorKind::InvalidInput.into()) };
    let name = format!("{}{writer}-{}-{}", base.to_string_lossy(), std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    let hidden = folder.join(format!(".{name}"));
    let whole = || fs::write(&hidden, text).and_then(|()| fs::rename(&hidden, folder.join(&name)));
    tg::save(&hidden, text.len(), whole).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&hidden);
    })
}

impl Parts {
    /// The status files and switches. Whether something changed
    pub fn look(&mut self, now: i64) -> bool {
        let mut changed = false;
        for p in &mut self.list {
            changed |= p.has_status && p.look_at_status();
            for e in p.entries.iter_mut().filter(|e| e.kind == Press::Switch) {
                changed |= e.look(now);
            }
        }
        changed
    }
}

/// A program with a picture of its own has the screen
pub fn screen_is_taken(part: &str) -> bool {
    let held = |name: &str| tg::is_held(&format!("{PATH_RUN}/{name}"));
    let pc_display = || {
        run_file(&format!("{part}/{FILE_STATUS}"), STATUS_MOST).is_some_and(|text| {
            let said = Said::parse(&text);
            said.pid.is_some() && said.is_true()
        })
    };
    held(FILE_POPUP_LOCK) || held(FILE_GUI_HIDE) || (part == "pcdisplay" && pc_display())
}
