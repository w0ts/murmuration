//! The joystick of a replay: speed and direction, in steps from fast backwards over the still picture to fast forwards.

use home_ui::Key;

use crate::player::Is;

/// Percent of its own speed; the other way the same
const SPEEDS: [i32; 4] = [25, 50, 100, 200];
const MOST: i32 = SPEEDS.len() as i32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Jog {
    /// 0: the still picture, less: backwards
    step: i32,
    /// The last one that was none
    moved: i32,
}

impl Default for Jog {
    fn default() -> Self {
        Self { step: -1, moved: -1 }
    }
}

impl Jog {
    pub fn is_still(self) -> bool {
        self.step == 0
    }

    pub fn is_back(self) -> bool {
        self.step < 0
    }

    /// Also for a still picture: how it goes on
    pub fn percent(self) -> i32 {
        let step = if self.step == 0 { self.moved } else { self.step };
        SPEEDS[(step.unsigned_abs() as usize).clamp(1, SPEEDS.len()) - 1] * step.signum()
    }

    pub fn word(self) -> &'static str {
        match self.step {
            0 => "Still frame",
            -1 => "Back, 1/4 speed",
            -2 => "Back, half speed",
            -3 => "Back",
            ..-3 => "Back, 2x speed",
            1 => "Forward, 1/4 speed",
            2 => "Forward, half speed",
            3 => "Forward",
            _ => "Forward, 2x speed",
        }
    }

    /// Whether something is different. At the start and at the end only the other way is open
    pub fn key(&mut self, key: Key, is: Is) -> bool {
        let stands = matches!(is, Is::Start | Is::End);
        let from = if stands { 0 } else { self.step };
        let step = match key {
            Key::Left if is != Is::Start => (from - 1).max(-MOST),
            Key::Right if is != Is::End => (from + 1).min(MOST),
            Key::Ok if stands => -self.moved,
            Key::Ok if self.step == 0 => self.moved,
            Key::Ok => 0,
            _ => return false,
        };
        let changed = step != self.step || stands;
        self.step = step;
        if step != 0 {
            self.moved = step;
        }
        changed
    }
}

pub fn hint(is: Is) -> &'static str {
    match is {
        Is::Failed => "Back: close.",
        Is::Start => "Right or press: forward. Back: close.",
        Is::End => "Left or press: reverse. Back: close.",
        Is::Paused => "Press: play. Left: reverse. Right: forward. Back: close.",
        _ => "Press: still frame. Left: reverse. Right: forward. Back: close.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(jog: &mut Jog, key: Key, is: Is) -> Vec<i32> {
        std::iter::from_fn(|| jog.key(key, is).then(|| if jog.is_still() { 0 } else { jog.percent() })).collect()
    }

    #[test]
    fn from_one_end_to_the_other() {
        let mut jog = Jog::default();
        assert_eq!((jog.percent(), jog.is_back(), jog.word()), (-25, true, "Back, 1/4 speed"));
        assert_eq!(all(&mut jog, Key::Left, Is::Goes), [-50, -100, -200]);
        assert_eq!(all(&mut jog, Key::Right, Is::Goes), [-100, -50, -25, 0, 25, 50, 100, 200]);
        assert!(!jog.key(Key::Up, Is::Goes));
    }

    #[test]
    fn a_press_stops_and_goes_on() {
        let mut jog = Jog::default();
        assert!(jog.key(Key::Left, Is::Goes) && jog.key(Key::Ok, Is::Goes) && jog.is_still());
        assert_eq!(jog.percent(), -50);
        assert!(jog.key(Key::Ok, Is::Paused));
        assert_eq!((jog.is_still(), jog.percent()), (false, -50));
    }

    #[test]
    fn at_the_ends_only_the_other_way() {
        let mut jog = Jog { step: -3, moved: -3 };
        assert!(!jog.key(Key::Left, Is::Start) && jog.key(Key::Right, Is::Start));
        assert_eq!(jog.percent(), 25);
        assert!(!jog.key(Key::Right, Is::End) && jog.key(Key::Ok, Is::End));
        assert_eq!(jog.percent(), -25);
    }
}
