//! While fpvOS runs: its readings are written on as run/radio/signs, status and osd, Home's word goes to run/fpvos/front, and its
//! screen is lent to a recording that Home plays (radio_pause.h). If this ends or hangs, `front` gets old and fpvOS shows its own signs.

use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::Duration;

use home_ui::tg;

use super::asks::{Asked, Wants};
use super::reads::{is_hot, letters, On, Readings};
use super::{boot_of, chooses, holds, is_held, remove, Holds, FILE, ME};
use crate::channels::Source;
use crate::notes::{self, field, of_boot};
use crate::osd_set::{Choice, OsdSet};

const ROUND: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_millis(300);
/// What did not change is written again so often: it is taken for old after 1.5 s (strip), 2.5 s (front, signs) and 5 s (status)
const SIGNS_MS: i64 = 900;
const STATUS_MS: i64 = 1900;
/// So old is no word of Home's strip (radio_signs.h)
const STRIP_MS: i64 = 1500;
const LETTERS: u64 = 4096;

/// A file with `at=` in its last line, written when something else in it changed, or it gets old
#[derive(Default)]
struct Beat {
    was: String,
    at: i64,
}

impl Beat {
    fn say(&mut self, path: &Path, text: String, every: i64, now: i64) -> io::Result<()> {
        if self.at != 0 && text == self.was && now - self.at < every {
            return Ok(());
        }
        notes::store(path, &format!("{text}at={now}\n"))?;
        (self.was, self.at) = (text, now);
        Ok(())
    }
}

/// A recording needs the screen: whoever plays it holds run/fpvos/list.lock, and gets the answer in run/radio/paused
#[derive(Default)]
struct Pause {
    /// Ours at fpvOS, as long as we hold it: `None` while nobody asks, and once it is answered for good
    lend: Option<File>,
    seq: u32,
    lent: bool,
    over: bool,
    said: String,
}

#[derive(Default)]
struct Mirror {
    root: PathBuf,
    boot: String,
    wants: Wants,
    signs: Beat,
    status: Beat,
    front: Beat,
    pause: Pause,
    /// The last picture of this session, also over a receiver that crashed
    last: Option<i64>,
    /// The letters' own time
    osd: Vec<u8>,
    runs: bool,
    complained: bool,
}

impl Pause {
    fn say(&mut self, m: &Files, state: &str, armed: Option<bool>, why: &str) -> io::Result<()> {
        let armed = armed.map_or("unknown", |armed| if armed { "yes" } else { "no" });
        let why = if why.is_empty() { String::new() } else { format!("why={why}\n") };
        let text = format!("boot={}\nsource={ME}\nstate={state}\narmed={armed}\n{why}", m.boot);
        if text != self.said {
            notes::store(&m.radio("paused"), &text)?;
            self.said = text;
        }
        Ok(())
    }

    /// Our asking is over: the picture comes back
    fn lets_go(&mut self) {
        (self.lend, self.lent) = (None, false);
    }

    fn step(&mut self, m: &Files, armed: Option<bool>) -> io::Result<()> {
        if !is_held(&m.run("list.lock")) || !m.root.join("config/pause_for_recordings").exists() {
            self.lets_go();
            self.over = false;
            if !std::mem::take(&mut self.said).is_empty() {
                remove(&m.radio("paused"))?;
            }
            return Ok(());
        }
        if self.over {
            return Ok(());
        }
        let was = if self.lent { "back" } else { "no" };
        let flies = armed == Some(true) || m.radio("flying").exists();
        let records = || notes::read(&m.radio("recording"), FILE).is_some_and(|text| of_boot(&text, &m.boot).and_then(|t| field(t, "on")) == Some("1"));
        let why = if flies { Some("Not available: drone armed") } else { records().then_some("The goggles are recording") };
        if let Some(why) = why {
            self.lets_go();
            self.over = true;
            return self.say(m, was, armed, why);
        }
        if self.lend.is_none() {
            let file = File::options().create(true).truncate(false).write(true).open(m.run("lend"))?;
            if file.try_lock().is_err() {
                // fpvOS looks at it just now
                return Ok(());
            }
            self.seq = self.seq % 999_999 + 1;
            file.set_len(0)?;
            write!(&file, "{}", self.seq)?;
            self.lend = Some(file);
        }
        let answer = notes::read(&m.run("screen"), FILE).unwrap_or_default();
        match answer.trim_end().split_once(' ').filter(|(_, seq)| *seq == self.seq.to_string()) {
            Some(("lent", _)) => {
                self.lent = true;
                self.say(m, "paused", armed, "")
            }
            Some(("kept", _)) => {
                self.lets_go();
                self.over = true;
                self.say(m, was, armed, "The screen cannot be given now")
            }
            _ => Ok(()),
        }
    }
}

fn private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    File::options().write(true).create(true).truncate(true).mode(0o600).open(path)?.write_all(bytes)
}

struct Files {
    root: PathBuf,
    boot: String,
}

impl Files {
    fn run(&self, name: &str) -> PathBuf {
        self.root.join("run/fpvos").join(name)
    }

    fn radio(&self, name: &str) -> PathBuf {
        self.root.join("run/radio").join(name)
    }

    /// Another receiver may have written it since
    fn remove_ours(&self, name: &str) -> io::Result<()> {
        let path = self.radio(name);
        let ours = notes::beginning(&path, FILE).is_some_and(|text| field(&text, "source") == Some(ME) || text.starts_with("source=fpvos "));
        if ours {
            remove(&path)?;
        }
        Ok(())
    }

