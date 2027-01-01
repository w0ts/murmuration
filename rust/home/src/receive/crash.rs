//! A receiver that ended without being told to, or DJI's user interface with everything of ours: it comes back by itself, once.
//! With its firmware still on the radio it is asked for again at once. With DJI's back on it, only when DJI's link is surely free.

use std::path::PathBuf;
use std::{fs, io};

use home_radio::{Because, Channel, Phase};

use super::{Crash, Doing, Receive, Turn, NOT_WRITTEN};
use crate::channels::Source;
use crate::fault::Fault;
use crate::fleet::Craft;
use crate::home::{Ground, Place, Wish};
use crate::notes::{field, of_boot, read, store};

/// One that crashes again this soon is not brought back by itself: the user decides
const REVIVED_MS: i64 = 300_000;
/// DJI's link has to be free for so long before anything starts by itself: an aircraft that is on is found in 5 s.
/// The simulator's is shorter
const FREE_MS: i64 = if cfg!(target_os = "android") { 10_000 } else { 1_500 };
/// And by then, or nothing is started
const FREE_WAIT_MS: i64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum What {
    /// The last one, at power-on
    Last,
    /// `wanted`
    Crashed,
}

/// Since when it is to be started by itself, and since when DJI's link has been free
#[derive(Clone, Copy, Debug)]
pub(super) struct Resume {
    what: What,
    since: i64,
    free: Option<i64>,
}

impl Receive {
    pub fn resume(&mut self, now: i64) {
        self.resume = Some(Resume { what: What::Last, since: now, free: None });
    }

    /// The page that says that it has stopped is open, and it comes back without a press
    pub fn comes_by_itself(&self) -> bool {
        self.resume.is_some_and(|r| r.what == What::Crashed)
    }

    /// A drone may still fly on the last channel: the auto-start is still to come, was skipped or given up, or a receiver ended by
    /// itself, and since then none has come up and the user has stopped none
    pub fn goes_on(&self) -> bool {
        self.resume.is_some() || self.fell
    }

    /// Home may crash, too: the next one reads it
    fn fell_file(&self) -> PathBuf {
        self.root.join("run/home/fell")
    }

    pub(super) fn fell_load(&mut self, t: &Turn) {
        self.fell = read(&self.fell_file(), 159).is_some_and(|text| of_boot(&text, t.radio.boot()).is_some());
    }

    /// A receiver ended, or did not start, and the user did not want that
    pub(super) fn fell_now(&mut self, t: &mut Turn) {
        if std::mem::replace(&mut self.fell, true) {
            return;
        }
        if let Err(why) = store(&self.fell_file(), &format!("boot={}\n", t.radio.boot())) {
            t.wishes.push(Wish::Warn(format!("not noted that a receiver has stopped: {why}")));
        }
    }

    /// One runs, or the user has stopped it
    pub(super) fn fell_over(&mut self, t: &mut Turn) {
        if !std::mem::take(&mut self.fell) {
            return;
        }
        match fs::remove_file(self.fell_file()) {
            Err(why) if why.kind() != io::ErrorKind::NotFound => {
                t.wishes.push(Wish::Warn(format!("the note that a receiver has stopped may still be there: {why}")));
            }
            _ => {}
        }
    }

    /// The user does not want to wait for it
    pub fn give_up(&mut self) {
        self.resume = None;
    }

    // ---- when it was last brought back: DJI's user interface may crash again and again, and Home with it ----

    fn revived_file(&self) -> PathBuf {
        self.root.join("run/home/revived")
    }

    pub(super) fn revived_load(&self, t: &Turn) -> Option<i64> {
        let text = read(&self.revived_file(), 159)?;
        field(of_boot(&text, t.radio.boot())?, "at")?.parse().ok()
    }

    fn revived_now(&mut self, t: &mut Turn) {
        self.revived_at = Some(t.a.now);
        if let Err(why) = store(&self.revived_file(), &format!("boot={}\nat={}\n", t.radio.boot(), t.a.now)) {
            t.wishes.push(Wish::Warn(format!("not noted that a receiver was brought back: {why}")));
        }
    }

    fn lately(&self, now: i64) -> bool {
        self.revived_at.is_some_and(|at| now - at < REVIVED_MS)
    }

    // ---- its firmware is still on the radio ----

    /// In flight the picture is what counts. One that worked for a while in between is brought back again. Not a scan, nor a start
    /// of the user's
    pub(super) fn comes_back(&self, t: &Turn) -> bool {
        let there = match self.doing {
            Doing::Running => self.running.source != Source::Dji,
            Doing::Starting { .. } => t.radio.switch().kept(),
            _ => false,
        };
        there && !self.lately(t.a.now)
    }

