//! 2.4 GHz during video: while a receiver has the radio or a DJI drone is linked, nothing of the Wi-Fi is on 5 GHz, where the
//! video is. Afterwards 5 GHz comes back, but not at once: between two flights are a few minutes. A lost drone changes nothing.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_receivers::{Dji, Radio, Receivers};

use crate::air::{is_near, this_start};
use crate::system::System;

/// For the status and the page.
pub const SAYS: &str = "2.4 GHz during video";

/// For the log.
pub fn log(low: bool) -> &'static str {
    if low {
        "video: the Wi-Fi goes to 2.4 GHz"
    } else {
        "no video any more: 5 GHz is allowed again"
    }
}

/// The same for the plugin and its link, also when the link starts again.
#[derive(Clone)]
pub struct Video {
    /// From the end of the video until 5 GHz comes back.
    calm: Duration,
    state: Arc<Mutex<State>>,
}

#[derive(Default)]
struct State {
    /// The user wants it.
    wanted: bool,
    low: bool,
    /// Since when nothing receives and no aircraft is near.
    over: Option<Instant>,
    /// A receiver was wanted at the last glance.
    asked: bool,
}

/// What there is at a look.
#[derive(Clone, Copy, Default)]
struct Air {
    video: bool,
    near: bool,
    /// A DJI drone, and nobody has answered for it.
    lost: bool,
}

impl State {
    fn judge(&mut self, air: Air, calm: Duration, now: Instant) -> bool {
        if air.video && self.wanted && !air.lost {
            (self.low, self.over) = (true, None);
        } else if air.video || air.near || air.lost {
            self.over = None;
        } else if self.low && now - *self.over.get_or_insert(now) >= calm {
            (self.low, self.over) = (false, None);
        }
        self.low
    }
}

impl Video {
    pub fn new(calm: Duration) -> Self {
        Video {
            calm,
            state: Arc::default(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Off: nothing moves. What has moved already comes back as always.
    pub fn want(&self, wanted: bool) {
        self.state().wanted = wanted;
    }

    /// As it was at the last look.
    pub fn is_low(&self) -> bool {
        self.state().low
    }

    /// Whether only 2.4 GHz may be used now.
    pub fn look(&self, s: &System) -> bool {
        let air = air(s);
        self.state().judge(air, self.calm, Instant::now())
    }

    /// True once: a receiver is asked for now, and was not before. Cheap: it is asked often, so that the Wi-Fi is off 5 GHz
    /// before the receiver receives.
    pub fn begins(&self, s: &System) -> bool {
        let asked = Receivers::is_wanted(s.home(), &this_start(&s.proc()));
        let mut state = self.state();
        let before = std::mem::replace(&mut state.asked, asked);
        asked && !before && state.wanted && !state.low
    }
}

/// Video: a receiver is wanted or has the radio, or a drone is linked. "Not known" does not count for DJI's link: then
/// nothing moves.
fn air(s: &System) -> Air {
    let (home, proc) = (s.home(), s.proc());
    let boot = this_start(&proc);
    let dji = Dji::said(home, &proc, &boot);
    let receives = || {
        let all = Receivers::installed(&s.root);
        all.any_armed(home, &boot) || all.radio(home, &boot) != Radio::Free
    };
    let linked = dji.as_ref().is_some_and(|d| d.linked == Some(1));
    Air {
        video: linked || Receivers::is_wanted(home, &boot) || receives(),
        near: is_near(home, &proc),
        lost: dji.is_some_and(|d| d.may_be_flying()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Air = Air {
        video: false,
        near: false,
        lost: false,
    };
    const NEAR: Air = Air { near: true, ..NONE };
    const VIDEO: Air = Air {
        video: true,
        ..NONE
    };
    const LOST: Air = Air { lost: true, ..NEAR };

    #[test]
    fn it_comes_back_only_after_some_calm() {
        let calm = Duration::from_secs(300);
        let begin = Instant::now();
        let mut state = State {
            wanted: true,
            ..State::default()
        };
        let mut at = |seconds, air| state.judge(air, calm, begin + Duration::from_secs(seconds));
        assert!(!at(0, NONE) && !at(1, NEAR), "only near");
        assert!(at(2, VIDEO) && at(3, NONE) && at(200, NONE));
        // the next flight: it counts from its end
        assert!(at(201, VIDEO) && at(400, NONE) && at(699, NONE));
        // lost: nothing moves, however long
        assert!(at(700, LOST) && at(5000, LOST));
        assert!(at(5001, NONE) && at(5300, NONE));
        assert!(!at(5301, NONE));
    }

    #[test]
    fn a_receiver_moves_nothing_while_a_drone_is_lost() {
        let now = Instant::now();
        let mut state = State {
            wanted: true,
            ..State::default()
        };
        let both = Air {
            video: true,
            ..LOST
        };
        assert!(!state.judge(both, Duration::ZERO, now));
        assert!(state.judge(VIDEO, Duration::ZERO, now), "found");
    }

    #[test]
    fn off_nothing_moves_there_and_it_still_comes_back() {
        let now = Instant::now();
        let mut state = State::default();
        assert!(!state.judge(VIDEO, Duration::ZERO, now));
        state.wanted = true;
        assert!(state.judge(VIDEO, Duration::ZERO, now));
        state.wanted = false;
        assert!(state.judge(VIDEO, Duration::ZERO, now));
        assert!(!state.judge(NONE, Duration::ZERO, now));
    }
}
