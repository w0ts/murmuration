//! Looks that take their time, such as one at the files of all processes or a question to another program, never run in a thread that
//! has video on its way: they run here, in one of their own, and that one only reads the last answer. An answer that is too old is none.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// So long the first answer is waited for: nobody watches yet.
const FIRST: Duration = Duration::from_secs(1);
/// An answer counts for so many times the time from one look to the next, and at least for [`SHORTEST`]. See also [`Kept::slow`].
const COUNTS: u32 = 3;
const SHORTEST: Duration = Duration::from_secs(1);

struct State<T> {
    /// When this look began.
    last: Option<(Instant, T)>,
    every: Duration,
    /// So long it counts at least.
    shortest: Duration,
    /// Somebody needs one that begins after this.
    asked: Option<Instant>,
    over: bool,
}

struct Shared<T> {
    state: Mutex<State<T>>,
    wake: Condvar,
}

impl<T> Shared<T> {
    fn state(&self) -> MutexGuard<'_, State<T>> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// False: it is over.
    fn rests(&self) -> bool {
        let mut state = self.state();
        loop {
            if state.over {
                return false;
            }
            let Some(at) = state.last.as_ref().map(|(at, _)| *at) else {
                return true;
            };
            let due = (at + state.every).saturating_duration_since(Instant::now());
            if due.is_zero() || state.asked.is_some_and(|asked| asked >= at) {
                return true;
            }
            state = self
                .wake
                .wait_timeout(state, due)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// It looks again and again until this is dropped.
pub struct Kept<T> {
    shared: Arc<Shared<T>>,
}

impl<T: Clone + Send + 'static> Kept<T> {
    /// `every`: from the beginning of one look to the next. `nice`: how much it steps back for other programs. `told`: after each
    /// answer.
    pub fn start(
        every: Duration,
        nice: i32,
        mut look: impl FnMut() -> T + Send + 'static,
        told: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                last: None,
                every,
                shortest: SHORTEST,
                asked: None,
                over: false,
            }),
            wake: Condvar::new(),
        });
        let ours = shared.clone();
        std::thread::Builder::new().spawn(move || {
            step_back(nice);
            while ours.rests() {
                let begun = Instant::now();
                let answer = look();
                ours.state().last = Some((begun, answer));
                ours.wake.notify_all();
                told();
            }
        })?;
        let this = Kept { shared };
        this.first();
        Ok(this)
    }

    fn first(&self) {
        let is_open = |state: &mut State<T>| state.last.is_none();
        let waited = self
            .shared
            .wake
            .wait_timeout_while(self.shared.state(), FIRST, is_open);
        drop(waited.unwrap_or_else(PoisonError::into_inner));
    }

    /// `None`: there is none, or it is too old. Nothing may be allowed then.
    pub fn now(&self) -> Option<T> {
        self.last().map(|(_, answer)| answer)
    }

    /// With when its look began.
    pub fn last(&self) -> Option<(Instant, T)> {
        let state = self.shared.state();
        let counts = (state.every * COUNTS).max(state.shortest);
        state.last.clone().filter(|(at, _)| at.elapsed() <= counts)
    }

    /// The one of a look that began at `asked` or later, however long that took.
    pub fn since(&self, asked: Instant) -> Option<T> {
        let state = self.shared.state();
        let last = state.last.as_ref().filter(|(at, _)| *at >= asked);
        last.map(|(_, answer)| answer.clone())
    }

    /// For looks that take long themselves: an answer counts at least for so long.
    pub fn slow(self, shortest: Duration) -> Self {
        self.shared.state().shortest = shortest;
        self
    }

    /// However old it is: only to tell the user, never to allow something.
    pub fn latest(&self) -> Option<T> {
        self.shared.state().last.as_ref().map(|(_, a)| a.clone())
    }

    /// The next look begins at once, or right after the one that runs.
    pub fn ask(&self) {
        self.shared.state().asked = Some(Instant::now());
        self.shared.wake.notify_all();
    }

    pub fn every(&self, every: Duration) {
        let mut state = self.shared.state();
        if state.every != every {
            state.every = every;
            self.shared.wake.notify_all();
        }
    }
}

/// In Linux this counts for the thread alone.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn step_back(nice: i32) {
    if let Err(e) = rustix::process::nice(nice) {
        eprintln!("a look has more right to the processor than it should: {e}");
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn step_back(_: i32) {}

/// One that hangs is not waited for.
impl<T> Drop for Kept<T> {
    fn drop(&mut self) {
        self.shared.state().over = true;
        self.shared.wake.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread::sleep;

    const MS: Duration = Duration::from_millis(1);

    #[test]
    fn a_slow_look_holds_up_nobody_and_an_old_answer_is_none() {
        let slow = Arc::new(AtomicU64::new(0));
        let wait = slow.clone();
        let look = move || sleep(Duration::from_millis(wait.load(Ordering::Relaxed)));
        let kept = Kept::start(MS * 10, 0, look, || {}).unwrap();
        assert!(kept.now().is_some(), "the first one is waited for");
        slow.store(1600, Ordering::Relaxed);
        sleep(MS * 50);
        let begun = Instant::now();
        assert!(kept.now().is_some() && begun.elapsed() < MS * 100);
        sleep(MS * 1200);
        assert_eq!(kept.now(), None);
        assert!(kept.latest().is_some());
        slow.store(0, Ordering::Relaxed);
        sleep(MS * 900);
        assert!(kept.now().is_some());
    }

    #[test]
    fn who_asks_gets_one_that_began_later() {
        let kept = Kept::start(MS * 60_000, 0, || (), || {}).unwrap();
        let asked = Instant::now();
        assert!(kept.last().unwrap().0 < asked);
        kept.ask();
        let end = asked + Duration::from_secs(5);
        while kept.last().unwrap().0 < asked && Instant::now() < end {
            sleep(MS);
        }
        assert!(kept.last().unwrap().0 >= asked);
    }
}
