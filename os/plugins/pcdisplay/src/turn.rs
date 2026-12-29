//! PC Display's program, one at a time. Nothing here waits, except the end of all: its end can take longer than the core
//! lets a function of a plugin take.

use std::fs;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tg_screen::{Bridge, Program};

use crate::request::Request;

const STARTS_IN: Duration = Duration::from_secs(8);

enum State {
    Nothing,
    Runs(Running),
    Ends(JoinHandle<()>),
}

struct Running {
    program: Program,
    begun: Instant,
    ready: bool,
    serves: bool,
}

pub struct Turn {
    bridge: Bridge,
    state: State,
    next: Option<Request>,
}

impl Turn {
    pub fn new(bridge: Bridge) -> Self {
        Turn {
            bridge,
            state: State::Nothing,
            next: None,
        }
    }

    /// The newest request wins, as it does without us.
    pub fn want(&mut self, request: Request) {
        self.end();
        self.next = Some(request);
    }

    pub fn end(&mut self) {
        self.next = None;
        self.state = match std::mem::replace(&mut self.state, State::Nothing) {
            State::Runs(running) => State::Ends(thread::spawn(move || drop(running))),
            other => other,
        };
    }

    /// Goes on. The reason when a picture ended that nobody ended on purpose.
    pub fn step(&mut self, owner: &str) -> Option<String> {
        let ended = match &mut self.state {
            State::Nothing => None,
            State::Ends(ending) if !ending.is_finished() => return None,
            State::Ends(_) => {
                self.state = State::Nothing;
                None
            }
            State::Runs(running) => match running.look(&self.bridge) {
                Ok(true) => return None,
                Ok(false) => {
                    self.state = State::Nothing;
                    None
                }
                Err(why) => {
                    self.end();
                    Some(why)
                }
            },
        };
        if let (State::Nothing, Some(request)) = (&self.state, self.next.take()) {
            match self.bridge.start(owner, request.args()) {
                Ok(program) => {
                    self.state = State::Runs(Running {
                        program,
                        begun: Instant::now(),
                        ready: false,
                        serves: false,
                    })
                }
                Err(why) => return Some(why),
            }
        }
        ended
    }

    pub fn is_wanted(&self) -> bool {
        self.next.is_some() || matches!(self.state, State::Runs(_))
    }

    /// Also while it ends: the lock is ours until then.
    pub fn has_screen(&self) -> bool {
        self.next.is_some() || !matches!(self.state, State::Nothing)
    }

    /// The program takes connections.
    pub fn waits(&self) -> bool {
        matches!(&self.state, State::Runs(r) if r.ready)
    }

    pub fn serves(&self) -> bool {
        matches!(&self.state, State::Runs(r) if r.serves)
    }

    /// Everything, now.
    pub fn finish(self) {
        self.bridge.hurry();
        if let State::Ends(ending) = self.state {
            if ending.join().is_err() {
                eprintln!("the end of PC Display's program crashed");
            }
        }
    }
}

impl Running {
    /// `false`: it ended as it should, by Back or because the PC left.
    fn look(&mut self, bridge: &Bridge) -> Result<bool, String> {
        if let Some(status) = self.program.look() {
            return match status.success() {
                true => Ok(false),
                false if self.ready => Err("Video interrupted".into()),
                false => Err("Display error".into()),
            };
        }
        self.ready |= self.program.is_ready();
        if !self.ready {
            return match self.begun.elapsed() > STARTS_IN {
                true => Err("Display error".into()),
                false => Ok(true),
            };
        }
        // what it writes for Home (`status_write`)
        let said = fs::read_to_string(bridge.folder().join("status")).unwrap_or_default();
        self.serves = said.lines().any(|l| l == "value=Serving a PC");
        Ok(true)
    }
}
