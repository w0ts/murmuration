//! The core's side: starts the guard while its switch is there, and starts it again when it ends.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, io};

use rustix::process::{kill_process, Pid, Signal};

/// Off without this file.
pub const SWITCH: &str = "config/receiver_guard";
const LOOK: Duration = Duration::from_secs(1);
const SOONEST: Duration = Duration::from_secs(1);
const LATEST: Duration = Duration::from_secs(60);

pub struct Keeper {
    root: PathBuf,
    switch: PathBuf,
    child: Option<Child>,
    looked: Option<Instant>,
    next: Instant,
    wait: Duration,
}

impl Keeper {
    /// `home`: `data/tinkerglass` in `root`.
    pub fn new(root: &Path, home: &Path) -> Self {
        Keeper {
            root: root.into(),
            switch: home.join(SWITCH),
            child: None,
            looked: None,
            next: Instant::now(),
            wait: SOONEST,
        }
    }

    /// Often: it looks once a second.
    pub fn step(&mut self) {
        let now = Instant::now();
        if self.looked.is_some_and(|t| now - t < LOOK) {
            return;
        }
        self.looked = Some(now);
        self.has_ended(now);
        let wanted = self.switch.exists();
        match &self.child {
            Some(child) if !wanted => {
                tell(kill_process(Pid::from_child(child), Signal::TERM).map_err(Into::into))
            }
            None if wanted && now >= self.next => {
                self.next = now + self.wait;
                self.wait = (self.wait * 2).min(LATEST);
                match self.start() {
                    Ok(child) => self.child = Some(child),
                    Err(e) => tell(Err(e)),
                }
            }
            _ => {}
        }
    }

    fn has_ended(&mut self, now: Instant) {
        let Some(child) = &mut self.child else { return };
        match child.try_wait() {
            Ok(None) if now > self.next + LATEST => self.wait = SOONEST,
            Ok(None) => {}
            Ok(Some(status)) => {
                eprintln!("the receiver guard ended ({status})");
                self.child = None;
            }
            Err(e) => tell(Err(e)),
        }
    }

    /// From the core's main thread: the guard ends with the thread that started it.
    fn start(&self) -> io::Result<Child> {
        Command::new(env::current_exe()?)
            .arg(super::GUARD)
            .arg(&self.root)
            .stdin(Stdio::null())
            .spawn()
    }
}

fn tell(result: io::Result<()>) {
    if let Err(e) = result {
        eprintln!("the receiver guard: {e}");
    }
}
