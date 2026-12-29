//! Back while a receiver of ours runs.
//!
//! - pressed over the picture: Home. On Home's first page: the picture. More presses are only more of these
//! - held, from both and from a panel over the picture: the receiver is stopped. Over the picture it asks first when its aircraft may be in the air
//!   (receive/stop.rs), on Home it does not. While a DJI aircraft is armed nothing is stopped
//!
//! After a moment a bar shows how long it still takes. Let go before its end nothing happens, and that press was no press. Only a
//! press that began there counts, not one that has closed a question.

use home_ui::{Canvas, Font};

use crate::kit::{self, area, Area, ACCENT, LIT, TEXT};
use crate::panel::{self, Side, FOOT, GROUND, TRACK};

/// A press that is not meant to be held shows nothing
const SHOWS_MS: i64 = 400;
/// Nobody has looked for so long: it may have been let go in between
const BLIND_MS: i64 = 700;
/// Rounds are closer together than this, a whole page drawn in each. What a gap has more was not seen, and does not count as held
const SEEN_MS: i64 = 300;
/// The buttons say it a little later than their state does
const AFTER_MS: i64 = 300;
/// A press that came before Home was on the screen
const EARLY_MS: i64 = 500;

/// In seconds, and what it is without a choice of the user's
pub const TAKES: [u8; 3] = [1, 2, 3];
pub const USUAL: u8 = 2;

/// Where it lies, over the picture and on Home
pub const FRAME: Area = panel::place(Side::Foot, 760, 150, FOOT);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// The bar is on the screen, and a little longer than before
    Fills,
    /// It was held long enough. Once
    Stops,
    LetGo,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Hold {
    since: Option<i64>,
    /// It is down since then, with what was not seen
    from: i64,
    looked: i64,
    counts: bool,
    shown: bool,
    let_go: Option<i64>,
}

impl Hold {
    /// Every round. `may`: a receiver could be stopped from here now. `takes`: in ms
    pub fn look(&mut self, now: i64, down: bool, may: bool, takes: i64) -> Step {
        let Some(since) = self.since.filter(|_| down) else {
            let was = std::mem::take(self);
            if down {
                *self = Self { since: Some(now), from: now, looked: now, counts: may, ..Self::default() };
                return Step::Nothing;
            }
            self.let_go = if was.shown { Some(now) } else { was.let_go };
            return if was.counts { Step::LetGo } else { Step::Nothing };
        };
        self.counts &= may && self.blind(now).is_none();
        let gap = now - self.looked;
        let since = since + (gap - SEEN_MS).max(0);
        (self.since, self.looked) = (Some(since), now);
        if !self.counts || now - since < SHOWS_MS {
            return Step::Nothing;
        }
        self.shown = true;
        if now - since < takes {
            return Step::Fills;
        }
        self.counts = false;
        Step::Stops
    }

    /// Nobody has looked for so many ms: too long for a hold that counted
    pub fn blind(&self, now: i64) -> Option<i64> {
        Some(now - self.looked).filter(|gap| self.counts && *gap > BLIND_MS)
    }

    /// Its bar is on the screen, but it was let go now: how long it was down, and how much of that was seen
    pub fn too_short(&self, now: i64) -> Option<(i64, i64)> {
        let since = self.since.filter(|_| self.counts && self.shown)?;
        Some((now - self.from, self.looked - since))
    }

    /// It is down, whether that counts or not
    pub fn is_down(&self) -> bool {
        self.since.is_some()
    }

    pub fn counts(&self) -> bool {
        self.counts
    }

    /// In thousandths, once it is on the screen
    pub fn part(&self, now: i64, takes: i64) -> Option<i32> {
        let since = self.since.filter(|_| self.counts && self.shown)?;
        Some(((now - since) * 1000 / takes.max(1)).clamp(0, 1000) as i32)
    }

    /// What the buttons say of this Back, let go or held for long, is no press of the user's
    pub fn eats(&self, now: i64) -> bool {
        self.shown || self.let_go.is_some_and(|at| now - at <= AFTER_MS)
    }
}

/// `opened`: Home is on the screen since then, because of Back. The next press came before that: it went to core.display, and arrives as
/// a wish to see Home
pub fn is_early(opened: Option<i64>, now: i64) -> bool {
    opened.is_some_and(|at| now - at <= EARLY_MS)
}

