//! Whether the computer on the cable comes back after USB was changed.

use std::path::Path;
use std::time::{Duration, Instant};

use crate::gadget::{Gadget, Seen};

/// The keeper needs less, also when it takes USB three times.
const PATIENCE: Duration = Duration::from_secs(75);

/// A computer that did not set USB up any more. Until it does, or its cable is pulled.
#[derive(Default)]
pub struct Lost {
    /// The goggles saw it all the same: then they see too when it goes.
    was_seen: bool,
}

impl Lost {
    pub fn is_over(&mut self, seen: Seen) -> bool {
        match seen {
            Seen::Ready => true,
            Seen::Asked | Seen::Asleep => {
                self.was_seen = true;
                false
            }
            Seen::Nobody => self.was_seen,
        }
    }
}

/// After the end of [`crate::UsbNet`] a script looks after USB (`keeper.rs`). It cannot say how that ended: this can.
pub struct Back {
    gadget: Gadget,
    begun: Instant,
    lost: Option<Lost>,
    is_done: bool,
}

impl Back {
    pub(crate) fn new(root: &Path) -> Self {
        Back {
            gadget: Gadget::new(root),
            begun: Instant::now(),
            lost: None,
            is_done: false,
        }
    }

    /// Once: whether the computer is there again. After `false` once more when that is over.
    pub fn look(&mut self) -> Option<bool> {
        let (seen, waited) = (self.gadget.seen(), self.begun.elapsed());
        self.at(seen, waited)
    }

    fn at(&mut self, seen: Seen, waited: Duration) -> Option<bool> {
        if self.is_done {
            return None;
        }
        self.is_done = match &mut self.lost {
            Some(lost) => lost.is_over(seen),
            None => seen == Seen::Ready,
        };
        if self.is_done {
            return Some(true);
        }
        if self.lost.is_none() && waited >= PATIENCE {
            self.lost = Some(Lost::default());
            return Some(false);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One look a second.
    fn says(all: &[(Seen, u64)]) -> Vec<(u64, bool)> {
        let mut back = Back::new(Path::new("/nowhere"));
        let seconds = all.iter().flat_map(|(seen, n)| (0..*n).map(move |_| *seen));
        (0..)
            .zip(seconds)
            .filter_map(|(at, seen)| Some((at, back.at(seen, Duration::from_secs(at))?)))
            .collect()
    }

    #[test]
    fn it_says_once_how_it_ended() {
        let all = [(Seen::Nobody, 1), (Seen::Asked, 2), (Seen::Ready, 100)];
        assert_eq!(says(&all), [(3, true)]);
        let all = [(Seen::Asked, 200), (Seen::Ready, 100)];
        assert_eq!(says(&all), [(75, false), (200, true)]);
        // the cable is pulled: nobody waits for it any more
        let all = [(Seen::Asked, 200), (Seen::Nobody, 100)];
        assert_eq!(says(&all), [(75, false), (200, true)]);
        // the goggles did not see it at all
        let all = [(Seen::Nobody, 300), (Seen::Ready, 1)];
        assert_eq!(says(&all), [(75, false), (300, true)]);
    }
}
