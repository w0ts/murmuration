//! Starts and ends fpvOS as run/radio/want says, as each of the other receivers does by itself (mods/home/radio/radio_obey.h), and
//! says how it ended: run/radio/why, run/radio/left, run/radio/seen.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use home_disk::{load_want, PLACES};
use home_radio::Disk;
use home_ui::contract::FILE_LAUNCH;
use home_ui::tg;

use super::reads::{seen, trouble};
use super::{holds, remove, Holds, FILE, ME, NOTE};
use crate::channels::Source;
use crate::home::Ground;
use crate::notes::{self, field};
use crate::parts;
use crate::scan::cut;

/// Told to end and still there: it is told again
const AGAIN_MS: i64 = 5000;
/// Listens for the paired aircraft, says so, and ends (radio_want.h)
const PROBE: &str = "probe";
const NO_ROOM: &str = "Storage write failed";
const ARMED: &str = "Not available: drone armed";
const NO_CHANNEL: &str = "Channel not in fpvOS";
const CONF: &str = "fpvos.conf";
/// As long as a reason may be (RADIO_WHY_MAX)
const WHY: usize = 79;

/// A request for us
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Want {
    pub seq: u32,
    pub channel: String,
    /// It was seen running
    pub up: bool,
}

impl Want {
    pub fn looks(&self) -> bool {
        self.channel == PROBE
    }
}

/// A whole request of this start of the goggles
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    Ours(Want),
    /// For another receiver, or for none
    Another,
}

/// The request that counts. Only a whole one takes the place of the one before: a file that is gone, cut or cannot be read says nothing
#[derive(Default)]
pub(super) struct Wants(Option<Asked>);

impl Wants {
    /// `None`: there was no whole one yet. Then nothing is started, and nothing ended
    pub fn read(&mut self, root: &Path, boot: &str) -> Option<&Asked> {
        let disk = if boot.is_empty() { Disk::Damaged } else { load_want(&root.join("run/radio/want"), boot, &PLACES) };
        if let Disk::Whole(whole) = disk {
            let ours = whole.to.filter(|to| PLACES.get(to.rx.0).is_some_and(|place| place.source == ME));
            self.0 = Some(ours.map_or(Asked::Another, |to| Asked::Ours(Want { seq: whole.seq, channel: to.channel.name().into(), up: whole.up })));
        }
        self.0.as_ref()
    }
}

#[derive(Default)]
pub struct Asks {
    root: PathBuf,
    wants: Wants,
    /// Its request files are for this one
    served: u32,
    told: Option<i64>,
}

impl Asks {
    pub fn new(root: PathBuf) -> Self {
        Self { root, ..Self::default() }
    }

    fn run(&self, name: &str) -> PathBuf {
        self.root.join("run/fpvos").join(name)
    }

    fn radio(&self, name: &str) -> PathBuf {
        self.root.join("run/radio").join(name)
    }

    /// Before Home looks at the radio, each time. `ground`: what stands against taking it from DJI for a look
    pub fn step(&mut self, boot: &str, ground: impl FnOnce() -> Ground, now: i64) {
        let (said, holds) = (self.wants.read(&self.root, boot).cloned(), holds(&self.run("")));
        let Some(said) = said else { return };
        let Asked::Ours(want) = said else {
            if matches!(holds, Holds::Session | Holds::Looks) {
                self.leave(now);
            } else if self.told.take().is_some() {
                // whoever comes next must not find it
                self.log(remove(&self.run("leave")));
            }
            return;
        };
        if want.seq == self.served {
            self.answer(boot, &want);
            // DJI's radio is not there to say more than what was said before
            let flies = || self.flies() || matches!(ground(), Ground::Linked | Ground::Lost);
            if want.looks() && holds == Holds::Looks && flies() {
                self.leave(now);
            }
            return;
        }
        match holds {
            // it goes on: Home was started again, or the request says so after the fact
            _ if want.up && (holds == Holds::Nobody || self.served == 0) => {}
            Holds::Session if !want.looks() => {
                if let Err(why) = self.choose(&want) {
                    self.stays(&want, why);
                }
            }
            Holds::Nobody => {
                self.told = None;
                if let Err(why) = self.start(&want, ground) {
                    tg::log('W', &format!("fpvOS not started: {why}"));
                    self.refuse(&want, why);
                }
            }
            // a look for a session, or the other way round: that one has to end first
            _ => return self.leave(now),
        }
        self.served = want.seq;
    }

