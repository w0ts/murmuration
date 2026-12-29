//! Where PCs come in, over USB or over the network, and are served until the room closes.

use std::io::{self, ErrorKind};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use rustix::event::{poll, PollFd, PollFlags};
use rustix::io::Errno;

use crate::session::{self, Host, Peer};

/// PCs at once. Only one of them watches: the others are told why not.
const PLACES: usize = 4;
const AFTER_TROUBLE: Duration = Duration::from_millis(100);

/// With the reason, for the PC.
#[derive(Default)]
pub struct Stop(OnceLock<&'static str>);

impl Stop {
    /// The first reason counts.
    pub fn set(&self, why: &'static str) {
        self.0.get_or_init(|| why);
    }
    pub fn why(&self) -> Option<&'static str> {
        self.0.get().copied()
    }
    pub fn is_set(&self) -> bool {
        self.why().is_some()
    }
}

pub struct Room {
    host: Arc<Host>,
    stop: Arc<Stop>,
    sessions: Mutex<Vec<JoinHandle<()>>>,
}

impl Room {
    pub fn new(host: &Arc<Host>) -> Arc<Self> {
        Arc::new(Room {
            host: host.clone(),
            stop: Default::default(),
            sessions: Default::default(),
        })
    }

    fn sessions(&self) -> MutexGuard<'_, Vec<JoinHandle<()>>> {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn serve(&self, stream: OwnedFd, peer: Peer) -> io::Result<()> {
        let mut sessions = self.sessions();
        sessions.retain(|s| !s.is_finished());
        if sessions.len() >= PLACES {
            self.host
                .log(format!("too many connections: {peer} is left out"));
            return Ok(());
        }
        let (host, stop) = (self.host.clone(), self.stop.clone());
        sessions.push(Builder::new().spawn(move || session::serve(&host, stream, &peer, &stop))?);
        Ok(())
    }

    /// The PCs are told. Afterwards none is served any more; its doors are to be shut before.
    pub fn close(&self, why: &'static str) {
        self.stop.set(why);
        let sessions = std::mem::take(&mut *self.sessions());
        for session in sessions {
            if session.join().is_err() {
                eprintln!("a session crashed");
            }
        }
    }
}

/// A socket that is watched by a thread of its own, until this is dropped.
pub struct Door {
    /// Closed to end it.
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl Door {
    /// `someone` is called when something came.
    pub fn open<S>(
        socket: S,
        mut someone: impl FnMut(&S) -> io::Result<()> + Send + 'static,
    ) -> io::Result<Self>
    where
        S: AsFd + Send + 'static,
    {
        let (end, ended) = UnixStream::pair()?;
        let watch = move || {
            while wait(&ended, &socket) {
                match someone(&socket) {
                    Err(e) if e.kind() != ErrorKind::WouldBlock => {
                        std::thread::sleep(AFTER_TROUBLE)
                    }
                    _ => {}
                }
            }
        };
        Ok(Door {
            end: Some(end),
            thread: Some(Builder::new().spawn(watch)?),
        })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.end = None;
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("a door crashed");
        }
    }
}

/// `false`: it is over.
fn wait(ended: &UnixStream, socket: &impl AsFd) -> bool {
    let mut both = [
        PollFd::new(ended, PollFlags::IN),
        PollFd::new(socket, PollFlags::IN),
    ];
    loop {
        match poll(&mut both, None) {
            Err(Errno::INTR) => {}
            Err(_) => return false,
            Ok(_) => return both[0].revents().is_empty(),
        }
    }
}
