//! A recording backwards. A picture needs the ones before it, back to the last key picture: so they are decoded forwards from
//! there, and the last few before what is on the screen are kept and shown from behind. Then the same again for the ones before.
//!
//! The kept ones stay in the decoder's own pictures, without a copy: how many is a matter of memory (`out::keeps`). When the
//! decoder is too slow to come round in time, only every 2nd, 3rd, ... picture is shown, evenly, at the speed that was asked for.

use crate::out::{keeps, Screen};
use crate::show::{Show, Waiting, NO_PICTURE, QUIET_US, SOON_US, STUCK, STUCK_US, UNREADABLE};
use crate::source::{Next, Source};

const LATE_US: i64 = 100_000;
/// Two pictures, when it catches up
const APART_US: i64 = 10_000;
/// More in a second are not seen
const PANEL_HZ: f64 = 60.0;
/// Too few to measure by
const FEW: i64 = 8;
/// Rounds without a picture, one after the other
const EMPTY_MOST: u32 = 3;
/// A second of the fastest recordings. With more left out nothing can be made out; then rather later than fewer
const EVERY_MOST: i64 = 60;
/// Of what the decoder was measured to do: at the edge of a group two rounds follow each other
const SURE: f64 = 0.45;

#[derive(Debug, Default)]
pub struct Back {
    pub(crate) on: bool,
    /// A round is being decoded
    runs: bool,
    /// Nothing is before what is kept
    first: bool,
    /// Of this round: all are given
    fed: bool,
    /// So many came out
    got: i64,
    /// So many are kept, at the end of the queue
    fresh: usize,
    /// Every so many pictures
    every: i64,
    /// The round is for the ones before that
    before: i64,
    /// Where it began
    key: i64,
    /// The last one it is for; the last that came out
    last: i64,
    came: i64,
    /// The key picture, and how many pictures are from it on
    group_at: i64,
    group: i64,
    first_at: i64,
    last_at: i64,
    shown_at: i64,
    /// Pictures a second that come out; 0: not measured yet
    speed: f64,
    /// Nothing was there when it was due
    dry: bool,
    /// Rounds without a picture, one after the other
    empty: u32,
    rounds: u32,
    waits: u32,
}

impl Back {
    pub(crate) fn sums(&self) -> Option<String> {
        let speed = self.speed.round() as i64;
        let Self { rounds, waits, group, every, .. } = self;
        let text = format!("backwards: {rounds} rounds, waited {waits} times, {speed} pictures a second, groups of {group}, every {every}.");
        (*rounds > 0).then_some(text)
    }
}

/// 1: every picture, 2: every second one, ...
fn every(shown_s: f64, group: f64, decodes_s: f64, keeps: usize) -> i64 {
    // not measured yet: the first round tells
    if decodes_s <= 0.0 {
        return 1;
    }
    let by_decoder = shown_s * group / (SURE * decodes_s * keeps as f64);
    let most = by_decoder.max(shown_s / PANEL_HZ);
    if most < EVERY_MOST as f64 {
        ((most - 0.01).ceil() as i64).max(1)
    } else {
        EVERY_MOST
    }
}

impl<S: Source, O: Screen> Show<S, O> {
    fn per_second(&self) -> f64 {
        -self.percent as f64 / 100.0 * 1e6 / self.source.about().frame_us as f64
    }

    fn keeps(&self) -> usize {
        keeps(self.out.pictures())
    }

    /// Of the rounds before: these can be shown
    fn old(&self) -> usize {
        self.queue.len() - self.back.fresh
    }

    pub(crate) fn back_leave(&mut self) {
        self.drop_queue();
        (self.back.fresh, self.back.on, self.back.runs) = (0, false, false);
    }

