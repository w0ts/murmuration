//! When the next picture of something that moves is due. The screen has 60 a second, and an even rhythm is every one of them, every
//! second, third or fourth. Where that is too much for the goggles it goes down to the next even one, and tries again later. Where even
//! the slowest is too much there are none for a while.

/// Of the screen, each second
const SCREEN: i64 = 60;
const SLOWEST: i64 = 4;
/// So many pictures are looked at together
const LOOKED_AT: u32 = 40;
/// So many of them may come late, and so much of the time may be spent on them, in percent
const LATE: u32 = 3;
const BUSY: i64 = 60;
/// Pictures that take less than this are not why they are late, and fewer of them would not help: a page was opened, say
const CHEAP: i64 = 30;
/// So many times in a row it must be too much. A page that opens is over by then
const TOO_OFTEN: u32 = 2;
/// The first try at the pace before comes soon; each that fails doubles the time to the next one
const AGAIN_US: i64 = 5_000_000;
const AGAIN_MOST: i64 = 32;
/// So long without trouble as fast as wanted, and all of that is forgotten
const WELL_US: i64 = 30_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rhythm {
    wanted: i64,
    /// One picture in so many of the screen's
    each: i64,
    begun: i64,
    n: i64,
    seen: u32,
    late: u32,
    spent: i64,
    worst: i64,
    faster_at: i64,
    rests_until: i64,
    patience: i64,
    /// Too much, so many times in a row
    bad: u32,
    since: i64,
}

/// Of the last pictures, for the log
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Told {
    pub per_second: i64,
    /// Microseconds for one, and for the slowest
    pub each: i64,
    pub worst: i64,
    pub late: u32,
    /// Pictures a second from now on. 0: it rests
    pub next: i64,
}

impl Rhythm {
    /// `now`: microseconds, as everywhere here
    pub fn new(per_second: i64, now: i64) -> Self {
        let wanted = (SCREEN / per_second.max(1)).clamp(1, SLOWEST);
        Self { wanted, each: wanted, begun: now, n: 0, seen: 0, late: 0, spent: 0, worst: 0, faster_at: 0, rests_until: 0, patience: 1, bad: 0, since: now }
    }

    pub fn is_for(&self, per_second: i64) -> bool {
        self.wanted == Self::new(per_second, 0).wanted
    }

    pub fn due(&self) -> i64 {
        self.begun + self.n * self.each * 1_000_000 / SCREEN
    }

    /// Even the slowest was too much
    pub fn rests(&self, now: i64) -> bool {
        now < self.rests_until
    }

    fn at_pace(&mut self, each: i64, now: i64) {
        (self.each, self.begun, self.n) = (each, now, 1);
        (self.seen, self.late, self.spent, self.worst) = (0, 0, 0, 0);
        (self.bad, self.since) = (0, now);
    }

    /// It rested: nothing is late
    pub fn rested(&mut self, now: i64) {
        let since = self.since;
        self.at_pace(self.each, now);
        (self.n, self.since) = (0, since);
    }

    fn slower(&mut self, now: i64) {
        self.faster_at = now + AGAIN_US * self.patience;
        self.patience = (self.patience * 2).min(AGAIN_MOST);
        if self.each == SLOWEST {
            self.rests_until = self.faster_at;
        }
        self.at_pace((self.each + 1).min(SLOWEST), now);
    }

