//! A normal video of a lossless recording: HDZero's own program makes it, one at a time, and tells in a file how far it is.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};

use home_ui::contract::{PATH_CONFIG, PATH_DATA, PATH_RUN};
use home_ui::{child, tg};

use crate::notes;
use crate::scan::number;

const LOOK_MS: i64 = 500;
const ENDS_MS: i64 = 5000;
pub const PART: &str = "open_ofdm";

/// Why it was told to end
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    ByUser,
    /// A receiver or an aircraft needs the goggles
    Needed,
    /// Nobody knows whether one does
    Unknown,
}

/// How it ended
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    /// The video's name
    Done(String),
    Stopped(Told),
    Failed(String),
}

#[derive(Debug, Default)]
pub struct Making {
    child: Option<Child>,
    /// The recording's name
    pub of: PathBuf,
    pub percent: i32,
    /// Seconds, when they are known
    pub left: Option<i32>,
    state: String,
    told: Option<(Told, i64)>,
    next: i64,
    /// The user said that nothing is flying: for as long as nobody knows
    pub vouched: bool,
    /// Since when nobody knows
    pub unknown_since: Option<i64>,
}

fn state_file() -> PathBuf {
    tg::path(&format!("{PATH_RUN}/{PART}/convert.state"))
}

fn broke_off(status: Option<ExitStatus>) -> &'static str {
    const ANOTHER: i32 = 3;
    if status.and_then(|s| s.code()) == Some(ANOTHER) {
        "another export is running"
    } else {
        "export stopped"
    }
}

impl Making {
    pub fn goes_on(&self) -> bool {
        self.child.is_some()
    }

    pub fn is_of(&self, name: &Path) -> bool {
        self.goes_on() && self.of == name
    }

    /// The goggles are too hot for it now
    pub fn waits(&self) -> bool {
        self.state == "wait"
    }

    pub fn ends(&self) -> bool {
        self.told.is_some()
    }

    /// `file`: the recording. `bare`: without the on-screen data, which such a recording keeps apart from its picture. Or why not
    pub fn begin(&mut self, program: &Path, file: &Path, name: &Path, bare: bool, now: i64) -> Result<(), &'static str> {
        if self.goes_on() {
            return Err("Another export is running");
        }
        if !child::can_run(program) {
            return Err("Not supported");
        }
        // the one before; there may be none
        let _ = std::fs::remove_file(state_file());
        let mut c = Command::new(program);
        // no other encoder than H.264: what that one makes would not play here
        c.arg("convert").arg("--file").args(file.file_name()).arg("--dir").args(file.parent()).args(["--backend", "h264"]);
        c.args(bare.then_some("--no-osd"));
        c.env("TG_MOD_ID", PART).env("TG_RUN_DIR", tg::path(&format!("{PATH_RUN}/{PART}")));
        c.env("TG_DATA_DIR", tg::path(&format!("{PATH_DATA}/{PART}"))).env("TG_CONFIG_FILE", tg::path(&format!("{PATH_CONFIG}/{PART}.conf")));
        let child = child::start_with_us(&mut c).map_err(|_| "Start failed")?;
        *self = Self { child: Some(child), of: name.into(), next: now + LOOK_MS, ..Self::default() };
        Ok(())
    }

    pub fn end(&mut self, why: Told, now: i64) {
        if let Some(child) = self.child.as_ref().filter(|_| self.told.is_none()) {
            (self.told, self.next) = (Some((why, now)), now);
            child::end(child);
        }
    }

    /// The program's word for why it failed
    fn look(&mut self) -> (String, String) {
        let text = notes::read(&state_file(), 599).unwrap_or_default();
        let value = |key: &str| notes::field(&text, key);
        let whole = |key: &str| value(key).and_then(number).and_then(|(n, _)| i32::try_from(n).ok());
        if !text.is_empty() {
            value("state").unwrap_or(&self.state).to_owned().clone_into(&mut self.state);
            self.percent = whole("percent").unwrap_or(0).clamp(0, 100);
            self.left = whole("left").filter(|n| *n >= 0);
        }
        (value("file").unwrap_or_default().into(), value("why").unwrap_or_default().into())
    }

    /// Whether something is different, and how it ended
    pub fn step(&mut self, now: i64) -> (bool, Option<End>) {
        let was = (self.percent, self.left, self.state.clone());
        let Some(child) = self.child.as_mut().filter(|_| now >= self.next) else { return (false, None) };
        let status = child.try_wait();
        self.next = now + LOOK_MS;
        let (file, why) = self.look();
        if let (Ok(None), Some(child)) = (&status, &mut self.child) {
            // again each time: the program may only just have started to listen
            match self.told {
                Some((_, at)) if now - at > ENDS_MS => force(child),
                Some(_) => child::end(child),
                None => {}
            }
            return (was != (self.percent, self.left, self.state.clone()), None);
        }
        self.child = None;
        let end = match (&*self.state, self.told) {
            ("done", _) => End::Done(file),
            (_, Some((told, _))) => End::Stopped(told),
            _ if why.is_empty() && self.state != "failed" => End::Failed(broke_off(status.ok().flatten()).into()),
            _ if why.is_empty() => End::Failed("export stopped".into()),
            _ => End::Failed(why),
        };
        self.told = None;
        (true, Some(end))
    }
}

fn force(child: &mut Child) {
    // InvalidInput: it has ended meanwhile, which the next look finds
    let _: io::Result<()> = child.kill();
}