    /// Nobody has the lock: how it ended, unless that is said already. Whether something was said
    pub fn settles(&mut self, boot: &str) -> bool {
        let Some(Asked::Ours(want)) = self.wants.read(&self.root, boot).cloned() else { return false };
        if holds(&self.run("")) != Holds::Nobody {
            return false;
        }
        self.answer(boot, &want);
        let status = notes::read(&self.run("status"), FILE);
        if let Some(why) = status.as_deref().and_then(trouble).filter(|_| want.up || want.seq == self.served) {
            return self.refuse(&want, why);
        }
        // a killed one leaves its note, or its status
        let done = want.up && status.is_none() && !self.run(NOTE).exists();
        let left = self.radio("left");
        if !done || want.looks() || left.exists() || self.has_reason(&want) {
            return false;
        }
        self.log(notes::store(&left, ME))
    }

    fn flies(&self) -> bool {
        self.radio("flying").exists() || self.run("flying").exists()
    }

    /// Of a look
    fn answer(&self, boot: &str, want: &Want) {
        if !want.looks() {
            return;
        }
        let said = notes::read(&self.run("seen"), FILE).and_then(|text| seen(&text, boot, want.seq));
        let (Some(said), to) = (said, self.radio("seen")) else { return };
        if notes::read(&to, FILE).as_ref() != Some(&said) {
            self.log(notes::store(&to, &said));
        }
    }

    fn leave(&mut self, now: i64) {
        if self.told.is_none_or(|at| now - at >= AGAIN_MS) {
            self.told = Some(now);
            self.log(fs::write(self.run("leave"), ""));
        }
    }

    /// Why it ended or did not start. Not one that only says why the channel stays
    fn has_reason(&self, want: &Want) -> bool {
        let text = notes::read(&self.radio("why"), FILE).unwrap_or_default();
        field(&text, "seq").and_then(|seq| seq.parse().ok()) == Some(want.seq) && field(&text, "stays").is_none()
    }

    /// Another channel was refused, and the picture goes on. Without the line "stays" Home would take fpvOS for ended
    fn stays(&self, want: &Want, why: &str) -> bool {
        self.log(notes::store(&self.radio("why"), &format!("seq={}\nsource={ME}\nstays=1\nwhy={}\n", want.seq, cut(why, WHY))))
    }

    /// The first reason stands
    fn refuse(&self, want: &Want, why: &str) -> bool {
        !self.has_reason(want) && self.log(notes::store(&self.radio("why"), &format!("seq={}\nsource={ME}\nwhy={}\n", want.seq, cut(why, WHY))))
    }

    fn start(&self, want: &Want, ground: impl FnOnce() -> Ground) -> Result<(), &'static str> {
        if self.flies() {
            return Err(ARMED);
        }
        let ask = if want.looks() {
            match ground() {
                Ground::Free => {}
                Ground::Linked => return Err("Not available: DJI drone connected"),
                Ground::Lost => return Err("DJI drone: connection lost"),
                Ground::Unknown => return Err("DJI drone status unknown"),
            }
            format!("{ME} --look {}\n", want.seq)
        } else {
            self.choose(want)?;
            format!("{ME} --last\n")
        };
        let asked = || {
            // of the one before: why it did not start, say
            for name in ["status", "leave", "seen"] {
                remove(&self.run(name))?;
            }
            parts::request(&self.root.join("run").join(FILE_LAUNCH), ME, &ask)
        };
        asked().map_err(|_| NO_ROOM)
    }

    /// Its own list's file. A session that runs takes it from there, and moves the air unit
    fn choose(&self, want: &Want) -> Result<(), &'static str> {
        let known = Source::Fpvos.mhz(&want.channel).and_then(|_| super::number_of(&want.channel));
        let number = known.ok_or(NO_CHANNEL)?;
        let path = self.root.join("data/fpvos").join(CONF);
        let old = notes::read(&path, 8191).unwrap_or_default();
        let others = old.lines().filter(|l| !l.is_empty() && !l.starts_with("channel="));
        let new = std::iter::once(format!("channel={number}")).chain(others.map(str::to_owned)).map(|l| l + "\n").collect::<String>();
        let store = || fs::create_dir_all(self.root.join("data/fpvos")).and_then(|()| notes::store(&path, &new));
        if new == old {
            return Ok(());
        }
        store().map_err(|_| NO_ROOM)
    }

    fn log(&self, done: io::Result<()>) -> bool {
        done.inspect_err(|why| tg::log('W', &format!("fpvOS and Home: {why}"))).is_ok()
    }
}
