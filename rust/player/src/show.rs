//! Which picture is on the screen, and when. Backwards: back.rs. Times are in us; `now` is a clock that only goes on.

use crate::back::Back;
use crate::out::{Screen, INPUT_BYTES, PICTURES_MAX};
use crate::source::{Next, Picture, Source};
use crate::text::log;

/// After the last encoded picture: no more will come out
pub(crate) const QUIET_US: i64 = 300_000;
/// Behind by more: it goes on from there
const LATE_US: i64 = 200_000;
pub(crate) const STUCK_US: i64 = 3_000_000;
pub(crate) const SOON_US: i64 = 100_000;
/// More than are ever between `give` and `ready`
const RING: usize = 64;

pub(crate) const UNREADABLE: &str = "Cannot be read";
pub(crate) const NO_PICTURE: &str = "The decoder gives no picture";
pub(crate) const STUCK: &str = "The decoder does not go on";

/// A decoded picture, and when it is shown
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Waiting {
    pub picture: usize,
    pub us: i64,
}

pub struct Show<S, O> {
    pub source: S,
    pub out: O,
    /// Read, and not given yet
    pub(crate) next: Picture,
    pub(crate) has_next: bool,
    /// The source has no more
    pub(crate) over: bool,
    /// It broke off
    pub(crate) bad: bool,
    pub(crate) goes: bool,
    /// At the end, or backwards at the start
    pub(crate) ended: bool,
    /// Of its own speed; less than 0: backwards
    pub(crate) percent: i64,
    pub(crate) back: Back,
    /// Of the picture on the screen, or where a jump goes to
    pub(crate) at: i64,
    /// After a jump: pictures before `at` are not shown
    pub(crate) searching: bool,
    /// While searching: the last one before it, for a jump behind the last picture
    spare: Option<Waiting>,
    pub(crate) queue: Vec<Waiting>,
    pub(crate) number: u32,
    /// Pictures from before a jump are not shown
    pub(crate) valid_from: u32,
    times: [i64; RING],
    /// This time of the recording is at that time of ours
    pub(crate) clock_us: i64,
    pub(crate) clock_at: i64,
    /// When a picture last came
    pub(crate) heard: i64,
    /// When the jump was asked for
    pub(crate) asked: i64,
    pub shown: u32,
    late: u32,
    /// It cannot go on
    pub why: Option<&'static str>,
}

impl<S: Source, O: Screen> Show<S, O> {
    pub fn new(source: S, out: O, from_us: i64, percent: i64, now: i64) -> Self {
        let mut show = Self {
            source,
            out,
            next: Picture::new(INPUT_BYTES),
            has_next: false,
            over: false,
            bad: false,
            goes: true,
            ended: false,
            percent,
            back: Back::default(),
            at: 0,
            searching: false,
            spare: None,
            queue: Vec::with_capacity(PICTURES_MAX),
            number: 1,
            valid_from: 0,
            times: [0; RING],
            clock_us: 0,
            clock_at: 0,
            heard: 0,
            asked: 0,
            shown: 0,
            late: 0,
            why: None,
        };
        show.jump(from_us, now);
        show
    }

    fn drop_spare(&mut self) {
        if let Some(spare) = self.spare.take() {
            self.out.leave_out(spare.picture);
        }
    }

    pub(crate) fn drop_queue(&mut self) {
        for p in self.queue.drain(..) {
            self.out.leave_out(p.picture);
        }
    }

    pub fn jump(&mut self, us: i64, now: i64) {
        let us = us.min(self.source.about().us).max(0);
        self.drop_spare();
        self.drop_queue();
        (self.has_next, self.over, self.bad, self.ended) = (false, false, false, false);
        self.valid_from = self.number;
        self.at = us;
        self.searching = true;
        if self.percent < 0 {
            self.back_from(us + 1, false, now);
            return;
        }
        (self.asked, self.heard) = (now, now);
        if !self.source.jump(us) {
            self.why = Some(UNREADABLE);
        }
    }

    /// How much of the recording has passed since clock_us, whichever way
    fn gone(&self, now: i64) -> i64 {
        (now - self.clock_at) * self.percent.abs() / 100
    }

    /// The picture on the screen stays until the next one is due
    pub fn speed(&mut self, percent: i64, now: i64) {
        let turns = (percent < 0) != (self.percent < 0);
        self.percent = percent;
        self.clock_us = self.at;
        self.clock_at = now;
        if !turns {
            return;
        }
        if percent > 0 {
            self.back_leave();
            self.jump(self.at, now);
            return;
        }
        self.drop_spare();
        let searches = self.searching;
        self.back_from(if searches { self.at + 1 } else { self.at }, !searches, now);
    }

    pub fn go(&mut self, goes: bool, now: i64) {
        if goes && !self.goes {
            (self.clock_us, self.clock_at, self.heard) = (self.at, now, now);
        }
        self.goes = goes;
    }

