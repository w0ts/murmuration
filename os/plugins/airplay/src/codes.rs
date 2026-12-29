//! The code that the goggles show and the phone's user types. One code is good for one try: after a wrong one there is a new
//! one, and a wait that grows.

use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::random;
use crate::turns::Turns;

/// What phones use when no code is asked for. Not a secret.
pub const NO_CODE: &str = "3939";
const LASTS: Duration = Duration::from_secs(120);
const WAIT_MAX: u32 = 60;

pub struct Codes {
    /// For whoever tries one, also when it is no secret.
    pub turns: Arc<Turns>,
    ask: bool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    current: Option<Current>,
    wrong: u32,
    not_before: Option<Instant>,
}

#[derive(Clone)]
struct Current {
    code: String,
    since: Instant,
    number: u64,
}

/// A code that somebody tries.
pub struct Try {
    pub code: String,
    /// `None`: it is [`NO_CODE`].
    number: Option<u64>,
}

impl Codes {
    pub fn new(ask: bool) -> Self {
        Codes {
            turns: Arc::default(),
            ask,
            state: Mutex::default(),
        }
    }

    pub fn asks(&self) -> bool {
        self.ask
    }

    /// `None`: there were wrong ones, it has to wait.
    pub fn begin(&self) -> io::Result<Option<Try>> {
        if !self.asks() {
            return Ok(Some(Try {
                code: NO_CODE.into(),
                number: None,
            }));
        }
        let mut state = self.state();
        let now = Instant::now();
        if state.not_before.is_some_and(|t| now < t) {
            return Ok(None);
        }
        let current = match &state.current {
            Some(current) if now < current.since + LASTS => current.clone(),
            old => Current {
                code: random::code()?,
                since: now,
                number: old.as_ref().map_or(0, |c| c.number) + 1,
            },
        };
        state.current = Some(current.clone());
        Ok(Some(Try {
            code: current.code,
            number: Some(current.number),
        }))
    }

    /// Uses the code up. `false`: another phone did that already, or no code is good any more.
    pub fn end(&self, tried: &Try, right: bool) -> bool {
        let Some(number) = tried.number else {
            return right;
        };
        let mut state = self.state();
        let Some(current) = state.current.as_mut().filter(|c| c.number == number) else {
            return false;
        };
        let now = Instant::now();
        if now >= current.since + LASTS {
            return false;
        }
        // it stays there for its number, but is over
        current.since = now.checked_sub(LASTS).unwrap_or(current.since);
        if right {
            state.wrong = 0;
            return true;
        }
        state.wrong = state.wrong.saturating_add(1);
        let wait = 1u32
            .checked_shl(state.wrong)
            .unwrap_or(WAIT_MAX)
            .min(WAIT_MAX);
        state.not_before = Some(now + Duration::from_secs(wait.into()));
        false
    }

    /// For the goggles' display.
    pub fn shown(&self) -> Option<String> {
        let state = self.state();
        let current = state.current.as_ref()?;
        (self.asks() && Instant::now() < current.since + LASTS).then(|| current.code.clone())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_good_for_one_try() {
        let codes = Codes::new(true);
        assert_eq!(codes.shown(), None);
        let (first, second) = (
            codes.begin().unwrap().unwrap(),
            codes.begin().unwrap().unwrap(),
        );
        assert_eq!(codes.shown(), Some(first.code.clone()));
        assert_eq!(first.code, second.code);
        assert!(!codes.end(&first, false));
        assert!(!codes.end(&second, true), "a second try with the same code");
        assert_eq!(codes.shown(), None);
        assert!(codes.begin().unwrap().is_none(), "it has to wait");
    }

    #[test]
    fn the_right_one_needs_no_wait() {
        let codes = Codes::new(true);
        let one = codes.begin().unwrap().unwrap();
        assert!(codes.end(&one, true));
        assert!(!codes.end(&one, true));
        assert!(codes.begin().unwrap().is_some());
    }

    #[test]
    fn without_a_code_nothing_is_shown() {
        let codes = Codes::new(false);
        let one = codes.begin().unwrap().unwrap();
        assert_eq!((one.code.as_str(), codes.shown()), (NO_CODE, None));
        assert!(codes.end(&one, true));
    }
}
