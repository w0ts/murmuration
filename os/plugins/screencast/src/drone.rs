//! The camera's picture alone, without DJI's display: decoded frames (NV12), made smaller and fewer as the PC asked.
//! Only the newest one waits, so the delay stays one frame. Frames are copied on the library's thread, which never waits
//! for the PC.

use std::time::Duration;

use tg_sys::mdc::{Buffer, Channel, Kind, Memory, Picture, Receive, Service, What};

use crate::room::Stop;
use crate::source::{now_us, Counters, Next, Shared, Source, Unit};

/// The decoder's channel, and the one that has the picture on some firmware.
const CHANNELS: [Channel; 2] = [
    Channel {
        name: c"liveview_wlvdec_chn",
        id: 10,
        kind: Kind::Picture,
    },
    Channel {
        name: c"zv900_liveview_pigeon_chn",
        id: 1,
        kind: Kind::Picture,
    },
];

const FIRST_WAIT: Duration = Duration::from_secs(3);
const LOOK: Duration = Duration::from_millis(100);
const NV12: u32 = 2;
const SIDE_MAX: u32 = 4096;
const BYTES_MAX: usize = 8 << 20;

pub struct Drone {
    scale: u32,
    first_wait: Duration,
    shared: Shared<State>,
}

struct State {
    newest: Option<Unit>,
    pace: Pace,
    /// Counts the channels: a frame of an earlier one never waits.
    channel: u32,
    died: bool,
    came: u64,
    dropped: u64,
}

/// So many frames a second on average: slots are one period apart, and a frame takes the first open one. A late frame
/// does not move the next slot, so two may come close, but any N periods have at most N+1.
struct Pace {
    period: u64,
    next: u64,
}

struct Slot {
    before: u64,
    after: u64,
}

impl Pace {
    fn new(fps: u32) -> Self {
        // rounded up: N periods are never shorter than they should be
        Pace {
            period: 1_000_000u64.div_ceil(u64::from(fps.max(1))),
            next: 0,
        }
    }
    fn take(&mut self, now: u64) -> Option<Slot> {
        if now < self.next {
            return None;
        }
        let before = self.next;
        let following = self.next + self.period;
        self.next = if following > now {
            following
        } else {
            now + self.period
        };
        Some(Slot {
            before,
            after: self.next,
        })
    }
    /// Its frame came to nothing. When a later one took the next slot it is too late.
    fn give_back(&mut self, slot: Slot) {
        if self.next == slot.after {
            self.next = slot.before;
        }
    }
}

impl Drone {
    pub fn new(scale: u32, fps: u32) -> Self {
        let state = State {
            newest: None,
            pace: Pace::new(fps),
            channel: 0,
            died: false,
            came: 0,
            dropped: 0,
        };
        Drone {
            scale,
            first_wait: FIRST_WAIT,
            shared: Shared::new(state),
        }
    }

    /// Looks for the channel that has the picture; its first frame.
    pub fn find(&self, service: &mut dyn Service, stop: &Stop) -> Result<Unit, String> {
        let mut why = String::new();
        for channel in &CHANNELS {
            self.shared.lock().next_channel();
            if let Err(e) = service.receive(channel) {
                why = e;
                continue;
            }
            if let Some(first) = self.wait_first(stop) {
                return Ok(first);
            }
            if let Some(why) = stop.why() {
                return Err(why.into());
            }
            why = format!(
                "No video from the drone after {} s",
                self.first_wait.as_secs().max(1)
            );
        }
        Err(why)
    }

    fn wait_first(&self, stop: &Stop) -> Option<Unit> {
        let end = now_us() + self.first_wait.as_micros() as u64;
        while !stop.is_set() && now_us() < end {
            match self.next(LOOK) {
                Next::Unit(unit) => return Some(unit),
                Next::Nothing => {}
                Next::Died => return None,
            }
        }
        None
    }

