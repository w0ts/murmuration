//! The goggles' own picture, drone video and DJI's display in one: the H.264 stream that DJI makes for its phone app.
//! Nothing is encoded here. When the PC cannot keep up the queue is thrown away, and it goes on at the next key frame,
//! about every 0.7 s: the PC never misses a frame that another one needs.

use std::collections::VecDeque;
use std::time::Duration;

use tg_sys::mdc::{Buffer, Channel, Kind, Receive, What};

use crate::source::{now_us, Counters, Next, Shared, Source, Unit};

pub const CHANNEL: Channel = Channel {
    name: c"zv900_app_liveview_chn",
    id: 1,
    kind: Kind::Encoded,
};

const UNITS_MAX: usize = 64;
const BYTES_MAX: usize = 8 << 20;
pub const UNIT_MAX: u32 = 4 << 20;
/// The parameters (SPS, PPS) in front of a key frame, and how far behind it they lie.
pub const EXTRA_MAX: u32 = 256;
const SPS: u8 = 7;

#[derive(Default)]
pub struct Liveview {
    shared: Shared<State>,
}

struct State {
    queue: VecDeque<Unit>,
    bytes: usize,
    /// Nothing before the next key frame is of use.
    needs_key: bool,
    died: bool,
    came: u64,
    dropped: u64,
}

impl Default for State {
    fn default() -> Self {
        State {
            queue: VecDeque::new(),
            bytes: 0,
            needs_key: true,
            died: false,
            came: 0,
            dropped: 0,
        }
    }
}

impl State {
    fn start_over(&mut self) {
        self.dropped += self.queue.len() as u64;
        self.queue.clear();
        self.bytes = 0;
        self.needs_key = true;
    }

    fn add(&mut self, unit: Unit) {
        if self.queue.len() == UNITS_MAX || self.bytes + unit.data.len() > BYTES_MAX {
            self.start_over();
        }
        if self.needs_key && !unit.key {
            self.dropped += 1;
            return;
        }
        self.needs_key = false;
        self.bytes += unit.data.len();
        self.queue.push_back(unit);
    }
}

impl Receive for Liveview {
    fn came(&self, buffer: &dyn Buffer) {
        let What::Encoded {
            len,
            extra_at,
            extra_len,
        } = buffer.what()
        else {
            return;
        };
        if len == 0 {
            return;
        }
        let unit = copy(buffer, len, extra_at, extra_len);
        let mut state = self.shared.lock();
        state.came += 1;
        match unit {
            Some(unit) => state.add(unit),
            None => {
                state.dropped += 1;
                state.needs_key = true;
            }
        }
        self.shared.wake();
    }

    fn died(&self) {
        self.shared.lock().died = true;
        self.shared.wake();
    }
}

/// With its parameters in front.
fn copy(buffer: &dyn Buffer, len: u32, extra_at: u32, extra_len: u32) -> Option<Unit> {
    if len > UNIT_MAX {
        return None;
    }
    let near = extra_at
        .checked_sub(len)
        .is_some_and(|gap| gap <= EXTRA_MAX);
    let extra = if extra_len <= EXTRA_MAX && near {
        extra_len as usize
    } else {
        0
    };
    let mut data = vec![0; extra + len as usize];
    let mut whole = false;
    buffer.open(&mut |memory| {
        let (front, rest) = data.split_at_mut(extra);
        whole = memory.read(extra_at as usize, front) && memory.read(0, rest);
    });
    let key = extra > 4 && data[4] & 31 == SPS;
    whole.then(|| Unit {
        data,
        at: now_us(),
        key,
        size: None,
    })
}

impl Source for Liveview {
    fn next(&self, longest: Duration) -> Next {
        let mut state = self.shared.wait(longest, |s| s.queue.is_empty() && !s.died);
        match state.queue.pop_front() {
            Some(unit) => {
                state.bytes -= unit.data.len();
                Next::Unit(unit)
            }
            None if state.died => Next::Died,
            None => Next::Nothing,
        }
    }

    fn counters(&self) -> Counters {
        let state = self.shared.lock();
        Counters {
            came: state.came,
            dropped: state.dropped,
            waiting: state.queue.len() as u32,
            at: now_us(),
        }
    }

    fn restart(&self) {
        self.shared.lock().start_over();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{unit, Fake};

    const NOW: Duration = Duration::ZERO;

    fn data(source: &Liveview) -> Option<Vec<u8>> {
        match source.next(NOW) {
            Next::Unit(unit) => Some(unit.data),
            _ => None,
        }
    }

    #[test]
    fn it_starts_with_a_key_frame_and_its_parameters() {
        let source = Liveview::default();
        source.came(&unit(b"early", false));
        source.came(&unit(b"key", true));
        source.came(&unit(b"next", false));
        let counters = source.counters();
        assert_eq!(
            (counters.came, counters.dropped, counters.waiting),
            (3, 1, 2)
        );
        assert_eq!(data(&source).unwrap(), b"\0\0\0\x01\x67\x01\x02\x03key");
        assert_eq!(data(&source).unwrap(), b"next");
        assert_eq!(data(&source), None);
    }

    #[test]
    fn a_pc_that_is_behind_goes_on_at_the_next_key_frame() {
        let source = Liveview::default();
        source.came(&unit(b"key", true));
        for _ in 0..UNITS_MAX {
            source.came(&unit(b"next", false));
        }
        assert_eq!(
            (source.counters().waiting, source.counters().dropped),
            (0, UNITS_MAX as u64 + 1)
        );
        source.came(&unit(b"next", false));
        source.came(&unit(b"key 2", true));
        assert!(data(&source).unwrap().ends_with(b"key 2"));
        // by size too
        let big = vec![1; UNIT_MAX as usize - 8];
        source.came(&unit(&big, true));
        source.came(&unit(&big, false));
        source.came(&unit(&big, false));
        assert_eq!(source.counters().waiting, 0);
    }

    #[test]
    fn after_a_lost_frame_a_key_frame_comes_first() {
        let source = Liveview::default();
        source.came(&unit(b"key", true));
        source.came(&Fake {
            reachable: false,
            ..unit(b"lost", false)
        });
        source.came(&unit(b"useless", false));
        assert!(data(&source).unwrap().ends_with(b"key"));
        assert_eq!(data(&source), None);
        source.came(&unit(b"key 2", true));
        source.came(&unit(&vec![0; UNIT_MAX as usize + 1], false));
        source.came(&unit(b"useless", false));
        assert_eq!(source.counters().waiting, 1);
        source.restart();
        assert_eq!(source.counters().waiting, 0);
    }

    #[test]
    fn parameters_that_lie_elsewhere_do_not_count() {
        for (extra_at, extra_len) in [
            (1, 8),
            (3 + EXTRA_MAX + 1, 8),
            (3, EXTRA_MAX + 1),
            (u32::MAX, 8),
        ] {
            let source = Liveview::default();
            let what = What::Encoded {
                len: 3,
                extra_at,
                extra_len,
            };
            source.came(&Fake {
                what,
                ..unit(b"key", true)
            });
            assert_eq!(source.counters().waiting, 0, "{extra_at} {extra_len}");
        }
    }

    #[test]
    fn it_tells_that_the_service_died_after_the_last_frame() {
        let source = Liveview::default();
        source.came(&unit(b"key", true));
        source.died();
        assert!(data(&source).is_some());
        assert!(matches!(source.next(Duration::from_secs(9)), Next::Died));
    }
}