    /// The ones before that time. Not `now_shown`: the first of them at once
    pub(crate) fn back_from(&mut self, us: i64, now_shown: bool, now: i64) {
        self.drop_queue();
        let (speed, group) = (self.back.speed, self.back.group.max(1));
        self.back = Back { on: true, before: us, speed, group, group_at: -1, ..Back::default() };
        (self.has_next, self.ended, self.over, self.bad) = (false, false, false, false);
        self.valid_from = self.number;
        self.searching = !now_shown;
        self.clock_us = us;
        (self.clock_at, self.asked, self.heard) = (now, now, now);
    }

    // ---- one round: from the key picture to what was shown last ----

    fn read_next(&mut self) -> bool {
        if !self.has_next {
            let next = self.source.next(&mut self.next);
            self.has_next = next == Next::Picture;
            self.bad |= next == Next::Bad;
        }
        self.has_next
    }

    /// The queue: first the ones of the rounds before, the next to be shown in front; then this round's, the oldest in front
    fn round_begin(&mut self, now: i64) {
        if !self.source.jump(self.back.before - 1) {
            self.why = Some(UNREADABLE);
            return;
        }
        self.has_next = false;
        self.valid_from = self.number;
        (self.back.fed, self.back.got, self.back.last, self.back.came) = (false, 0, -1, -1);
        self.heard = now;
        if !self.read_next() || self.next.us >= self.back.before {
            self.back.first = true;
            return;
        }
        let (per_second, keeps, frame_us) = (self.per_second(), self.keeps(), self.source.about().frame_us);
        let b = &mut self.back;
        b.key = self.next.us;
        if b.key != b.group_at {
            b.group_at = b.key;
            b.group = (b.before - b.key) / frame_us + 1;
        }
        b.every = every(per_second, b.group as f64, b.speed, keeps);
        b.runs = true;
    }

    fn round_end(&mut self) {
        let (old, frame_us) = (self.old(), self.source.about().frame_us);
        let b = &mut self.back;
        let fresh = &mut self.queue[old..];
        let oldest = fresh.first().map_or(b.key, |p| p.us);
        if b.got >= FEW && b.last_at > b.first_at {
            let now = (b.got - 1) as f64 * 1e6 / (b.last_at - b.first_at) as f64;
            b.speed = if b.speed > 0.0 { (b.speed + now) / 2.0 } else { now };
        }
        b.empty = if fresh.is_empty() { b.empty + 1 } else { 0 };
        b.before = oldest;
        // on in the group before, at the same distance; but not past the very first picture
        if oldest <= b.key {
            b.before -= (b.every - 1) * frame_us;
            if b.before < 1 && oldest > 0 {
                b.before = 1;
            }
        }
        b.first |= b.before <= 0;
        // from behind
        fresh.reverse();
        (b.fresh, b.runs) = (0, false);
        b.rounds += 1;
    }

    fn back_feed(&mut self) {
        let reorders = self.source.about().reorders;
        // reordered: more push the last ones out
        while self.out.has_room() && (!self.back.fed || reorders) {
            if !self.read_next() {
                self.back.fed = true;
                return;
            }
            if self.next.decode_us >= self.back.before {
                self.back.fed = true;
                if !reorders {
                    return;
                }
            }
            if !self.give_next() {
                return;
            }
            if self.next.us < self.back.before {
                self.back.last = self.back.last.max(self.next.us);
            }
        }
    }

    fn keep(&mut self, p: Waiting) {
        if self.queue.len() >= self.keeps() {
            // cannot be: a round begins with room
            if self.back.fresh == 0 {
                self.out.leave_out(p.picture);
                return;
            }
            let oldest = self.queue.remove(self.old());
            self.out.leave_out(oldest.picture);
            self.back.fresh -= 1;
        }
        self.queue.push(p);
        self.back.fresh += 1;
    }

    fn back_take(&mut self, now: i64) {
        while let Some(one) = self.came_out() {
            let b = &mut self.back;
            if !b.runs {
                self.out.leave_out(one.picture);
                continue;
            }
            (self.heard, b.last_at) = (now, now);
            if b.got == 0 {
                b.first_at = now;
            }
            let wanted = one.us < b.before && b.got % b.every == 0 && one.us > b.came;
            b.got += 1;
            b.came = b.came.max(one.us);
            if wanted {
                self.keep(one);
            } else {
                self.out.leave_out(one.picture);
            }
        }
    }

