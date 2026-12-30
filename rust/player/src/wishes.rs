//! What Home writes to the player: a line for each wish (home-pages, player.rs).

use crate::text::number;

/// A longer line is cut off
const LINE: usize = 63;
const FASTEST: i64 = 400;

/// Of several only the newest counts. None: not asked for
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    pub go: Option<bool>,
    /// ms
    pub seek: Option<i64>,
    /// Less than 0: backwards
    pub percent: Option<i64>,
    /// There was one
    pub any: bool,
}

pub fn speed(text: &[u8]) -> Option<i64> {
    Some(number(text)).filter(|n| *n != 0 && (-FASTEST..=FASTEST).contains(n))
}

impl Wishes {
    fn add(&mut self, line: &[u8]) {
        if line == b"pause" {
            self.go = Some(false);
        } else if line == b"go" {
            self.go = Some(true);
        } else if let Some(ms) = line.strip_prefix(b"seek ") {
            // before the start: none, but it is answered
            self.seek = Some(number(ms)).filter(|ms| *ms >= 0);
        } else if let Some(percent) = line.strip_prefix(b"speed ").and_then(speed) {
            self.percent = Some(percent);
        } else {
            return;
        }
        self.any = true;
    }
}

/// The lines, as they come in pieces
#[derive(Debug, Default)]
pub struct Reader {
    line: Vec<u8>,
}

impl Reader {
    pub fn take(&mut self, bytes: &[u8], wishes: &mut Wishes) {
        for b in bytes {
            if *b == b'\n' {
                wishes.add(&self.line);
                self.line.clear();
            } else if self.line.len() < LINE {
                self.line.push(*b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_counts() {
        let mut r = Reader::default();
        let mut of = |text: &str| {
            let mut w = Wishes::default();
            r.take(text.as_bytes(), &mut w);
            (w.go, w.seek, w.percent, w.any)
        };
        assert_eq!(of("pause\nseek 30"), (Some(false), None, None, true));
        assert_eq!(of("00\ngo\nseek 5\n"), (Some(true), Some(5), None, true));
        assert_eq!(of("speed 25\nspeed -400\nspeed 0\nspeed 401\nspeed\nspeed x\n"), (None, None, Some(-400), true));
        assert_eq!(of("seek -5\n"), (None, None, None, true));
        assert_eq!(of("\nPAUSE\npause \ngo on\n"), (None, None, None, false));
        assert_eq!(of(&format!("{}go\ngo\n", "x".repeat(9999))), (Some(true), None, None, true));
    }
}