    /// The setting "OSD timeout", which holds for all receivers
    fn timeout(&self) -> &'static str {
        OsdSet::load(&self.root.join("data/home/osd")).timeout.row().1
    }

    /// Which of the signs Home shows at this moment. None of them beside the authors' HUD
    fn front(&self, runs: bool, hud: bool, now: i64) -> String {
        let text = notes::read(&self.radio("strip"), FILE).unwrap_or_default();
        let at = field(&text, "at").and_then(|at| at.trim_end().parse::<i64>().ok());
        let up = runs && !hud && at.is_some_and(|at| (0..STRIP_MS).contains(&(now - at))) && field(&text, "up") == Some("1");
        let is = |key: &str| i32::from(up && field(&text, key) == Some("1"));
        let (signs, battery, rec) = (i32::from(up), is("battery"), is("recording"));
        format!("readings=1\nsigns={signs}\nbattery={battery}\nrec={rec}\nrecorder=1\nkeys=1\nagain=1\nosd={}\n", self.timeout())
    }
}

impl Mirror {
    fn new(root: &Path, boot: String) -> Self {
        Self { root: root.into(), boot, ..Self::default() }
    }

    fn ends(&mut self, files: &Files) -> io::Result<()> {
        *self = Self { complained: self.complained, wants: std::mem::take(&mut self.wants), ..Self::new(&self.root, std::mem::take(&mut self.boot)) };
        remove(&files.run("front"))?;
        ["signs", "status", "osd", "paused"].iter().try_for_each(|name| files.remove_ours(name))
    }

    /// How long to wait
    fn round(&mut self, now: i64) -> io::Result<Duration> {
        let files = Files { root: self.root.clone(), boot: self.boot.clone() };
        // no whole request yet: whoever runs keeps what is said of it
        let Some(asked) = self.wants.read(&self.root, &self.boot).cloned() else { return Ok(IDLE) };
        let want = if let Asked::Ours(want) = asked { Some(want).filter(|w| !w.looks()) } else { None };
        let session = holds(&files.run("")) == Holds::Session;
        let Some(want) = want.filter(|w| session || w.up) else {
            if std::mem::take(&mut self.runs) {
                self.ends(&files)?;
            }
            return Ok(IDLE);
        };
        self.runs = true;
        let said = notes::read(&files.run("readings"), FILE).and_then(|text| Readings::parse(&text)).filter(|r| session && r.is_fresh(now));
        self.last = said.as_ref().and_then(Readings::last).or(self.last);
        // killed: `again` holds until Home has asked for it once more, or gives up
        self.front.say(&files.run("front"), files.front(session, said.as_ref().is_some_and(|r| r.hud), now), SIGNS_MS, now)?;
        if !session {
            return Ok(ROUND);
        }
        let armed = said.as_ref().and_then(|r| r.armed);
        self.pause.step(&files, armed)?;
        let screen = notes::read(&files.run("screen"), FILE).unwrap_or_default();
        let on = On {
            channel: &want.channel,
            mhz: Source::Fpvos.mhz(&want.channel).unwrap_or(0),
            said: said.as_ref(),
            last: self.last,
            away: self.pause.lent || screen.starts_with("away") || screen.starts_with("lent"),
            // its last receiver may have said that it ends for that: the word is of the session only while none runs
            is_hot: said.is_none() && notes::read(&files.run("status"), FILE).is_some_and(|text| is_hot(&text)),
        };
        self.status.say(&files.radio("status"), on.status(), STATUS_MS, now)?;
        if said.as_ref().is_some_and(|r| r.hud) {
            // its own strip instead of ours
            if self.signs.at != 0 {
                self.signs = Beat::default();
                files.remove_ours("signs")?;
            }
        } else {
            self.signs.say(&files.radio("signs"), on.signs(), SIGNS_MS, now)?;
        }
        self.letters(&files)?;
        Ok(ROUND)
    }

    /// There may be a position in them: they are never logged, and go with the session
    fn letters(&mut self, files: &Files) -> io::Result<()> {
        let Some(bytes) = notes::bytes(&files.run("letters"), LETTERS) else { return Ok(()) };
        let head = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
        if head == self.osd {
            return Ok(());
        }
        if let Some(text) = letters(&bytes) {
            let (path, next) = (files.radio("osd"), files.radio("osd.tmp"));
            tg::save(&path, text.len(), || private(&next, &text).and_then(|()| fs::rename(&next, &path)))?;
        }
        self.osd = head.to_vec();
        Ok(())
    }
}

/// As long as Home runs
pub fn begin(root: &Path, boot: &Path) {
    if let Err(why) = chooses(root, process::id()) {
        tg::log('W', &format!("fpvOS keeps its row in DJI's list: {why}"));
    }
    let mut mirror = Mirror::new(root, boot_of(boot));
    let go = move || loop {
        let wait = match mirror.round(tg::now()) {
            Ok(wait) => {
                mirror.complained = false;
                wait
            }
            Err(why) => {
                if !std::mem::replace(&mut mirror.complained, true) {
                    tg::log('W', &format!("fpvOS's signs: {why}"));
                }
                IDLE
            }
        };
        thread::sleep(wait);
    };
    if let Err(why) = thread::Builder::new().name("fpvos".into()).stack_size(128 * 1024).spawn(go) {
        tg::log('W', &format!("fpvOS's signs: no thread: {why}"));
    }
}

#[cfg(test)]
pub(super) struct Rounds(Mirror);

#[cfg(test)]
impl Rounds {
    pub fn new(root: &Path, boot: &str) -> Self {
        Self(Mirror::new(root, boot.into()))
    }
    pub fn round(&mut self, now: i64) {
        self.0.round(now).unwrap();
    }
}
