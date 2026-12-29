//! How long after it was drawn one of Home's pages is in DJI's video. Nobody says so: neither the video nor its pictures have a time or a
//! number of what was drawn. But a new page makes one picture far larger than those around it, and that one is waited for. As long as it
//! was not seen often enough, the time is a long one. What comes after it, on the way to the browser and in its player, needs no
//! guess: the page's number goes there between the pictures.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// It is taken for so long while it is not known, and never for longer. Also how long the large picture is waited for.
pub const MOST: Duration = Duration::from_millis(1000);
/// More than the longest of those that were measured.
const MARGIN: Duration = Duration::from_millis(150);
const ENOUGH: usize = 3;
const KEEPS: usize = 8;

#[derive(Default)]
pub struct Delay {
    measured: VecDeque<Duration>,
    turned: Option<Instant>,
    is_open: bool,
}

impl Delay {
    pub fn long(&self) -> Duration {
        let longest = self.measured.iter().max();
        let known = longest.filter(|_| self.measured.len() >= ENOUGH);
        known.map_or(MOST, |longest| (*longest + MARGIN).min(MOST))
    }

    /// `turned`: when the last page came. `large`: when the large picture came after it. True: it has measured.
    pub fn look(
        &mut self,
        turned: Option<Instant>,
        now: Instant,
        large: impl FnOnce(Instant) -> Option<Instant>,
    ) -> bool {
        if turned != self.turned {
            // one that was gone again before its time measures nothing
            (self.turned, self.is_open) = (turned, turned.is_some());
        }
        let is_over = |at: &Instant| now.saturating_duration_since(*at) >= MOST;
        let Some(at) = self.turned.filter(is_over).filter(|_| self.is_open) else {
            return false;
        };
        self.is_open = false;
        let Some(came) = large(at) else {
            return false;
        };
        self.measured.push_back(came.saturating_duration_since(at));
        if self.measured.len() > KEEPS {
            self.measured.pop_front();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn the_longest_that_was_seen_counts() {
        let (mut delay, start) = (Delay::default(), Instant::now());
        let mut page = |n: u64, came: Option<u64>| {
            let at = start + ms(n * 2000);
            let large = |from| came.map(|came| from + ms(came));
            assert!(!delay.look(Some(at), at + ms(999), |_| unreachable!()));
            assert_eq!(delay.look(Some(at), at + ms(1000), large), came.is_some());
            assert!(!delay.look(Some(at), at + ms(1020), |_| unreachable!()));
            delay.long()
        };
        assert_eq!((page(1, Some(200)), page(2, None)), (MOST, MOST));
        assert_eq!((page(3, Some(310)), page(4, Some(180))), (MOST, ms(460)));
        assert_eq!(page(5, Some(950)), MOST);
        // the long one is forgotten after the eighth
        let last = (6..14).map(|n| page(n, Some(200))).last();
        assert_eq!(last, Some(ms(350)));
    }

    #[test]
    fn a_page_that_was_gone_at_once_measures_nothing() {
        let (mut delay, start) = (Delay::default(), Instant::now());
        assert!(!delay.look(Some(start), start, |_| unreachable!()));
        let next = start + ms(500);
        assert!(!delay.look(Some(next), start + ms(1100), |_| unreachable!()));
        assert!(!delay.look(None, start + ms(1600), |_| unreachable!()));
    }
}
