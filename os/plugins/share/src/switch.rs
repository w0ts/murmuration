//! DJI's video, and the feed program's while the front cameras are open: DJI's service makes none then (not in this source). Whoever
//! watches gets one row of pictures and stays connected. For a moment, while one ends and the other begins, the last picture stays.
//!
//! DJI's service stays connected all the time. As soon as it makes a key picture again it is the one; the other ends as soon as the cameras
//! close, for DJI's service wants the encoder then.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tg_panel::whole::is_camera_alone;
use tg_sys::mdc::{Buffer, Channel, Kind, Media, Receive, Service, What};

use crate::client::Feed;
use crate::lack::{known, Lack, NONE};

const LOOK: Duration = Duration::from_millis(100);
/// DJI's service makes 30 pictures a second or more: after so long there is none.
const SILENT: Duration = Duration::from_millis(300);
/// So many looks in a row have to say it: while the cameras open the list changes in steps.
const LOOKS: u32 = 2;
/// After the other one did not begin, or ended by itself.
const RESTS: Duration = Duration::from_secs(1);
/// It opens the encoder in about a second. After so long without a picture there is none.
const BEGINS: Duration = Duration::from_secs(4);

pub struct Switch {
    dji: Arc<dyn Media>,
    room: Feed,
    root: PathBuf,
    /// See [`crate::rules::Rules::has_room`].
    may: Arc<AtomicBool>,
    lack: Arc<Lack>,
}

impl Switch {
    /// `own`: the folder of the sharing service. `root`: `/` of the goggles.
    pub fn new(
        dji: Arc<dyn Media>,
        own: &Path,
        root: &Path,
        (may, lack): (Arc<AtomicBool>, Arc<Lack>),
    ) -> Self {
        Switch {
            dji,
            room: Feed::room(own),
            root: root.into(),
            may,
            lack,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Dji,
    Room,
}

struct State {
    /// Whose pictures go out.
    side: Side,
    /// When DJI's last one came, whichever goes out.
    dji: Instant,
    has_ended: bool,
    /// The room's program sent its last one.
    is_room_over: bool,
    /// One of its pictures went out since the last look.
    has_room: bool,
}

struct Shared {
    state: Mutex<State>,
    to: Arc<dyn Receive>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The lock is held meanwhile: the last picture of one never comes behind the first one of the other.
    fn came(&self, from: Side, buffer: &dyn Buffer) {
        let mut state = self.state();
        let now = Instant::now();
        let is_dji_silent = now - state.dji >= SILENT;
        if from == Side::Dji {
            state.dji = now;
        }
        if state.side != from {
            // DJI's counts more: that of the cameras is only there in its place
            if !is_key(buffer) || from == Side::Room && !is_dji_silent {
                return;
            }
            state.side = from;
        }
        state.has_room |= from == Side::Room;
        self.to.came(buffer);
    }
}

fn is_key(buffer: &dyn Buffer) -> bool {
    matches!(buffer.what(), What::Encoded { extra_len: 1.., .. })
}

struct FromDji(Arc<Shared>);

impl Receive for FromDji {
    fn came(&self, buffer: &dyn Buffer) {
        self.0.came(Side::Dji, buffer);
    }
    /// It counts once the cameras are closed.
    fn died(&self) {
        self.0.state().has_ended = true;
    }
}

struct FromRoom(Arc<Shared>);

impl Receive for FromRoom {
    fn came(&self, buffer: &dyn Buffer) {
        self.0.came(Side::Room, buffer);
    }
    fn died(&self) {
        self.0.state().is_room_over = true;
    }
}

impl Media for Switch {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                side: Side::Dji,
                dji: Instant::now(),
                has_ended: false,
                is_room_over: false,
                has_room: false,
            }),
            to,
        });
        let dji = self.dji.connect(Arc::new(FromDji(shared.clone())))?;
        Ok(Box::new(Both {
            dji,
            shared,
            room: self.room.clone(),
            root: self.root.clone(),
            may: self.may.clone(),
            lack: self.lack.clone(),
            watch: None,
        }))
    }
}

struct Both {
    dji: Box<dyn Service>,
    shared: Arc<Shared>,
    room: Feed,
    root: PathBuf,
    may: Arc<AtomicBool>,
    lack: Arc<Lack>,
    /// Dropping the first ends the second.
    watch: Option<(Sender<()>, JoinHandle<()>)>,
}

