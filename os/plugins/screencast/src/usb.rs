//! The USB side: the goggles' link connects a PC's stream to a socket in our folder. It looks for the file `ready` first,
//! with the number of the process that listens.

use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};

use rustix::net::sockopt::set_socket_send_buffer_size;

use crate::room::{Door, Room};
use crate::session::{Host, Peer, SWITCHED_OFF};

const SOCKET: &str = "stream.sock";
const READY: &str = "ready";
/// The system doubles it: a whole key frame goes out at once.
const SEND_BUFFER: usize = 256 << 10;

pub struct Usb {
    door: Option<Door>,
    room: Arc<Room>,
    files: [PathBuf; 2],
}

impl Usb {
    /// Also over what a killed run left.
    pub fn open(folder: &Path, host: &Arc<Host>) -> io::Result<Self> {
        let files = files(folder);
        remove(&files)?;
        let listener = UnixListener::bind(&files[1])?;
        listener.set_nonblocking(true)?;
        let room = Room::new(host);
        let inside = room.clone();
        let door = Door::open(listener, move |listener| {
            let stream = listener.accept()?.0;
            greet(&inside, stream)
        })?;
        let usb = Usb {
            door: Some(door),
            room,
            files,
        };
        // whole or not at all
        let half = folder.join("ready.new");
        fs::write(&half, format!("{}\n", std::process::id()))?;
        fs::rename(half, &usb.files[0])?;
        Ok(usb)
    }

    pub fn close(&mut self) -> io::Result<()> {
        self.door = None;
        self.room.close(SWITCHED_OFF);
        remove(&self.files)
    }
}

/// Of a run that was ended by force: they say that Screen mirroring to PC is on.
pub fn clear(folder: &Path) -> io::Result<()> {
    remove(&files(folder))
}

fn files(folder: &Path) -> [PathBuf; 2] {
    [READY, SOCKET].map(|name| folder.join(name))
}

fn greet(room: &Room, stream: UnixStream) -> io::Result<()> {
    set_socket_send_buffer_size(&stream, SEND_BUFFER)?;
    room.serve(stream.into(), Peer::Usb)
}

fn remove(files: &[PathBuf]) -> io::Result<()> {
    for file in files {
        match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