/// `alone`: the screen is only as large as this
pub fn draw(c: &mut impl Canvas, name: &str, part: i32, alone: bool) {
    const IN: i32 = 40;
    let b = FRAME;
    panel::ground(c, b, alone, if alone { GROUND } else { LIT });
    kit::center(c, Font::Strong, area(b.x, b.y + 16, b.w, 70), &format!("Hold to stop {name}"), TEXT);
    let (w, y) = (b.w - 2 * IN, b.y + b.h - 48);
    c.rect(b.x + IN, y, w, 16, 8, TRACK);
    c.rect(b.x + IN, y, (w * part / 1000).max(16), 16, 8, ACCENT);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Down from 0 on, looked at every 50 ms: what came when, without what repeats
    fn held(until: i64, takes: i64, may: impl Fn(i64) -> bool) -> (Vec<(i64, Step)>, Hold) {
        let mut hold = Hold::default();
        let mut came: Vec<(i64, Step)> = Vec::new();
        for now in (0..=until + 50).step_by(50) {
            let step = hold.look(now, now <= until, may(now), takes);
            if came.last().map_or(Step::Nothing, |l| l.1) != step {
                came.push((now, step));
            }
        }
        (came, hold)
    }

    #[test]
    fn how_long_it_takes() {
        assert_eq!(held(300, 2000, |_| true).0, [(350, Step::LetGo)]);
        assert_eq!(held(1900, 2000, |_| true).0, [(400, Step::Fills), (1950, Step::LetGo)]);
        // once, and nothing more until it is let go
        assert_eq!(held(9000, 2000, |_| true).0, [(400, Step::Fills), (2000, Step::Stops), (2050, Step::Nothing)]);
        assert_eq!(held(1000, 1000, |_| true).0[1], (1000, Step::Stops));
    }

    #[test]
    fn what_does_not_count() {
        assert_eq!(held(9000, 2000, |now| now > 50).0, []); // it began on a panel
        assert_eq!(held(9000, 2000, |now| now < 1000).0, [(400, Step::Fills), (1000, Step::Nothing)]); // a DJI aircraft was armed
        let mut hold = Hold::default();
        hold.look(0, true, true, 2000);
        assert_eq!((hold.look(2500, true, true, 2000), hold.counts()), (Step::Nothing, false));
        // nobody looked
    }

    #[test]
    fn what_nobody_saw_does_not_count() {
        let mut hold = Hold::default();
        hold.look(0, true, true, 1000);
        assert_eq!(hold.look(600, true, true, 1000), Step::Nothing); // two taps, perhaps
        let steps: Vec<Step> = (1..=7).map(|i| hold.look(600 + i * 100, true, true, 1000)).collect();
        assert_eq!((steps[5], steps[6]), (Step::Fills, Step::Stops));
    }

    #[test]
    fn slow_rounds_count() {
        let mut hold = Hold::default();
        let stops = (0..).map(|i| i * 250).find(|now| hold.look(*now, true, true, 2000) == Step::Stops);
        assert_eq!(stops, Some(2000));
    }

    /// The goggles with a receiver behind Home: each round only a little too slow, or a single one much
    #[test]
    fn slower_rounds_take_a_little_longer() {
        let mut hold = Hold::default();
        let stops = (0..100).map(|i| i * 320).find(|now| hold.look(*now, true, true, 2000) == Step::Stops);
        assert_eq!(stops, Some(2240));
        let mut hold = Hold::default();
        let stops = (0..100).map(|i| i * 50 + if i > 10 { 400 } else { 0 }).find(|now| hold.look(*now, true, true, 2000) == Step::Stops);
        assert_eq!(stops, Some(2150));
    }

    #[test]
    fn let_go_too_early() {
        let mut hold = Hold::default();
        for now in [0, 50, 550, 1050] {
            hold.look(now, true, true, 2000);
        }
        assert_eq!(hold.too_short(1100), Some((1100, 650)));
        assert_eq!(held(300, 2000, |_| true).1.too_short(350), None);
    }

    #[test]
    fn its_own_press_is_none() {
        assert!(!held(300, 2000, |_| true).1.eats(350));
        let hold = held(1000, 2000, |_| true).1;
        assert!(hold.eats(1300) && !hold.eats(1400));
        let mut next = hold;
        next.look(1100, true, true, 2000);
        assert!(!next.eats(1150), "the next press was not held");
        assert!(is_early(Some(100), 600) && !is_early(Some(100), 601) && !is_early(None, 0));
    }

    #[test]
    fn the_bar() {
        let mut hold = Hold::default();
        hold.look(0, true, true, 2000);
        assert_eq!(hold.part(100, 2000), None);
        for now in [100, 200, 300, 400, 500] {
            hold.look(now, true, true, 2000);
        }
        assert_eq!((hold.part(500, 2000), hold.part(1000, 2000)), (Some(250), Some(500)));
    }
}
