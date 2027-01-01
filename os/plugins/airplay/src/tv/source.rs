//! The goggles' own picture: the H.264 stream that DJI makes for its phone app, as in Screen mirroring to PC.
//! When the TV or the network is behind, it goes on at the next key picture, and what is older is thrown away: what waits is late already,
//! and all that follows would be as late.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tg_sys::mdc::{Buffer, Channel, Kind, Receive, What};

use super::clock::LEAD;

pub const CHANNEL: Channel = Channel {
    name: c"zv900_app_liveview_chn",
    id: 1,
    kind: Kind::Encoded,
};

const UNITS_MAX: usize = 30;
/// A key picture comes every second. What waited for so long is left out when one is there: the TV was to have it by now ([`LEAD`]).
const LATE: Duration = LEAD;
/// Without a key picture so far: the network brings less than half, or stood still. Only DJI's, with a key picture every second: the
/// Mac's program makes one every 5 s, and waits for us anyway.
const TOO_LATE: Duration = Duration::from_millis(500);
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

/// What came, since it was asked last.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Came {
    pub pictures: u32,
    /// Of these the TV did not get so many: it was behind, or there was no key picture yet.
    pub left_out: u32,
    /// The longest time from one to the next.
    pub gap: Duration,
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
    /// See [`TOO_LATE`].
    longest: Option<Duration>,
    queue: VecDeque<Unit>,
    needs_key: bool,
    died: bool,
    came: Came,
    last: Option<Instant>,
}

impl Source {
    /// `waits`: whoever brings a picture waits until the TV has taken those before, so that it can leave some out in time.
    /// Not for DJI's: they are made for others too.
    pub fn new(waits: bool) -> Self {
        Source {
            waits,
            state: Mutex::new(State {
                longest: (!waits).then_some(TOO_LATE),
                queue: VecDeque::new(),
                needs_key: true,
                died: false,
                came: Came::default(),
                last: None,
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

    pub fn left_out_so_far(&self) -> u32 {
        self.state().came.left_out
    }

    /// It begins to count anew.
    pub fn came_so_far(&self) -> Came {
        std::mem::take(&mut self.state().came)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl State {
    fn start_over(&mut self) {
        self.came.left_out += self.queue.len() as u32;
        self.queue.clear();
        self.needs_key = true;
    }

    fn count(&mut self, at: Instant) {
        self.came.pictures += 1;
        let gap = self
            .last
            .map_or(Duration::ZERO, |last| at.saturating_duration_since(last));
        self.came.gap = self.came.gap.max(gap);
        self.last = Some(at);
    }

    fn add(&mut self, unit: Unit) {
        self.count(unit.at);
        let oldest = self.queue.front();
        let waits = oldest.map_or(Duration::ZERO, |old| {
            unit.at.saturating_duration_since(old.at)
        });
        let most = if unit.key { Some(LATE) } else { self.longest };
        if self.queue.len() == UNITS_MAX || most.is_some_and(|most| waits > most) {
            self.start_over();
        }
        if unit.key || !self.needs_key {
            self.needs_key = false;
            self.queue.push_back(unit);
        } else {
            self.came.left_out += 1;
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

    fn unit(at: Instant, key: bool) -> Unit {
        Unit {
            data: vec![],
            at,
            key,
        }
    }

    #[test]
    fn what_is_late_is_left_out_as_soon_as_there_is_a_key_picture() {
        let (source, begun) = (Source::new(false), Instant::now());
        let after = |ms| begun + Duration::from_millis(ms);
        let waiting = |source: &Source| source.state().queue.len();
        source.state().add(unit(begun, true));
        source.state().add(unit(after(33), false));
        // nothing is late yet
        source.state().add(unit(after(66), true));
        assert_eq!(waiting(&source), 3);
        source.state().add(unit(after(150), false));
        assert_eq!(waiting(&source), 4, "without a key picture it goes on");
        source.state().add(unit(after(183), true));
        assert_eq!(waiting(&source), 1);
        assert_eq!(source.left_out_so_far(), 4);
        let came = source.came_so_far();
        assert_eq!((came.pictures, came.left_out), (5, 4));
        assert_eq!(came.gap, Duration::from_millis(84));
        assert_eq!(source.came_so_far(), Came::default());
    }

    #[test]
    fn far_behind_it_does_not_wait_until_nothing_more_fits() {
        let (source, begun) = (Source::new(false), Instant::now());
        source.state().add(unit(begun, true));
        source.state().add(unit(begun + TOO_LATE, false));
        assert_eq!(source.state().queue.len(), 2);
        let later = begun + TOO_LATE + Duration::from_millis(33);
        source.state().add(unit(later, false));
        assert!(source.state().queue.is_empty() && source.state().needs_key);
        assert_eq!(source.came_so_far().left_out, 3);
        // the Mac's program: its next key picture may be seconds away
        let mac = Source::new(true);
        mac.state().add(unit(begun, true));
        mac.state().add(unit(later, false));
        assert_eq!(mac.state().queue.len(), 2);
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