impl Both {
    fn end(&mut self) {
        let Some((end, thread)) = self.watch.take() else {
            return;
        };
        drop(end);
        if thread.join().is_err() {
            eprintln!("the watch for the front cameras crashed");
        }
    }
}

impl Service for Both {
    fn receive(&mut self, wanted: &Channel) -> Result<(), String> {
        self.end();
        self.dji.receive(wanted)?;
        if wanted.kind != Kind::Encoded {
            return Ok(());
        }
        let (end, ended) = channel();
        let (shared, room, root) = (self.shared.clone(), self.room.clone(), self.root.clone());
        let (channel, may) = (Channel { ..*wanted }, self.may.clone());
        let lack = self.lack.clone();
        let thread = std::thread::Builder::new()
            .name("switch".into())
            .spawn(move || {
                let watch = Watch {
                    shared,
                    room,
                    root,
                    may,
                    lack,
                    waits: None,
                    channel,
                    now: None,
                    looks: 0,
                    next: Instant::now(),
                    said: String::new(),
                };
                watch.run(&ended);
            })
            .map_err(|e| e.to_string())?;
        self.watch = Some((end, thread));
        Ok(())
    }

    fn why(&self) -> Option<String> {
        self.dji.why()
    }
}

impl Drop for Both {
    fn drop(&mut self) {
        self.end();
    }
}

struct Watch {
    shared: Arc<Shared>,
    room: Feed,
    root: PathBuf,
    may: Arc<AtomicBool>,
    lack: Arc<Lack>,
    /// The cameras are open, and none of its pictures came since then.
    waits: Option<Instant>,
    channel: Channel,
    now: Option<Box<dyn Service>>,
    /// So often in a row the cameras were alone.
    looks: u32,
    /// Not earlier again.
    next: Instant,
    said: String,
}

impl Watch {
    fn run(mut self, ended: &Receiver<()>) {
        while ended.recv_timeout(LOOK) == Err(RecvTimeoutError::Timeout) {
            if self.look() {
                // the lock is not held: who hears it may ask at once
                return self.shared.to.died();
            }
        }
    }

    /// True: DJI's service has ended, and nothing is there in its place.
    fn look(&mut self) -> bool {
        let is_alone = is_camera_alone(&self.root);
        let now = Instant::now();
        let (is_silent, has_ended, is_over, has_room) = {
            let mut state = self.shared.state();
            let is_silent = state.dji.elapsed() >= SILENT;
            let is_over = std::mem::take(&mut state.is_room_over);
            let has_room = std::mem::take(&mut state.has_room);
            (is_silent, state.has_ended, is_over, has_room)
        };
        self.looks = match is_alone {
            _ if !self.may.load(Ordering::Relaxed) => 0,
            Some(true) if is_silent => self.looks.saturating_add(1),
            // half a list, once: it goes on as before
            None if self.now.is_some() => self.looks,
            _ => 0,
        };
        if has_room {
            self.waits = None;
            self.lack.is_over();
        }
        if is_over {
            if let Some(why) = self.now.take().and_then(|room| room.why()) {
                self.fails(&why);
            }
        }
        if self.looks == 0 {
            self.now = None;
            // half a list says nothing
            if is_alone.is_some() {
                self.waits = None;
                self.lack.has_video();
            }
            return has_ended && is_alone != Some(true);
        }
        if self.looks >= LOOKS && now - *self.waits.get_or_insert(now) >= BEGINS {
            self.lack.fails(NONE, now);
        }
        if self.now.is_none() && self.looks >= LOOKS && now >= self.next {
            match self.begin() {
                Ok(room) => self.now = Some(room),
                Err(why) => self.fails(&why),
            }
        }
        false
    }

    fn begin(&self) -> Result<Box<dyn Service>, String> {
        let to = Arc::new(FromRoom(self.shared.clone()));
        let mut room = self.room.connect(to)?;
        room.receive(&self.channel)?;
        Ok(room)
    }

    fn fails(&mut self, why: &str) {
        let now = Instant::now();
        self.next = now + RESTS;
        if let Some(why) = known(why) {
            self.lack.fails(why, now);
        }
        if self.said != why {
            self.said = why.into();
            eprintln!("no video of the front camera: {why}");
        }
    }
}

#[cfg(test)]
#[path = "switch_tests.rs"]
mod tests;
