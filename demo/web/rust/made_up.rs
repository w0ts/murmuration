//! A page in a browser cannot start a program. The page itself plays those that Home starts (web/js/programs.js): each is at the other end of a
//! line. The first thing on it is what it is started with, a tab between the words; then it is what the pipes would be.
//! setup puts this file beside rust/ui/src/child.rs. SPDX-License-Identifier: AGPL-3.0-or-later

use std::io::{self, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, ExitStatus};
use std::rc::Rc;

use crate::contract::PATH_DATA_ROOT;
use crate::{socket, tg};

/// Our end, or a part of it
#[derive(Clone, Debug)]
pub struct End(Rc<UnixStream>);

impl Read for End {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        (&*self.0).read(bytes)
    }
}

impl Write for End {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// As a pipe of Rust's library, which is written to without being changed
impl Write for &End {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        (&*self.0).write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// As the one of Rust's library, as far as Home uses it
#[derive(Debug)]
pub struct Child {
    pub stdin: Option<End>,
    pub stdout: Option<End>,
    pub stderr: Option<io::Empty>,
    line: End,
    has_pipes: bool,
    over: bool,
}

impl Child {
    fn begin(command: &Command, has_pipes: bool) -> io::Result<Self> {
        let mut line = End(Rc::new(socket::call(&tg::path(&format!("{PATH_DATA_ROOT}/run/programs.sock")))?));
        let words: Vec<_> = std::iter::once(command.get_program()).chain(command.get_args()).map(|w| w.to_string_lossy()).collect();
        line.write_all(format!("{}\n", words.join("\t")).as_bytes())?;
        let pipe = has_pipes.then(|| line.clone());
        Ok(Self { stdin: pipe.clone(), stdout: pipe, stderr: None, line, has_pipes, over: false })
    }

    /// The programs that the page plays have no numbers
    pub fn id(&self) -> u32 {
        0
    }

    /// It has ended when our pipes to it are closed, or when it has hung up and all that it said is read
    pub fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.over |= (self.has_pipes && self.stdin.is_none()) || self.has_hung_up();
        Ok(self.over.then(|| ExitStatus::from_raw(0)))
    }

    pub fn kill(&mut self) -> io::Result<()> {
        self.over = true;
        self.tell("kill\n");
        Ok(())
    }

    pub fn wait(&mut self) -> io::Result<ExitStatus> {
        self.over = true;
        Ok(ExitStatus::from_raw(0))
    }

    fn has_hung_up(&self) -> bool {
        let mut byte = 0u8;
        // SAFETY: an open socket, and room for the one byte, which stays unread
        unsafe { libc::recv(self.line.0.as_raw_fd(), (&raw mut byte).cast(), 1, libc::MSG_PEEK) == 0 }
    }

    fn tell(&self, what: &str) {
        // it may have ended by itself
        let _ = self.line.clone().write_all(what.as_bytes());
    }
}

pub fn start(command: &mut Command) -> io::Result<Child> {
    Child::begin(command, true)
}

pub fn start_with_us(command: &mut Command) -> io::Result<Child> {
    Child::begin(command, false)
}

/// The page draws what lies over the room
pub fn give_picture(command: &mut Command) -> &mut Command {
    command
}

pub fn end(child: &Child) {
    child.tell("end\n");
}

pub fn end_later(child: &Child) {
    child.tell("end later\n");
}

pub fn end_after_receiver(child: &Child) {
    end_later(child);
}