    /// A picture that was begun and is done. What the last ones were like, once in a while
    pub fn done(&mut self, begun: i64, now: i64) -> Option<Told> {
        self.n += 1;
        self.seen += 1;
        self.spent += now - begun;
        self.worst = self.worst.max(now - begun);
        let period = self.each * 1_000_000 / SCREEN;
        if self.due() + period / 4 < now {
            // left out, and not made up for: the next one is in the same rhythm
            self.late += 1;
            self.n += (now - self.due()) / period + 1;
        }
        if self.seen < LOOKED_AT {
            return None;
        }
        let (each, late) = (self.spent / i64::from(self.seen), self.late);
        let told = Told { per_second: SCREEN / self.each, each, worst: self.worst, late, next: SCREEN / self.each };
        let takes = |of: i64, percent: i64| each * 100 > of * 1_000_000 / SCREEN * percent;
        let is_bad = takes(self.each, BUSY) || late > LATE && takes(self.each, CHEAP);
        self.bad = if is_bad { self.bad + 1 } else { 0 };
        (self.seen, self.late, self.spent, self.worst) = (0, 0, 0, 0);
        let is_wanted = self.each == self.wanted;
        if self.bad >= TOO_OFTEN {
            self.slower(now);
        } else if !is_bad && !is_wanted && now >= self.faster_at && !takes(self.each - 1, BUSY) {
            self.at_pace(self.each - 1, now);
        } else if !is_bad && is_wanted && now - self.since >= WELL_US {
            self.patience = 1;
        }
        let next = if self.rests(now) { 0 } else { SCREEN / self.each };
        Some(Told { next, ..told })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So many seconds, with a picture that takes `us`. The pictures of the last second
    fn run(r: &mut Rhythm, now: &mut i64, seconds: i64, us: i64) -> i64 {
        let (end, mut last) = (*now + seconds * 1_000_000, 0);
        while *now < end {
            if r.rests(*now) {
                *now += 10_000;
                r.rested(*now);
                continue;
            }
            *now = r.due().max(*now);
            let begun = *now;
            *now += us;
            r.done(begun, *now);
            last += i64::from(*now > end - 1_000_000);
        }
        last
    }

    #[test]
    fn it_keeps_even() {
        let (mut now, mut r) = (5, Rhythm::new(60, 5));
        assert!((59..=61).contains(&run(&mut r, &mut now, 5, 6_000)));
        assert!(r.is_for(60) && !r.is_for(30));
        // too much for 60: 30, and 60 again when it is less
        assert!((29..=31).contains(&run(&mut r, &mut now, 3, 15_000)));
        assert!((29..=31).contains(&run(&mut r, &mut now, 2, 6_000)));
        assert!((59..=61).contains(&run(&mut r, &mut now, 20, 6_000)));
        // far too much: the slowest, and it does not try faster ones
        assert!((14..=16).contains(&run(&mut r, &mut now, 90, 38_000)));
        let mut r = Rhythm::new(30, now);
        assert!((29..=31).contains(&run(&mut r, &mut now, 5, 1_000)));
    }

    /// As on the goggles, 2026-12-29: 14 ms each, and now and then a page opens or a thumbnail is made
    #[test]
    fn a_page_that_opens_changes_nothing() {
        let (mut now, mut r) = (0, Rhythm::new(30, 0));
        for _ in 0..20 {
            assert!((29..=31).contains(&run(&mut r, &mut now, 8, 14_000)));
            // five pictures in a row come too late
            for _ in 0..5 {
                now = r.due() + 20_000;
                let begun = now;
                now += 30_000;
                assert!(r.done(begun, now).is_none_or(|t| t.next == 30));
            }
        }
    }

    #[test]
    fn late_but_cheap_is_no_reason() {
        let mut r = Rhythm::new(30, 0);
        for _ in 0..400 {
            let now = r.due() + 45_000;
            assert!(r.done(now - 5_000, now).is_none_or(|t| t.next == 30 && t.late > LATE));
        }
    }

    #[test]
    fn it_comes_back_soon_and_forgets() {
        let (mut now, mut r) = (0, Rhythm::new(30, 0));
        for _ in 0..6 {
            assert!((19..=21).contains(&run(&mut r, &mut now, 6, 24_000)), "a load of a few seconds");
            assert!((29..=31).contains(&run(&mut r, &mut now, 9, 14_000)), "and it is over");
            run(&mut r, &mut now, 40, 14_000);
        }
    }

    #[test]
    fn it_gives_up() {
        let (mut now, mut r) = (0, Rhythm::new(30, 0));
        assert_eq!(run(&mut r, &mut now, 20, 50_000), 0);
        assert!(r.rests(now));
        // it tries again for some seconds, and waits longer each time
        let drawn = (0..600).filter(|_| run(&mut r, &mut now, 1, 50_000) > 0).count();
        assert!((4..=40).contains(&drawn), "{drawn} of 600 s");
        // no longer too much: it goes on
        let left = (r.rests_until - now).max(0) / 1_000_000 + 5;
        run(&mut r, &mut now, left, 5_000);
        assert!((14..=31).contains(&run(&mut r, &mut now, 5, 5_000)) && !r.rests(now));
    }

    #[test]
    fn a_rest_is_not_late() {
        let mut r = Rhythm::new(30, 0);
        r.done(0, 4_000);
        assert_eq!(r.due(), 33_333);
        r.rested(9_000_000);
        assert_eq!((r.due(), r.late), (9_000_000, 0));
        r.done(9_000_000, 9_100_000);
        assert_eq!((r.late, r.due() > 9_100_000), (1, true));
    }
}
