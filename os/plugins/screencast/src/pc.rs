//! The connection to one PC: records in both directions, never waiting for long.

use std::io::{self, ErrorKind};
use std::os::fd::OwnedFd;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::io::{ioctl_fionbio, Errno};
use rustix::net::{recv, send, shutdown, RecvFlags, SendFlags, Shutdown};

use crate::room::Stop;
use crate::wire::{record, u32_at, Hello, BODY_MAX, HELLO, HELLO_BODY};

/// A PC that takes nothing for this long is given up.
const STALL: Duration = Duration::from_secs(2);
/// For the last words after a stop, and for the PC to read them.
const LAST: Duration = Duration::from_millis(500);
/// How often a wait looks whether it is over.
const LOOK: Duration = Duration::from_millis(100);
const HELD_MAX: usize = 4096;

pub struct Pc<'a> {
    stream: OwnedFd,
    stop: &'a Stop,
    held: Vec<u8>,
    /// A record went out in part: nothing may follow it.
    broken: bool,
    /// The last words: these may still go out after a stop, until then.
    last: Option<Instant>,
}

pub enum Said {
    Hello(Hello),
    /// Its time, as it came.
    Ping([u8; 8]),
    Quit,
    /// Of a later version perhaps.
    Other,
}

impl<'a> Pc<'a> {
    pub fn new(stream: OwnedFd, stop: &'a Stop) -> Self {
        // on a Mac, DONTWAIT alone does not keep `send` from waiting
        if let Err(e) = ioctl_fionbio(&stream, true) {
            eprintln!("a connection may wait: {e}");
        }
        Pc {
            stream,
            stop,
            held: vec![],
            broken: false,
            last: None,
        }
    }

    /// The session has to end.
    pub fn is_over(&self) -> Option<&'static str> {
        self.stop.why()
    }

    fn ready(&self, what: PollFlags, longest: Duration) -> io::Result<bool> {
        let longest = Timespec::try_from(longest.min(LOOK)).map_err(io::Error::other)?;
        match poll(&mut [PollFd::new(&self.stream, what)], Some(&longest)) {
            Err(Errno::INTR) => Ok(false),
            ready => Ok(ready? > 0),
        }
    }

    /// Takes in what comes within this time, [`LOOK`] at most. `Ok(false)`: nothing. `Err`: the PC is gone.
    pub fn hear(&mut self, longest: Duration) -> io::Result<bool> {
        if self.held.len() >= HELD_MAX || !self.ready(PollFlags::IN, longest)? {
            return Ok(false);
        }
        let mut new = [0; HELD_MAX];
        let room = HELD_MAX - self.held.len();
        match recv(&self.stream, &mut new[..room], RecvFlags::DONTWAIT) {
            Ok((0, _)) => Err(ErrorKind::UnexpectedEof.into()),
            Ok((n, _)) => {
                self.held.extend_from_slice(&new[..n]);
                Ok(true)
            }
            Err(Errno::INTR | Errno::AGAIN) => Ok(false),
            Err(e) => Err(e.into()),
        }
    }

    /// Its first HELO. What comes before that is from an earlier PC.
    pub fn hello(&mut self, longest: Duration) -> Option<Hello> {
        let end = Instant::now() + longest;
        while !self.stop.is_set() {
            match self.held.windows(HELLO.len()).position(|w| w == HELLO) {
                Some(at) => {
                    self.held.drain(..at);
                    if let Ok(Some(Said::Hello(hello))) = self.said() {
                        return Some(hello);
                    }
                }
                // its end may be the start of one
                None => drop(
                    self.held
                        .drain(..self.held.len().saturating_sub(HELLO.len() - 1)),
                ),
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.hear(left).is_err() {
                return None;
            }
        }
        None
    }

    /// The next record that is here. `Err`: this is none of ours.
    pub fn said(&mut self) -> io::Result<Option<Said>> {
        if self.held.len() < 8 {
            return Ok(None);
        }
        let len = u32_at(&self.held, 0) as usize;
        if !(4..=4 + BODY_MAX).contains(&len) {
            return Err(ErrorKind::InvalidData.into());
        }
        if self.held.len() < 4 + len {
            return Ok(None);
        }
        let whole: Vec<u8> = self.held.drain(..4 + len).collect();
        let body = &whole[8..];
        Ok(Some(match (&whole[4..8], body.len()) {
            (b"HELO", HELLO_BODY) => {
                Said::Hello(Hello::read(body.try_into().map_err(io::Error::other)?))
            }
            (b"PING", 8..) => Said::Ping(body[..8].try_into().map_err(io::Error::other)?),
            (b"QUIT", _) => Said::Quit,
            _ => Said::Other,
        }))
    }

    /// `more` follows `body` in the same record.
    pub fn send(&mut self, tag: &[u8; 4], body: &[u8], more: &[u8]) -> io::Result<()> {
        if self.broken {
            return Err(ErrorKind::BrokenPipe.into());
        }
        let sent = self
            .write(&record(tag, body, more.len()))
            .and_then(|()| self.write(more));
        self.broken = sent.is_err();
        sent
    }

    fn write(&self, mut bytes: &[u8]) -> io::Result<()> {
        let mut end = Instant::now() + STALL;
        while !bytes.is_empty() {
            match send(&self.stream, bytes, SendFlags::DONTWAIT) {
                Ok(n) => {
                    bytes = &bytes[n..];
                    end = Instant::now() + STALL;
                    continue;
                }
                Err(Errno::AGAIN | Errno::INTR) => {}
                Err(e) => return Err(e.into()),
            }
            let end = self.last.map_or(end, |last| last.min(end));
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || (self.stop.is_set() && self.last.is_none()) {
                return Err(ErrorKind::TimedOut.into());
            }
            self.ready(PollFlags::OUT, left)?;
        }
        Ok(())
    }

    /// Tells why it ends. The PC may be gone, and then nobody has to know.
    pub fn done(&mut self, why: &str) {
        if self.stop.is_set() {
            self.last = Some(Instant::now() + LAST);
        }
        let _ = self.send(b"DONE", why.as_bytes(), &[]);
    }
}

impl Drop for Pc<'_> {
    /// Waits a moment until the PC has read everything: closing before could cost it the end.
    fn drop(&mut self) {
        let end = Instant::now() + LAST;
        if shutdown(&self.stream, Shutdown::Write).is_err() {
            return;
        }
        loop {
            self.held.clear();
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || self.hear(left).is_err() {
                return;
            }
        }
    }
}