    // ---- the screen ----

    fn due_at(&self, p: Waiting) -> i64 {
        self.clock_at + (self.clock_us - p.us) * 100 / -self.percent
    }

    fn show_first(&mut self, now: i64) {
        self.back.shown_at = now;
        let first = self.queue.remove(0);
        self.put(first, now);
    }

    fn back_due(&mut self, now: i64) {
        // the decoder is late: the clock waits
        if self.old() == 0 {
            if !self.back.dry && !self.back.first {
                self.back.waits += 1;
            }
            self.back.dry = true;
            return;
        }
        let first = self.queue[0];
        let late = now - self.due_at(first);
        if late < 0 || now - self.back.shown_at < APART_US {
            return;
        }
        // on from here: none is left out
        if self.back.dry || late > LATE_US {
            (self.clock_us, self.clock_at) = (first.us, now);
        }
        self.back.dry = false;
        self.show_first(now);
    }

    /// Early enough that it is done when the kept ones have been shown, and not before a good part of the room is free
    fn is_time(&self) -> bool {
        let (b, n, keeps) = (&self.back, self.queue.len(), self.keeps());
        if b.runs || b.first || n >= keeps {
            return false;
        }
        let lasts = n as f64 * b.every as f64 / self.per_second();
        let takes = if b.speed > 0.0 { b.group as f64 / b.speed } else { 0.0 };
        n <= keeps / 2 || lasts < takes / SURE
    }

    pub(crate) fn back_step(&mut self, now: i64) -> i64 {
        if self.is_time() {
            self.round_begin(now);
        }
        if self.why.is_some() {
            return now + SOON_US;
        }
        self.back_take(now);
        if self.back.runs {
            self.back_feed();
        }
        self.back_goes_on(now);
        if self.searching && self.old() > 0 {
            self.show_first(now);
        } else if self.goes && !self.ended {
            self.back_due(now);
        }
        if self.back.first && self.queue.is_empty() && !self.back.runs && !self.ended && (self.goes || self.searching) {
            if self.shown == 0 {
                self.why = Some(if self.bad { UNREADABLE } else { NO_PICTURE });
            }
            self.ended = true;
            self.searching = false;
        }
        if self.is_time() {
            return now;
        }
        let next = if self.goes && self.old() > 0 { self.due_at(self.queue[0]) } else { now + SOON_US };
        next.max(self.back.shown_at + APART_US).min(now + SOON_US)
    }

    /// The end of a round, or of all of it
    fn back_goes_on(&mut self, now: i64) {
        let quiet = now - self.heard;
        // the last ones may not come out: without them
        if self.back.runs && self.back.fed && (self.back.came >= self.back.last || quiet > QUIET_US) {
            self.round_end();
        }
        if self.back.runs && !self.back.fed && quiet > STUCK_US {
            self.why = Some(STUCK);
        }
        // not through all of a long recording
        if self.back.empty >= EMPTY_MOST && self.queue.is_empty() {
            self.why = Some(if self.shown > 0 { STUCK } else { NO_PICTURE });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_many_are_left_out() {
        assert_eq!(every(15.0, 30.0, 240.0, 6), 1, "60 a second at a quarter");
        assert_eq!(every(15.0, 60.0, 120.0, 6), 3, "long groups, a slower decoder");
        assert_eq!(every(120.0, 1.0, 240.0, 6), 2, "each stands alone: more than the display shows");
        assert_eq!(every(15.0, 216_000.0, 240.0, 6), EVERY_MOST, "an hour without a key picture");
        assert_eq!(every(15.0, 4e6, 1e-9, 1), EVERY_MOST, "a decoder that gives next to nothing");
        assert_eq!(every(f64::INFINITY, 30.0, 240.0, 6), EVERY_MOST, "without end");
        assert_eq!(every(15.0, 30.0, 0.0, 6), 1, "not measured yet");
    }
}
