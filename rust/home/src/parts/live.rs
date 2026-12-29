//! What tinkerglass keeps and says about each part: its settings, its switches, its status file. And what a press asks of it.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use home_ui::contract::{FILE_GUI_HIDE, FILE_LAUNCH, FILE_POPUP_LOCK, FILE_STATUS, PATH_CONFIG, PATH_RUN};
use home_ui::tg;

use super::files::switch;
use super::{Entry, Part, Parts, Peer, Press, Status, Tone};
use crate::field::{Field, Kind};
use crate::notes;
use crate::scan::cut;

/// A switch that does not do what it was asked is believed again after this
const WANT_MS: i64 = 8000;
/// TG_HOME_STATUS_MAX
const STATUS_MOST: u64 = 2048;
const PEERS: usize = 8;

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

impl Field {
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
        let keys: Vec<&str> = self.fields.iter().map(|f| &*f.key).collect();
        let Some(values) = tg::settings(&self.id, &keys) else { return };
        self.fields.iter_mut().zip(values).for_each(|(f, value)| f.take(&value));
        if self.id == "open_ofdm" {
            let file = notes::beginning(&tg::path(&format!("{PATH_CONFIG}/open_ofdm.conf")), 8190).unwrap_or_default();
            if let (Some(f), Some(value)) = (self.fields.iter_mut().find(|f| f.key == "recording"), recording(&file)) {
                f.value = value.into();
            }
        }
    }

    /// When it cannot be saved the old value stands
    pub fn set(&mut self, key: &str, value: &str) -> io::Result<()> {
        let Some(f) = self.fields.iter_mut().find(|f| f.key == key) else { return Err(io::ErrorKind::NotFound.into()) };
        let kept = match f.kind {
            Kind::Switch => {
                if value == "on" {
                    "1"
                } else {
                    "0"
                }
            }
            _ => value,
        };
        tg::set(&self.id, key, kept)?;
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
fn ask(prefix: &Path, writer: &str, text: &str) -> io::Result<()> {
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
