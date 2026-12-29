//! One plugin's program, while it runs.

use std::ffi::OsString;
use std::io::{self, BufReader, PipeReader};
use std::net::Shutdown;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::SyncSender;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{kill_process_group, waitid, Pid, Signal, WaitId, WaitIdOptions};
use tg_plugin::wire::{self, ToCore, ToPlugin};

use crate::family;
use crate::limit::{self, Limit};

/// A plugin that does not take its messages must not hold up the core.
const SEND: Duration = Duration::from_millis(100);
const COLLECT: Duration = Duration::from_millis(500);
/// For the last lines of a plugin that is gone.
const LAST_LINES: Duration = Duration::from_millis(100);

/// From the run with this number; `None`: it is gone.
pub type Heard = (u64, Option<ToCore>);

pub struct Program {
    pub file: PathBuf,
    pub args: Vec<String>,
    /// On it and on everything it starts, see [`family`].
    pub mark: OsString,
}

/// Where a plugin's errors go.
pub struct Errors<'a> {
    pub id: &'a str,
    /// The log, for when the core is gone: a plugin still clears up then, and says so.
    pub file: &'a Path,
}

pub struct Running {
    pub run: u64,
    pub heard: Instant,
    /// It was told to stop, and must be gone by then.
    pub stop_by: Option<Instant>,
    /// It was ended by force, and is gone soon.
    pub killed: bool,
    child: Child,
    mark: OsString,
    to: UnixStream,
    /// Reads its errors.
    errors: Option<JoinHandle<()>>,
}

/// What a plugin and its programs print goes through us, a limited number of lines. Never straight into the log: only we know
/// when that is full.
pub fn read_errors(id: String, from: PipeReader) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let mut limit = Limit::new(Instant::now());
        limit::lines(BufReader::new(from), |line| limit.say(&id, line));
        limit::tell_missed(&id, limit.missed());
    })
}

pub fn last_lines(errors: &JoinHandle<()>) {
    let by = Instant::now() + LAST_LINES;
    while !errors.is_finished() && Instant::now() < by {
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Whether it ended well. One that is stuck in a driver does not even end by force: the core goes on without it, and it is
/// collected when it does end.
pub fn collect(mut child: Child) -> bool {
    let by = Instant::now() + COLLECT;
    while Instant::now() < by {
        match child.try_wait() {
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            ended => return ended.is_ok_and(|s| s.is_some_and(|s| s.success())),
        }
    }
    eprintln!("program {} does not end, not even by force", child.id());
    std::thread::spawn(move || child.wait());
    false
}

impl Running {
    pub fn launch(
        program: &Program,
        score: Option<i32>,
        errors: Option<Errors>,
        run: u64,
        first: &ToPlugin,
        tell: SyncSender<Heard>,
    ) -> io::Result<Self> {
        let (to, theirs) = UnixStream::pair()?;
        to.set_write_timeout(Some(SEND))?;
        let mut from = BufReader::new(to.try_clone()?);
        let mut command = Command::new(&program.file);
        let mut lines = None;
        if let Some(errors) = errors {
            let (from, theirs) = io::pipe()?;
            command.env(wire::LOG, errors.file).stderr(theirs);
            lines = Some((errors.id.to_string(), from));
        }
        if let Some(score) = score {
            command.env(wire::SCORE, score.to_string());
        }
        let child = command
            .args(&program.args)
            .env_remove("LD_PRELOAD")
            .env(wire::MARK, &program.mark)
            .stdin(Stdio::from(OwnedFd::from(theirs)))
            .stdout(Stdio::null())
            .process_group(0)
            .spawn()?;
        let mut running = Running {
            run,
            heard: Instant::now(),
            stop_by: None,
            killed: false,
            child,
            mark: program.mark.clone(),
            to,
            errors: lines.map(|(id, from)| read_errors(id, from)),
        };
        running.send(first);
        std::thread::spawn(move || loop {
            let message = wire::read::<ToCore>(&mut from).unwrap_or_else(|e| {
                eprintln!("plugin run {run}: {e}");
                None
            });
            let last = message.is_none();
            if tell.send((run, message)).is_err() || last {
                return;
            }
        });
        Ok(running)
    }

    /// One that cannot take a message is ended; the reader then says that it is gone.
    pub fn send(&mut self, message: &ToPlugin) {
        if let Err(e) = wire::write(&mut self.to, message) {
            eprintln!("plugin run {}: {e}", self.run);
            self.kill();
        }
    }

    pub fn kill(&mut self) {
        self.killed = true;
        self.kill_group();
        // the reader ends even when a program of the plugin's still holds the other side
        if let Err(e) = self.to.shutdown(Shutdown::Both) {
            eprintln!("plugin run {}: {e}", self.run);
        }
    }

    /// It and the programs that stayed in its group
    fn kill_group(&self) {
        match kill_process_group(Pid::from_child(&self.child), Signal::KILL) {
            // the second is how a Mac says that all of them have ended
            Ok(()) | Err(Errno::SRCH | Errno::PERM) => {}
            Err(e) => eprintln!("plugin run {}: {e}", self.run),
        }
    }

    /// Whether it ended well. It has let go of the core already, so it is about to end or never will. Nothing it started
    /// is left afterwards.
    pub fn end(self) -> bool {
        // not collected yet, so its number, which is its group's too, cannot belong to another program
        let ended = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG;
        for _ in 0..20 {
            match waitid(WaitId::Pid(Pid::from_child(&self.child)), ended) {
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                _ => break,
            }
        }
        self.kill_group();
        let well = collect(self.child);
        family::end(&self.mark);
        if let Some(errors) = &self.errors {
            last_lines(errors);
        }
        well
    }
}
