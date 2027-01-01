//! 2.4 GHz during video: while a receiver has the radio or a DJI drone is linked, nothing of the Wi-Fi is on 5 GHz, where the
//! video is. Afterwards 5 GHz comes back, but not at once: another channel or receiver, or a new battery, is no reason to change twice.
//! A lost drone by itself changes nothing: neither to 2.4 GHz nor back.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_receivers::{Dji, Radio, Receivers};

use crate::air::{self, is_near, this_start};
use crate::system::System;

/// For the status.
pub const SAYS: &str = "2.4 GHz during video";

/// For the log.
pub fn log(low: bool) -> &'static str {
    if low {
        "video, or an aircraft may be near: the Wi-Fi goes to 2.4 GHz"
    } else {
        "no video and no aircraft any more: 5 GHz is allowed again"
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
        if air.video {
            (self.low, self.over) = (true, None);
        } else if air.near || air.lost {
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

    /// Without a video: an aircraft may be near, and nothing is connected on 5 GHz that could stay. It comes back in the same way.
    pub fn leave_5(&self) {
        let mut state = self.state();
        (state.low, state.over) = (true, None);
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
        asked && !before && !state.low
    }
}

/// Why something that could disturb a video or a drone has to wait.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Busy {
    /// A receiver is wanted or has the radio, or DJI's link has a drone, or lost one.
    Active,
    /// Nobody knows what DJI's link has.
    Unknown,
}

/// At this moment, without the calm after a video. `None`: surely nothing.
pub fn busy(s: &System) -> Option<Busy> {
    match air::is_clear(s.home(), &s.proc()) {
        _ if air(s).video => Some(Busy::Active),
        Some(true) => None,
        Some(false) => Some(Busy::Active),
        None => Some(Busy::Unknown),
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
        let mut state = State::default();
        let mut at = |seconds, air| state.judge(air, calm, begin + Duration::from_secs(seconds));
        assert!(!at(0, NONE) && !at(1, NEAR), "only near");
        assert!(at(2, VIDEO) && at(3, NONE) && at(200, NONE));
        // the next flight: it counts from its end
        assert!(at(201, VIDEO) && at(400, NONE) && at(699, NONE));
        // lost: nothing moves, however long
        assert!(at(700, LOST) && at(4000, LOST));
        // nor with a receiver beside it
        let both = Air {
            video: true,
            ..LOST
        };
        assert!(at(4001, both) && at(5000, LOST));
        assert!(at(5001, NONE) && at(5300, NONE));
        assert!(!at(5301, NONE));
    }

    #[test]
    fn a_receiver_moves_it_also_while_a_drone_is_lost() {
        let now = Instant::now();
        let mut state = State::default();
        let both = Air {
            video: true,
            ..LOST
        };
        assert!(!state.judge(LOST, Duration::ZERO, now), "a lost one alone");
        assert!(state.judge(both, Duration::ZERO, now));
        assert!(state.judge(LOST, Duration::ZERO, now), "nor back");
        assert!(
            !state.judge(NONE, Duration::ZERO, now),
            "found, or given up"
        );
    }

    #[test]
    fn without_a_video_it_comes_back_after_the_same_calm() {
        let calm = Duration::from_secs(60);
        let begin = Instant::now();
        let video = Video::new(calm);
        video.leave_5();
        let at = |s, air| {
            video
                .state()
                .judge(air, calm, begin + Duration::from_secs(s))
        };
        assert!(at(0, NEAR) && at(500, NEAR) && at(501, NONE) && at(560, NONE));
        assert!(!at(561, NONE));
    }
}