    /// The picture that was read goes to the decoder. If not: again at the next step
    pub(crate) fn give_next(&mut self) -> bool {
        self.times[self.number as usize % RING] = self.next.us;
        if !self.out.give(self.next.bytes(), self.number) {
            return false;
        }
        self.number = self.number.wrapping_add(1);
        self.has_next = false;
        true
    }

    fn feed(&mut self) {
        while !self.over && self.out.has_room() {
            if !self.has_next {
                let next = self.source.next(&mut self.next);
                if next != Next::Picture {
                    self.over = true;
                    self.bad = next == Next::Bad;
                    return;
                }
                self.has_next = true;
            }
            if !self.give_next() {
                return;
            }
        }
    }

    /// The next one that came out, and is of now
    pub(crate) fn came_out(&mut self) -> Option<Waiting> {
        while let Some((picture, number)) = self.out.ready() {
            let is_before = |a: u32, b: u32| (a.wrapping_sub(b) as i32) < 0;
            if !is_before(number, self.valid_from) && is_before(number, self.number) {
                return Some(Waiting { picture, us: self.times[number as usize % RING] });
            }
            self.out.leave_out(picture);
        }
        None
    }

    /// On the screen with it
    pub(crate) fn put(&mut self, p: Waiting, now: i64) {
        let took = (now - self.asked) / 1000;
        if self.shown == 0 {
            log(&format!("player: first picture after {took} ms"));
        } else if self.searching {
            log(&format!("player: jump to {} ms took {took} ms", p.us / 1000));
        }
        self.shown += 1;
        self.at = p.us;
        if self.searching {
            (self.clock_us, self.clock_at) = (p.us, now);
        }
        self.searching = false;
        self.out.show(p.picture);
    }

    fn take(&mut self, now: i64) {
        while self.queue.len() < PICTURES_MAX {
            let Some(one) = self.came_out() else { return };
            self.heard = now;
            if !self.searching {
                self.queue.push(one);
                continue;
            }
            self.drop_spare();
            if one.us < self.at {
                self.spare = Some(one);
            } else {
                self.put(one, now);
            }
        }
    }

    /// The newest one whose time has come
    fn due(&mut self, now: i64) {
        let Some(first) = self.queue.first().copied() else { return };
        let mut t = self.clock_us + self.gone(now);
        if t - first.us > LATE_US * self.percent / 100 {
            t = first.us;
            (self.clock_us, self.clock_at) = (t, now);
        }
        let mut last = None;
        while let Some(p) = self.queue.first().copied().filter(|p| p.us <= t) {
            self.queue.remove(0);
            if let Some(late) = last.replace(p) {
                self.out.leave_out(late.picture);
                self.late += 1;
            }
        }
        if let Some(p) = last {
            self.put(p, now);
        }
    }

    /// When it must be called again, if nothing happens before
    pub fn step(&mut self, now: i64) -> i64 {
        if self.why.is_some() {
            return now + SOON_US;
        }
        if self.back.on {
            return self.back_step(now);
        }
        self.take(now);
        self.feed();
        if self.goes && !self.searching {
            self.due(now);
        }
        if self.over && now - self.heard > QUIET_US {
            self.nothing_more(now);
        }
        if !self.over && self.queue.is_empty() && (self.goes || self.searching) && now - self.heard > STUCK_US {
            self.why = Some(STUCK);
        }
        let next = self.queue.first().filter(|_| self.goes).map(|p| self.clock_at + (p.us - self.clock_us) * 100 / self.percent);
        next.unwrap_or(i64::MAX).min(now + SOON_US)
    }

    /// All were given, and no more come out
    fn nothing_more(&mut self, now: i64) {
        // a jump to behind the last picture shows that one
        if self.searching {
            if let Some(last) = self.spare.take() {
                self.put(last, now);
            }
        }
        if !self.queue.is_empty() || !(self.goes || self.searching) {
            return;
        }
        if self.shown == 0 {
            self.why = Some(if self.bad { UNREADABLE } else { NO_PICTURE });
        } else if self.bad && !self.ended {
            log(&format!("player: the recording breaks off at {} ms", self.at / 1000));
        }
        self.ended = true;
        self.searching = false;
    }

    /// Where it is, in ms, and how it goes
    pub fn place(&self) -> (i64, &'static str) {
        let word = match (self.ended, self.percent > 0, self.goes) {
            (true, true, _) => return (self.source.about().us / 1000, "end"),
            (true, false, _) => "start",
            (_, _, true) => "go",
            _ => "pause",
        };
        (self.at / 1000, word)
    }

    /// For the log, when it is over
    pub fn sums(&self) -> String {
        let shown = format!("player: {} shown, {} too late", self.shown, self.late);
        match self.back.sums() {
            Some(back) => format!("{shown}\nplayer: {back}"),
            None => shown,
        }
    }
}
