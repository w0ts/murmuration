//! Where the page leaves an order for the thread that talks to the flight controller. There is one at a time: the page takes no
//! press until the last one is done.

use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum Next<T> {
    Order(T),
    /// None came in this time.
    Nothing,
    /// No more will come.
    End,
}

struct State<T> {
    order: Option<T>,
    ended: bool,
}

pub struct Inbox<T> {
    state: Mutex<State<T>>,
    ring: Condvar,
}

impl<T> Inbox<T> {
    pub fn new() -> Self {
        let state = State {
            order: None,
            ended: false,
        };
        Inbox {
            state: Mutex::new(state),
            ring: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `false`: the last one still waits, and this one is not taken.
    pub fn put(&self, order: T) -> bool {
        let mut state = self.lock();
        let is_free = state.order.is_none() && !state.ended;
        if is_free {
            state.order = Some(order);
            self.ring.notify_one();
        }
        is_free
    }

    /// An order that is there already is still followed.
    pub fn end(&self) {
        self.lock().ended = true;
        self.ring.notify_one();
    }

    /// Whoever is in the middle of something long looks here.
    pub fn is_ended(&self) -> bool {
        self.lock().ended
    }

    pub fn next(&self, patience: Duration) -> Next<T> {
        let is_quiet = |s: &mut State<T>| s.order.is_none() && !s.ended;
        let waited = self
            .ring
            .wait_timeout_while(self.lock(), patience, is_quiet);
        let (mut state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        match state.order.take() {
            Some(order) => Next::Order(order),
            None if state.ended => Next::End,
            None => Next::Nothing,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use super::*;

    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn one_at_a_time_and_the_last_one_before_the_end() {
        let inbox = Inbox::new();
        assert_eq!(inbox.next(Duration::ZERO), Next::Nothing);
        assert!(inbox.put(1));
        assert!(!inbox.put(2), "the first one still waits");
        inbox.end();
        assert_eq!(inbox.next(LONG), Next::Order(1));
        assert_eq!(inbox.next(LONG), Next::End);
        assert!(!inbox.put(3));
    }

    #[test]
    fn who_waits_is_woken() {
        let inbox = Arc::new(Inbox::new());
        let start = Instant::now();
        for ends in [false, true] {
            let other = inbox.clone();
            let waits = std::thread::spawn(move || other.next(LONG));
            std::thread::sleep(Duration::from_millis(50));
            let want = if ends {
                inbox.end();
                Next::End
            } else {
                assert!(inbox.put(7));
                Next::Order(7)
            };
            assert_eq!(waits.join().unwrap(), want);
        }
        assert!(start.elapsed() < LONG / 2);
    }
}
