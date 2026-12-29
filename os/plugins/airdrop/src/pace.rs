//! While a receiver runs, the recordings go out no faster than a browser needs to play one: the receiver's picture comes first.

use std::time::{Duration, Instant};

/// Enough for 40 Mbit/s; the goggles' own recordings have up to 34.
pub const PER_SECOND: u32 = 5_000_000;
/// At most so much at once, after a time in which nobody took anything.
const AT_ONCE: f64 = 256.0 * 1024.0;

pub struct Pace {
    slow: bool,
    left: f64,
    at: Instant,
}

impl Pace {
    pub fn new(now: Instant) -> Self {
        Pace {
            slow: false,
            left: AT_ONCE,
            at: now,
        }
    }

    pub fn slowly(&mut self, slow: bool) {
        self.slow = slow;
    }

    /// How long nothing may be sent. `None`: go on.
    pub fn waits(&mut self, now: Instant) -> Option<Duration> {
        let more = now.duration_since(self.at).as_secs_f64() * f64::from(PER_SECOND);
        (self.left, self.at) = ((self.left + more).min(AT_ONCE), now);
        let is_early = self.slow && self.left <= 0.0;
        // a little more than none, else it is asked again at once
        is_early.then(|| Duration::from_secs_f64((1.0 - self.left) / f64::from(PER_SECOND)))
    }

    pub fn sent(&mut self, bytes: usize) {
        if self.slow {
            self.left -= bytes as f64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bytes in ten seconds, a piece whenever it may be
    fn in_ten(slow: bool) -> usize {
        const PIECE: usize = 128 * 1024;
        let start = Instant::now();
        let mut pace = Pace::new(start);
        pace.slowly(slow);
        let (mut now, mut sum) = (start, 0);
        while now < start + Duration::from_secs(10) {
            match pace.waits(now) {
                Some(wait) => now += wait,
                None => {
                    pace.sent(PIECE);
                    sum += PIECE;
                    now += Duration::from_millis(1);
                }
            }
        }
        sum
    }

    #[test]
    fn a_receiver_comes_first() {
        let slow = in_ten(true);
        assert!((50_000_000..50_600_000).contains(&slow), "{slow}");
        assert!(in_ten(false) > 1_000_000_000);
    }
}
