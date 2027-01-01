//! One who asks or watches, and what is on its way to it. The answers and the pictures are as in [`crate::client`].

use std::io::{self, ErrorKind, Write};
use std::os::unix::net::UnixStream;
use std::time::Instant;

use crate::client::END;
use crate::rules::{Picture, Who};

pub struct Client {
    pub stream: UnixStream,
    /// When it connected, or last took something.
    pub last: Instant,
    pub line: Vec<u8>,
    pub does: Does,
    /// What is on its way.
    pub bytes: Vec<u8>,
    pub sent: usize,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Does {
    Ask,
    /// The number of the last picture that it has.
    Watch(Who, Picture, u64),
    /// The web page is there as long as this is.
    Web,
    /// It gets the rest, and is gone.
    Leave,
}

impl Client {
    pub fn new(stream: UnixStream) -> Self {
        Client {
            stream,
            last: Instant::now(),
            line: vec![],
            does: Does::Ask,
            bytes: vec![],
            sent: 0,
        }
    }

    /// Whether all is on its way.
    pub fn give(&mut self) -> io::Result<bool> {
        while self.sent < self.bytes.len() {
            let Some(n) = later(self.stream.write(&self.bytes[self.sent..]))? else {
                return Ok(false);
            };
            self.sent += n;
            self.last = Instant::now();
        }
        self.bytes.clear();
        self.sent = 0;
        Ok(true)
    }

    /// Behind what is on its way already, for one that is not whole would be no picture.
    pub fn end(&mut self, why: &str) {
        if self.does != Does::Leave {
            self.does = Does::Leave;
            put(&mut self.bytes, END, &[why.as_bytes()]);
            self.last = Instant::now();
        }
    }
}

pub fn put(to: &mut Vec<u8>, letter: u8, parts: &[&[u8]]) {
    let long = 1 + parts.iter().map(|p| p.len()).sum::<usize>();
    to.extend((long as u32).to_le_bytes());
    to.push(letter);
    parts.iter().for_each(|p| to.extend_from_slice(p));
}

/// `None`: not now.
pub fn later(done: io::Result<usize>) -> io::Result<Option<usize>> {
    match done {
        Ok(n) => Ok(Some(n)),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(None),
        Err(e) => Err(e),
    }
}