    fn came_at(&self, buffer: &dyn Buffer, now: u64) {
        let What::Picture(picture) = buffer.what() else {
            return;
        };
        let mut state = self.shared.lock();
        state.came += 1;
        if !fits(&picture, self.scale) {
            state.dropped += 1;
            return;
        }
        // taken before the copy: two frames at the same time get one slot
        let Some(slot) = state.pace.take(now) else {
            state.dropped += 1;
            return;
        };
        let channel = state.channel;
        drop(state);
        let small = copy(buffer, &picture, self.scale);
        let mut state = self.shared.lock();
        let Some((data, size)) = small else {
            state.pace.give_back(slot);
            return;
        };
        if channel != state.channel {
            return;
        }
        let unit = Unit {
            data,
            at: now,
            key: true,
            size: Some(size),
        };
        if state.newest.replace(unit).is_some() {
            state.dropped += 1;
        }
        self.shared.wake();
    }
}

impl State {
    fn next_channel(&mut self) {
        self.channel += 1;
        self.newest = None;
    }
}

/// Rows and columns that fit each other, and a size that we take. Whether the memory is really there nobody tells.
fn fits(p: &Picture, scale: u32) -> bool {
    let side = |n: u32| n >= 2 * scale && n <= SIDE_MAX && n.is_multiple_of(2);
    p.format == NV12
        && side(p.width)
        && side(p.height)
        && p.stride >= p.width
        && p.uv_stride >= p.width
        && u64::from(p.uv_at) >= u64::from(p.stride) * u64::from(p.height)
        && bytes(p.width, p.height) <= BYTES_MAX
}

fn bytes(width: u32, height: u32) -> usize {
    width as usize * height as usize * 3 / 2
}

/// Every `scale`th pixel of every `scale`th row, without the gaps between rows.
fn copy(buffer: &dyn Buffer, p: &Picture, scale: u32) -> Option<(Vec<u8>, (u32, u32))> {
    let (width, height) = ((p.width / scale) & !1, (p.height / scale) & !1);
    let mut data = vec![0; bytes(width, height)];
    let mut whole = false;
    buffer.open(&mut |memory| {
        let (light, colours) = data.split_at_mut(width as usize * height as usize);
        let mut rows = Rows {
            memory,
            width: p.width as usize,
            scale: scale as usize,
        };
        whole = rows.copy(light, width as usize, 0, p.stride as usize, 1)
            && rows.copy(
                colours,
                width as usize,
                p.uv_at as usize,
                p.uv_stride as usize,
                2,
            );
    });
    whole.then_some((data, (width, height)))
}

struct Rows<'a> {
    memory: &'a dyn Memory,
    width: usize,
    scale: usize,
}

impl Rows<'_> {
    /// `together`: the bytes of one pixel.
    fn copy(
        &mut self,
        into: &mut [u8],
        width: usize,
        at: usize,
        stride: usize,
        together: usize,
    ) -> bool {
        // this memory is slow to read byte by byte: a whole row at once, then we pick
        let mut row = [0; SIDE_MAX as usize];
        let row = &mut row[..self.width];
        into.chunks_exact_mut(width).enumerate().all(|(y, small)| {
            let from = at + y * self.scale * stride;
            if self.scale == 1 {
                return self.memory.read(from, small);
            }
            let read = self.memory.read(from, row);
            for (pixel, wide) in small
                .chunks_exact_mut(together)
                .zip(row.chunks(together * self.scale))
            {
                pixel.copy_from_slice(&wide[..together]);
            }
            read
        })
    }
}

impl Receive for Drone {
    fn came(&self, buffer: &dyn Buffer) {
        self.came_at(buffer, now_us());
    }
    fn died(&self) {
        self.shared.lock().died = true;
        self.shared.wake();
    }
}

impl Source for Drone {
    fn next(&self, longest: Duration) -> Next {
        let mut state = self.shared.wait(longest, |s| s.newest.is_none() && !s.died);
        match state.newest.take() {
            Some(unit) => Next::Unit(unit),
            None if state.died => Next::Died,
            None => Next::Nothing,
        }
    }

    fn counters(&self) -> Counters {
        let state = self.shared.lock();
        let waiting = u32::from(state.newest.is_some());
        Counters {
            came: state.came,
            dropped: state.dropped,
            waiting,
            at: now_us(),
        }
    }
}

#[cfg(test)]
#[path = "drone_tests.rs"]
mod tests;
