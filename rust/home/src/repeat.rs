//! A direction that is held goes on by itself: in lists, grids and along rows, and where it changes a number. It never presses,
//! answers, opens or leaves anything, and ends with the page it began on. The goggles' keys have no repeats of their own.

use home_ui::Key;

const FIRST_MS: i64 = 400;
const NEXT_MS: i64 = 120;
const FAST_MS: i64 = 60;
/// Home stood still: what is held now is not what was pressed then
const LATE_MS: i64 = 1000;
/// From so many repeats on, on a long page
const FAST_FROM: u32 = 8;
const FASTER_FROM: u32 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Repeat {
    key: Option<Key>,
    /// How often it has gone on
    pub n: u32,
    next: i64,
}

pub fn is_direction(key: Key) -> bool {
    matches!(key, Key::Up | Key::Down | Key::Left | Key::Right)
}

impl Repeat {
    /// The first step was done, on a page that is still there
    pub fn begin(key: Key, now: i64) -> Self {
        Self { key: Some(key).filter(|k| is_direction(*k)), n: 0, next: now + FIRST_MS }
    }

    /// The key that is to come again now. `held`: what is down
    pub fn due(&mut self, held: Option<Key>, now: i64) -> Option<Key> {
        let key = self.key?;
        if held != self.key || now - self.next > LATE_MS {
            *self = Self::default();
            return None;
        }
        (now >= self.next).then_some(key)
    }

    /// The next one comes soon: a number of many steps
    pub fn hurry(&mut self, now: i64) {
        self.next = now + FAST_MS;
    }

    /// How many steps at once. `long`: a page with more than fits, `many` steps of it when it goes fastest
    pub fn steps(&mut self, now: i64, long: bool, many: u32) -> u32 {
        let steps = if long && self.n >= FASTER_FROM { many } else { 1 };
        self.n += 1;
        self.next = now + if long && self.n >= FAST_FROM { FAST_MS } else { NEXT_MS };
        steps
    }

    /// The keys may be waited for so long, `most` at most
    pub fn wait(&self, now: i64, most: i32) -> i32 {
        match self.key {
            Some(_) => (self.next - now).clamp(1, i64::from(most.max(1))) as i32,
            None => most,
        }
    }
}

/// Whether these goggles tell that a button is let go. Learned from the presses: without it a direction must not go on, and a
/// press cannot be held
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LetsGo {
    down: Option<Key>,
    told: bool,
    /// Another one came, and the one before was never let go
    missed: bool,
}

impl LetsGo {
    pub fn pressed(&mut self, key: Key) {
        self.missed |= self.down.is_some();
        self.down = Some(key);
    }

    /// `held`: what is down now
    pub fn look(&mut self, held: Option<Key>) {
        if self.down.is_some() && held.is_none() {
            (self.down, self.told) = (None, true);
        }
    }

    /// Any of them, on goggles that tell when it is let go
    pub fn is_surely_down(&self) -> bool {
        self.told && self.down.is_some()
    }

    /// As far as anybody knows it was not let go since
    pub fn is_down(&self, key: Key) -> bool {
        self.down == Some(key)
    }

    /// The screen was opened or closed: what is down is not known any more
    pub fn lost(&mut self) {
        self.down = None;
    }

    pub fn is_told(&self) -> bool {
        self.told
    }

    /// Nothing speaks against it yet
    pub fn may_be_told(&self) -> bool {
        self.told || !self.missed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// When it comes, and how many steps, while it is held for so long
    fn held(ms: i64, long: bool) -> Vec<(i64, u32)> {
        let mut r = Repeat::begin(Key::Down, 0);
        (0..=ms).filter_map(|now| r.due(Some(Key::Down), now).map(|_| (now, r.steps(now, long, 4)))).collect()
    }

    #[test]
    fn the_rhythm() {
        assert_eq!(held(700, false), [(400, 1), (520, 1), (640, 1)]);
        assert_eq!(held(399, true), []);
        let long = held(3000, true);
        assert_eq!((long[7].0 - long[6].0, long[8].0 - long[7].0, long[29].1, long[30].1), (120, 60, 1, 4));
    }

    #[test]
    fn a_number_of_many_steps() {
        let mut r = Repeat::begin(Key::Right, 0);
        let mut at = vec![];
        for now in 0..2000 {
            if r.due(Some(Key::Right), now).is_some() {
                r.steps(now, false, 1);
                r.hurry(now);
                at.push(now);
            }
        }
        assert_eq!((at[0], at[1], at[24]), (400, 460, 1840), "from one end to the other in less than two seconds");
    }

    #[test]
    fn what_ends_it() {
        for (held, now) in [(None, 500), (Some(Key::Up), 500), (Some(Key::Down), 1500)] {
            let mut r = Repeat::begin(Key::Down, 0);
            assert_eq!(r.due(held, now), None);
            assert_eq!((r, r.due(Some(Key::Down), 400)), (Repeat::default(), None));
        }
        assert_eq!(Repeat::begin(Key::Ok, 0).due(Some(Key::Ok), 500), None);
        assert_eq!((Repeat::begin(Key::Up, 0).wait(390, 100), Repeat::begin(Key::Up, 0).wait(450, 100), Repeat::default().wait(9, 100)), (10, 1, 100));
    }

    #[test]
    fn letting_go() {
        let mut l = LetsGo::default();
        l.pressed(Key::Down);
        l.look(Some(Key::Down));
        assert_eq!((l.is_told(), l.may_be_told()), (false, true));
        l.lost(); // another screen has nothing down: that is no letting go
        l.look(None);
        assert_eq!((l.is_told(), l.may_be_told()), (false, true));
        l.pressed(Key::Down);
        l.pressed(Key::Down); // the one before is still down, as it seems
        assert_eq!((l.is_told(), l.may_be_told()), (false, false));
        l.look(None);
        assert_eq!((l.is_told(), l.may_be_told()), (true, true));
        l.pressed(Key::Up);
        l.pressed(Key::Left); // from one direction into the next
        assert!(l.may_be_told());
    }
}
