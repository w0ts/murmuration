//! The goggles' own picture: the H.264 stream that DJI makes for its phone app, as in Screen mirroring to PC.
//! When the TV or the network is behind, everything that waits is thrown away, and it goes on at the next key picture.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Kind, Receive, What};

pub const CHANNEL: Channel = Channel {
    name: c"zv900_app_liveview_chn",
    id: 1,
    kind: Kind::Encoded,
};

/// Half a second.
const UNITS_MAX: usize = 30;
/// Made for this TV: more would only be older.
const UNITS_WAITING: usize = 2;
/// Then the TV has a problem, and it goes on as with the goggles' pictures.
const WAITS: Duration = Duration::from_millis(200);
const UNIT_MAX: u32 = 4 << 20;
/// The parameters of a key picture, and how far behind it they lie.
const EXTRA_MAX: u32 = 256;
const SPS: u8 = 7;

/// One picture.
pub struct Unit {
    pub data: Vec<u8>,
    pub at: Instant,
    /// The TV can start with it.
    pub key: bool,
}

pub enum Next {
    Unit(Unit),
    Nothing,
    Died,
}

pub struct Source {
    waits: bool,
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    queue: VecDeque<Unit>,
    needs_key: bool,
    died: bool,
}

impl Source {
    /// `waits`: whoever brings a picture waits until the TV has taken those before, so that it can leave some out in time.
    /// Not for DJI's: they are made for others too.
    pub fn new(waits: bool) -> Self {
        Source {
            waits,
            state: Mutex::new(State {
                queue: VecDeque::new(),
                needs_key: true,
                died: false,
            }),
            changed: Condvar::new(),
        }
    }

    pub fn next(&self, longest: Duration) -> Next {
        let idle = |s: &mut State| s.queue.is_empty() && !s.died;
        let waited = self.changed.wait_timeout_while(self.state(), longest, idle);
        let mut state = waited.unwrap_or_else(PoisonError::into_inner).0;
        match state.queue.pop_front() {
            Some(unit) => {
                self.changed.notify_all();
                Next::Unit(unit)
            }
            None if state.died => Next::Died,
            None => Next::Nothing,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn start_over(&mut self) {
        self.queue.clear();
        self.needs_key = true;
    }

    fn add(&mut self, unit: Unit) {
        if self.queue.len() == UNITS_MAX {
            self.start_over();
        }
        if unit.key || !self.needs_key {
            self.needs_key = false;
            self.queue.push_back(unit);
        }
    }
}

impl Receive for Source {
    fn came(&self, buffer: &dyn Buffer) {
        let unit = copy(buffer);
        let mut state = self.state();
        match unit {
            Some(unit) => state.add(unit),
            None => state.needs_key = true,
        }
        self.changed.notify_all();
        if self.waits {
            let is_full = |s: &mut State| s.queue.len() >= UNITS_WAITING;
            drop(self.changed.wait_timeout_while(state, WAITS, is_full));
        }
    }

    fn died(&self) {
        self.state().died = true;
        self.changed.notify_all();
    }
}

/// With its parameters in front. `None`: it is lost.
fn copy(buffer: &dyn Buffer) -> Option<Unit> {
    let What::Encoded {
        len,
        extra_at,
        extra_len,
    } = buffer.what()
    else {
        return None;
    };
    if len == 0 || len > UNIT_MAX {
        return None;
    }
    let gap = extra_at.checked_sub(len);
    let near = extra_len <= EXTRA_MAX && gap.is_some_and(|gap| gap <= EXTRA_MAX);
    let extra = if near { extra_len as usize } else { 0 };
    let mut data = vec![0; extra + len as usize];
    let mut whole = false;
    buffer.open(&mut |memory| {
        let (front, rest) = data.split_at_mut(extra);
        whole = memory.read(extra_at as usize, front) && memory.read(0, rest);
    });
    let key = extra > 4 && data[4] & 31 == SPS;
    whole.then(|| Unit {
        data,
        at: Instant::now(),
        key,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tv::testing::Frame;

    fn next(source: &Source) -> Option<Vec<u8>> {
        match source.next(Duration::ZERO) {
            Next::Unit(unit) => Some(unit.data),
            _ => None,
        }
    }

    #[test]
    fn it_starts_with_a_key_picture_and_its_parameters() {
        let source = Source::new(false);
        source.came(&Frame::new(b"early", b""));
        source.came(&Frame::new(b"key", b"\0\0\0\x01\x67"));
        source.came(&Frame::new(b"next", b""));
        assert_eq!(next(&source).unwrap(), b"\0\0\0\x01\x67key");
        assert_eq!(next(&source).unwrap(), b"next");
        assert!(next(&source).is_none());
    }

    #[test]
    fn a_tv_that_is_behind_goes_on_at_the_next_key_picture() {
        let source = Source::new(false);
        source.came(&Frame::new(b"key", b"\0\0\0\x01\x67"));
        for _ in 0..UNITS_MAX {
            source.came(&Frame::new(b"next", b""));
        }
        assert!(next(&source).is_none());
        source.came(&Frame::new(b"key 2", b"\0\0\0\x01\x67"));
        assert!(next(&source).unwrap().ends_with(b"key 2"));
    }

    #[test]
    fn who_makes_pictures_for_this_tv_waits_for_it() {
        let (source, begun) = (Source::new(true), Instant::now());
        source.came(&Frame::new(b"key", b"\0\0\0\x01\x67"));
        assert!(begun.elapsed() < WAITS);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(WAITS / 4);
                assert!(next(&source).is_some());
            });
            source.came(&Frame::new(b"next", b""));
        });
        assert!((WAITS / 4..WAITS).contains(&begun.elapsed()));
        // but not for ever
        source.came(&Frame::new(b"one more", b""));
        assert!(begun.elapsed() >= WAITS);
        assert!(next(&source).is_some() && next(&source).is_some());
    }

    #[test]
    fn after_a_lost_picture_a_key_picture_comes_first() {
        let source = Source::new(false);
        source.came(&Frame::new(b"key", b"\0\0\0\x01\x67"));
        source.came(&Frame::new(b"", b""));
        source.came(&Frame::new(b"useless", b""));
        assert!(next(&source).is_some() && next(&source).is_none());
        source.died();
        assert!(matches!(source.next(Duration::from_secs(9)), Next::Died));
    }
}