    /// The switch has asked for it again
    pub(super) fn coming_back(&mut self, t: &mut Turn) {
        if self.doing == Doing::Running {
            self.wanted = self.running.clone();
        }
        let live = t.on_picture() || t.a.place == Place::Starting;
        self.crash = Crash::Back;
        self.revived_now(t);
        self.fell_now(t);
        self.fault = Fault::begin(&self.root, &self.engine);
        self.begins_now(t);
        self.begun(t, !live);
        if !live {
            t.say(format!("{} stopped. Restarting", self.wanted.said()));
        }
    }

    // ---- DJI's firmware is back ----

    /// The first time it is started again as soon as DJI's link is surely free. The user can do it sooner, or not at all
    pub(super) fn crashed(&mut self, t: &mut Turn) {
        if t.radio.switch().ended().is_some_and(|e| e.by_user) {
            self.ended(t);
            return;
        }
        self.fell_now(t);
        let (again, armed) = (self.lately(t.a.now), t.radio.says_armed());
        self.doing = Doing::Idle;
        self.wanted = self.running.clone();
        if armed || t.phase() == Phase::Failed {
            self.crash = Crash::No;
            if t.on_picture() {
                t.go(Place::Home, 0);
            }
            t.say(format!("{} has stopped. {}", self.wanted.said(), if armed { "Not restarted: drone armed" } else { NOT_WRITTEN }));
            return;
        }
        self.crash = if again { Crash::Again } else { Crash::Back };
        self.resume = (!again).then_some(Resume { what: What::Crashed, since: t.a.now, free: None });
        self.question(t);
    }

    /// Without the user. Refused: the question stays
    fn revive(&mut self, t: &mut Turn) {
        let craft = self.wanted.clone();
        let Some(engine) = (t.a.engine)(craft.source).filter(|_| self.refused(t, &craft).is_none()) else { return };
        let live = t.on_picture() || matches!(t.a.place, Place::Failed | Place::Home);
        let begun = self.begin(t, craft, engine, !live, Because::BackAfterCrash);
        if begun.is_ok() {
            self.crash = Crash::Back;
            self.revived_now(t);
        }
    }

    // ---- by itself: nobody is there to ask, so only when DJI's link is surely free ----

    pub(super) fn resume_tick(&mut self, t: &mut Turn) {
        let Some(resume) = self.resume else { return };
        let last = (resume.what == What::Last).then(|| t.fleet.last.clone().unwrap_or_default());
        if let Some(why) = last.as_ref().and_then(|last| self.refused(t, last)) {
            self.resume = None;
            t.say(why);
            return;
        }
        let (ground, now) = (self.ground(t), t.a.now);
        // not under a recording either
        let sure = last.is_none() || self.surely_nobody(t);
        let may = ground == Ground::Free && sure && t.phase() == Phase::Off && !matches!(t.a.place, Place::Play | Place::PlayAsk);
        let free = may.then(|| resume.free.unwrap_or(now));
        self.resume = Some(Resume { free, ..resume });
        // at power-on not out of a page that is being used
        let now_is_good = last.is_none() || t.a.place == Place::Home;
        if free.is_some_and(|since| now - since >= FREE_MS) && now_is_good {
            self.resume = None;
            match last {
                Some(last) if self.guard_comes(t) => {
                    if !self.start_now(t, last, Because::DjiFree) {
                        self.guard_goes();
                        self.fell_now(t);
                    }
                }
                Some(_) => {}
                None => self.revive(t),
            }
        } else if matches!(ground, Ground::Linked | Ground::Lost) || now - resume.since >= FREE_WAIT_MS {
            self.resume = None;
            t.dirty();
            self.fell_now(t);
            match ground {
                _ if last.is_none() => {}
                Ground::Free if sure => {}
                Ground::Linked | Ground::Lost => t.say("Not resumed: DJI drone connected"),
                _ => t.say("Not resumed: DJI drone status unknown"),
            }
        }
    }

    /// What Home before this one had: the receiver crashed with DJI's user interface, on the channel that it was on last
    pub(super) fn crashed_with_home(&self, t: &mut Turn, source: Source) -> Option<Craft> {
        let rx = t.radio.switch().target()?.rx;
        t.radio.look(self.link(t), t.a.now).lets(rx)?;
        let last = t.fleet.last.clone().filter(|last| last.source == source)?;
        t.radio.moved(Channel::new(&last.channel, source.mhz(&last.channel)?)?);
        Some(last)
    }
}
