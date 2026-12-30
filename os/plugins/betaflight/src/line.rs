//! The serial line to the flight controller.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::AsFd;
use std::path::Path;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::fs::{open, Mode, OFlags};
use rustix::termios::{
    ioctl_tiocexcl, ioctl_tiocnxcl, speed, tcgetattr, tcsetattr, ControlModes, OptionalActions,
};

use crate::msp::{request, Reader, Reply};

const PATIENCE: Duration = Duration::from_millis(500);
/// So long nothing comes: then no late answer is on its way.
const QUIET: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fault {
    /// The cable is out, or it was switched off.
    Gone,
    Silent,
    Refused,
    /// The answer makes no sense.
    Strange,
}

impl Fault {
    pub fn text(self) -> &'static str {
        match self {
            Fault::Gone => "Flight controller disconnected",
            Fault::Silent => "Flight controller not responding",
            Fault::Refused => "Rejected by flight controller",
            Fault::Strange => "Invalid response from flight controller",
        }
    }
}

pub struct Line {
    file: File,
    reader: Reader,
    /// An answer did not come: it may still.
    late: bool,
}

impl Line {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = File::from(open(path, flags, Mode::empty())?);
        let mut how = tcgetattr(&file)?;
        how.make_raw();
        how.control_modes |= ControlModes::CLOCAL | ControlModes::CREAD;
        how.set_speed(speed::B115200)?;
        tcsetattr(&file, OptionalActions::Now, &how)?;
        // nobody else talks in between
        ioctl_tiocexcl(&file)?;
        Ok(Line {
            file,
            reader: Reader::default(),
            late: false,
        })
    }

    pub fn ask(&mut self, command: u8, payload: &[u8]) -> Result<Vec<u8>, Fault> {
        self.ask_for(command, payload, PATIENCE)
    }

    /// Asks once: what changes something is never sent twice.
    pub fn ask_for(
        &mut self,
        command: u8,
        payload: &[u8],
        patience: Duration,
    ) -> Result<Vec<u8>, Fault> {
        let end = Instant::now() + patience;
        self.empty(end)?;
        self.send(&request(command, payload), end)?;
        // answers have no numbers: the next one could be this one's
        self.late = true;
        let answer = self.answer(command, end)?;
        self.late = false;
        answer
    }

    /// An answer that came too late is not the one to the next question.
    fn empty(&mut self, end: Instant) -> Result<(), Fault> {
        loop {
            if self.read()?.is_some() {
                // one that talks without a pause cannot be asked
                if Instant::now() >= end {
                    return Err(Fault::Silent);
                }
                continue;
            }
            let quiet = end.min(Instant::now() + QUIET);
            if !self.late || self.wait(PollFlags::IN, quiet) == Err(Fault::Silent) {
                self.reader.clear();
                return Ok(());
            }
        }
    }

    /// The outer fault: none came.
    fn answer(&mut self, command: u8, end: Instant) -> Result<Result<Vec<u8>, Fault>, Fault> {
        loop {
            self.wait(PollFlags::IN, end)?;
            let all = self.read()?.unwrap_or_default();
            let reply = all.into_iter().find(|r| r.command == command);
            match reply {
                Some(Reply {
                    well: true,
                    payload,
                    ..
                }) => return Ok(Ok(payload)),
                Some(_) => return Ok(Err(Fault::Refused)),
                None => {}
            }
        }
    }

    /// For its command line, which is text: nothing of an earlier answer is left before it.
    pub fn say(&mut self, text: &[u8], patience: Duration) -> Result<(), Fault> {
        self.send(text, Instant::now() + patience)
    }

    pub fn quiet(&mut self) -> Result<(), Fault> {
        self.empty(Instant::now() + PATIENCE)
    }

    /// The next piece of text, as it comes.
    pub fn hear(&mut self, patience: Duration) -> Result<Vec<u8>, Fault> {
        let end = Instant::now() + patience;
        loop {
            self.wait(PollFlags::IN, end)?;
            if let Some(bytes) = self.bytes()? {
                return Ok(bytes);
            }
        }
    }

    fn send(&mut self, mut bytes: &[u8], end: Instant) -> Result<(), Fault> {
        while !bytes.is_empty() {
            match self.file.write(bytes) {
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => self.wait(PollFlags::OUT, end)?,
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return Err(Fault::Gone),
            }
        }
        Ok(())
    }

    fn wait(&self, what: PollFlags, end: Instant) -> Result<(), Fault> {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Fault::Silent);
        }
        let left = Timespec {
            tv_sec: left.as_secs() as i64,
            tv_nsec: left.subsec_nanos().into(),
        };
        let mut one = [PollFd::from_borrowed_fd(self.file.as_fd(), what)];
        match poll(&mut one, Some(&left)) {
            Ok(0) => Err(Fault::Silent),
            Ok(_) | Err(rustix::io::Errno::INTR) => Ok(()),
            Err(_) => Err(Fault::Gone),
        }
    }

    /// The whole replies in what is there now. Nothing to read is no fault, an end is.
    fn read(&mut self) -> Result<Option<Vec<Reply>>, Fault> {
        Ok(self.bytes()?.map(|bytes| self.reader.feed(&bytes)))
    }

    fn bytes(&mut self) -> Result<Option<Vec<u8>>, Fault> {
        let mut bytes = [0; 512];
        match self.file.read(&mut bytes) {
            Ok(0) => Err(Fault::Gone),
            Ok(n) => Ok(Some(bytes[..n].into())),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {
                Ok(None)
            }
            Err(_) => Err(Fault::Gone),
        }
    }
}

impl Drop for Line {
    /// Without this it can stay closed to others for as long as the port is there.
    fn drop(&mut self) {
        if let Err(e) = ioctl_tiocnxcl(&self.file) {
            // the port went first
            eprintln!("giving the serial line back: {e}");
        }
    }
}

#[cfg(test)]
#[path = "line_tests.rs"]
mod tests;
