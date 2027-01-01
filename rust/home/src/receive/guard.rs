//! An automatic start that brings the goggles down must not be tried again at every power-on. Before one there is a note in the
//! storage; it goes as soon as the receiver has run for a while, was stopped, or the goggles are switched off from Home. A note that
//! an earlier start of the goggles left: this one skips the automatic start once.

use std::fs::{self, File};
use std::io;
use std::path::PathBuf;

use home_radio::Phase;
use home_ui::tg;

use super::{Doing, Receive, Turn};
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::Wish;
use crate::notes::{of_boot, read, store_for_good};

/// It has run for so long: it is not what brings the goggles down
const RUNS_MS: i64 = 120_000;

#[derive(Debug, Default)]
pub(super) struct Guard {
    /// The note is there, and is about this start of the goggles
    there: bool,
    /// It is from an earlier one
    left: bool,
    /// Since when the receiver has run without a break
    runs_since: Option<i64>,
    /// The user wants DJI's link back: the note goes when that has the radio
    leaves: bool,
}

impl Receive {
    fn guard_file(&self) -> PathBuf {
        self.root.join("data/home/autostart")
    }

    /// For Home when it starts
    pub fn load_guard(&mut self, t: &Turn) {
        let file = self.guard_file();
        // one that cannot be read counts, too
        let is_there = !fs::symlink_metadata(&file).is_err_and(|why| why.kind() == io::ErrorKind::NotFound);
        let ours = read(&file, 159).is_some_and(|text| of_boot(&text, t.radio.boot()).is_some());
        self.guard = Guard { there: is_there && ours, left: is_there && !ours, ..Guard::default() };
    }

    /// Once per power-on. Whether the last receiver was to be started: then nothing else takes the radio by itself, also when the
    /// start is skipped. One that is not in what is loaded is not to be started, and stays the last one
    pub fn at_power_on(&mut self, t: &mut Turn) -> bool {
        let left = self.guard.left;
        if left {
            self.guard_goes();
        }
        let is_ours = |last: &Craft| last.source != Source::Dji && (t.a.engine)(last.source).is_some();
        let wanted = t.fleet.resume && t.fleet.last.as_ref().is_some_and(is_ours) && !self.receives();
        if wanted && left {
            t.wishes.push(Wish::Warn("auto-start skipped: the last one did not end in order".into()));
            t.say("Auto-start skipped: last start failed");
            self.fell_now(t);
        } else if wanted {
            self.resume(t.a.now);
        }
        wanted
    }

    /// Before the start. Without the note there is none
    pub(super) fn guard_comes(&mut self, t: &mut Turn) -> bool {
        let text = format!("boot={}\nat={}\n", t.radio.boot(), t.a.now);
        let Err(why) = store_for_good(&self.guard_file(), &text) else {
            self.guard = Guard { there: true, ..Guard::default() };
            return true;
        };
        // it may be there all the same, and would skip the next one
        self.guard_goes();
        t.wishes.push(Wish::Warn(format!("auto-start skipped: storage error: {why}")));
        t.say("Auto-start skipped: storage error");
        self.fell_now(t);
        false
    }

    /// It ended in order, or never began. When the note stays all the same, the next start is skipped
    pub(super) fn guard_goes(&mut self) {
        self.guard = Guard::default();
        let file = self.guard_file();
        let gone = match fs::remove_file(&file) {
            Err(why) if why.kind() == io::ErrorKind::NotFound => return,
            Err(why) => Err(why),
            Ok(()) => file.parent().map_or(Ok(()), |folder| File::open(folder)?.sync_all()),
        };
        if let Err(why) = gone {
            tg::log('W', &format!("the note about the auto-start may still be there: {why}"));
        }
    }

    /// The receiver was stopped, or the goggles are switched off or restarted from Home
    pub fn ended_in_order(&mut self) {
        if self.guard.there {
            self.guard_goes();
        }
    }

    pub(super) fn guard_leaves(&mut self, leaves: bool) {
        self.guard.leaves = leaves;
    }

    pub(super) fn guard_tick(&mut self, t: &Turn) {
        if !self.guard.there {
            return;
        }
        let runs = self.doing == Doing::Running && self.running.source != Source::Dji && t.phase() == Phase::Up;
        self.guard.runs_since = runs.then(|| self.guard.runs_since.unwrap_or(t.a.now));
        let has_run = self.guard.runs_since.is_some_and(|since| t.a.now - since >= RUNS_MS);
        if has_run || self.guard.leaves && t.phase() == Phase::Off {
            self.guard_goes();
        }
    }
}
