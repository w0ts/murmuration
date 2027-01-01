//! Why there is no video of the front cameras although they are open and somebody watches. Home hears it by a row and closes them, so that
//! DJI's video is there again (`rust/app/src/room.rs`). It stays until nobody watches: else they would open and close all the time.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_panel::whole::is_camera_alone;

/// Nothing is said of the cause: the program is not there, or no picture comes.
pub const NONE: &str = "No front camera video";
/// The words of the feed's program (not in this source). All others pass by themselves, for then Home closes the cameras anyway: a receiver, a drone.
const KNOWN: [&str; 4] = [
    "Paused: memory is low",
    "Paused: high temperature",
    "Encoder stopped: restart the goggles",
    "Encoder stopped",
];
/// They are still open: the wearer wants it so, or it is DJI's own camera view. Then whoever watches is told instead of seeing a picture
/// that stands still, and somebody new is let in after the second.
const CLOSES: Duration = Duration::from_secs(6);
const RESTS: Duration = Duration::from_secs(60);

#[derive(Default)]
struct State {
    why: Option<&'static str>,
    /// The cameras are open, and it has been so since then.
    since: Option<Instant>,
}

#[derive(Default)]
pub struct Lack(Mutex<State>);

/// `None`: it passes by itself.
pub fn known(why: &str) -> Option<&'static str> {
    KNOWN.into_iter().find(|one| *one == why)
}

impl Lack {
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn fails(&self, why: &'static str, now: Instant) {
        let mut state = self.state();
        // the first cause counts more than that nothing comes any more
        if why != NONE || state.why.is_none() {
            state.why = Some(why);
        }
        state.since.get_or_insert(now);
    }

    /// Said again and again. As long as nobody may watch, it is not over ([`Lack::refuses`]).
    pub fn nobody_watches(&self) {
        let mut state = self.state();
        if state.since.is_none() {
            state.why = None;
        }
    }

    /// Its pictures come.
    pub fn is_over(&self) {
        *self.state() = State::default();
    }

    /// The cameras are closed, or DJI's video is there beside them.
    pub fn has_video(&self) {
        self.state().since = None;
    }

    pub fn why(&self) -> Option<&'static str> {
        self.state().why
    }

    /// Why nobody may watch now. `root`: `/` of the goggles.
    pub fn refuses(&self, root: &Path, now: Instant) -> Option<&'static str> {
        let since = self.state().since?;
        let long = now.saturating_duration_since(since);
        if long < CLOSES {
            return None;
        }
        // nobody reads meanwhile who would see it
        if long >= RESTS || is_camera_alone(root) == Some(false) {
            self.is_over();
            return None;
        }
        self.why()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Goggles;

    #[test]
    fn it_refuses_only_when_the_cameras_do_not_close() {
        let g = Goggles::new("lack");
        let list = |text: &str| g.write("proc/display/plane", text);
        list(include_str!("../../panel/testdata/camera-open.txt"));
        let (lack, now) = (Lack::default(), Instant::now());
        let low = known("Paused: memory is low").unwrap();
        let after = |s| lack.refuses(g.root(), now + Duration::from_secs(s));
        assert_eq!((lack.why(), after(100)), (None, None));
        lack.fails(low, now);
        lack.fails(NONE, now + Duration::from_secs(3));
        assert_eq!(
            (lack.why(), after(5), after(7)),
            (Some(low), None, Some(low))
        );
        // Home has closed them: the row stays, and the video goes on
        lack.has_video();
        assert_eq!((lack.why(), after(7)), (Some(low), None));
        lack.nobody_watches();
        assert_eq!(lack.why(), None);
        lack.fails(low, now);
        lack.nobody_watches();
        assert_eq!((after(7), after(61), lack.why()), (Some(low), None, None));
        lack.fails(low, now);
        list(include_str!("../../panel/testdata/camera-shut.txt"));
        assert_eq!((after(7), lack.why()), (None, None));
        assert_eq!(known("Receiver is starting"), None);
    }
}
