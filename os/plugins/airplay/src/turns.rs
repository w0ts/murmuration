//! The first step of a pairing costs much computing, and any stranger can ask for it: one pairing at a time, and a pause between
//! two first steps.

use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_millis(500);
/// A device that asks more often than it gets answers is told to wait instead.
const LONGEST_WAIT: Duration = Duration::from_secs(2);
/// After that another device may begin too: one that goes silent keeps nobody out.
const LASTS: Duration = Duration::from_secs(30);

#[derive(Default)]
pub struct Turns(Mutex<State>);

#[derive(Default)]
struct State {
    /// Whose turn it is, and until when.
    now: Option<(u64, IpAddr, Instant)>,
    count: u64,
    /// The next first step.
    next: Option<Instant>,
}

/// One pairing, until this is dropped.
pub struct Turn {
    turns: Arc<Turns>,
    number: u64,
}

impl Turns {
    /// `None`: another device is pairing, or this one asks too fast. It may take a moment.
    pub fn take(self: &Arc<Self>, from: IpAddr) -> Option<Turn> {
        let now = Instant::now();
        let mut state = self.state();
        // a device that comes again has given its last try up
        if state
            .now
            .is_some_and(|(_, who, until)| who != from && now < until)
        {
            return None;
        }
        let begin = state.next.map_or(now, |next| next.max(now));
        if begin - now > LONGEST_WAIT {
            return None;
        }
        state.next = Some(begin + PAUSE);
        state.count += 1;
        let number = state.count;
        state.now = Some((number, from, begin + LASTS));
        drop(state);
        thread::sleep(begin - now);
        Some(Turn {
            turns: self.clone(),
            number,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut state = self.turns.state();
        if state.now.is_some_and(|(number, ..)| number == self.number) {
            state.now = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1));
    const TWO: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 2));

    #[test]
    fn one_at_a_time_with_a_pause() {
        let turns = Arc::new(Turns::default());
        let begun = Instant::now();
        let first = turns.take(ONE).unwrap();
        assert!(begun.elapsed() < PAUSE);
        assert!(turns.take(TWO).is_none());
        drop(first);
        let second = turns.take(TWO).unwrap();
        assert!(begun.elapsed() >= PAUSE);
        // the same device again: the old turn's end does not end the new one
        let third = turns.take(TWO).unwrap();
        drop(second);
        assert!(turns.take(ONE).is_none());
        drop(third);
        assert!(turns.take(ONE).is_some());
    }

    #[test]
    fn many_at_once_do_not_line_up_for_ever() {
        let turns = Arc::new(Turns::default());
        let begun = Instant::now();
        let all: Vec<_> = (0..20)
            .map(|_| {
                let turns = turns.clone();
                thread::spawn(move || turns.take(ONE).is_some())
            })
            .collect();
        let taken = all.into_iter().map(|t| t.join().unwrap());
        assert!(taken.filter(|t| *t).count() <= 5);
        assert!(begun.elapsed() < LONGEST_WAIT + PAUSE);
    }
}
