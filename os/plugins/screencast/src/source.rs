//! Where the video comes from: [`Liveview`] or [`Drone`], both from DJI's video service.

use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use rustix::time::{clock_gettime, ClockId};
use tg_sys::mdc::{Media, Receive, Service};

use crate::drone::Drone;
use crate::liveview::Liveview;
use crate::room::Stop;
use crate::wire::{Format, Want};

/// The clock of everything that goes to the PC.
pub fn now_us() -> u64 {
    let now = clock_gettime(ClockId::Monotonic);
    now.tv_sec as u64 * 1_000_000 + now.tv_nsec as u64 / 1000
}

/// What goes to the PC in one piece.
pub struct Unit {
    pub data: Vec<u8>,
    /// When it came.
    pub at: u64,
    /// The PC can start with it.
    pub key: bool,
    /// Its picture's size, when that is not fixed.
    pub size: Option<(u32, u32)>,
}

pub enum Next {
    Unit(Unit),
    Nothing,
    Died,
}

/// Since it was opened.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counters {
    pub came: u64,
    /// Thrown away: the PC is behind, a key frame has to come first, or more than it asked for.
    pub dropped: u64,
    pub waiting: u32,
    /// When these were read.
    pub at: u64,
}

pub trait Source {
    fn next(&self, longest: Duration) -> Next;
    fn counters(&self) -> Counters;
    /// A new PC reads: it has to start at a frame that it can start with.
    fn restart(&self) {}
}

/// A source that runs until this is dropped.
pub struct Open {
    pub source: Arc<dyn Source>,
    /// The first one, when its size had to be known.
    pub first: Option<Unit>,
    /// The picture's, when it is not the goggles' own.
    pub size: Option<(u32, u32)>,
    pub service: Box<dyn Service>,
}

pub fn open(media: &dyn Media, want: &Want, stop: &Stop) -> Result<Open, String> {
    match want.format {
        Format::H264 => {
            let source = Arc::new(Liveview::default());
            let mut service = media.connect(source.clone() as Arc<dyn Receive>)?;
            service.receive(&crate::liveview::CHANNEL)?;
            Ok(Open {
                source,
                first: None,
                size: None,
                service,
            })
        }
        Format::Nv12 => {
            let source = Arc::new(Drone::new(want.scale, want.fps));
            let mut service = media.connect(source.clone() as Arc<dyn Receive>)?;
            let first = source.find(service.as_mut(), stop)?;
            Ok(Open {
                source,
                size: first.size,
                first: Some(first),
                service,
            })
        }
    }
}

/// What the library's threads and ours share.
#[derive(Default)]
pub struct Shared<T> {
    state: Mutex<T>,
    changed: Condvar,
}

impl<T> Shared<T> {
    pub fn new(state: T) -> Self {
        Shared {
            state: Mutex::new(state),
            changed: Condvar::new(),
        }
    }
    pub fn lock(&self) -> MutexGuard<'_, T> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn wake(&self) {
        self.changed.notify_all();
    }
    /// Until `idle` is over, or this long.
    pub fn wait(&self, longest: Duration, idle: impl Fn(&T) -> bool) -> MutexGuard<'_, T> {
        let waited = self
            .changed
            .wait_timeout_while(self.lock(), longest, |state| idle(state));
        waited.unwrap_or_else(|e| e.into_inner()).0
    }
}
