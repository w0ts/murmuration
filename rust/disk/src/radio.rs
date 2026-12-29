//! One round after the other: look, step, write

use std::fs::DirBuilder;
use std::io::{self, ErrorKind};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

use home_radio::{Channel, Choice, Link, Look, Next, Pending, Rx, Step, Stop, Switch};

use crate::look::{Files, Place};
use crate::text::{first_line, read};
use crate::want;

pub struct Radio {
    files: Files,
    /// Only while a request is being written there is none
    switch: Option<Switch>,
}

impl Radio {
    /// `root`: /data/tinkerglass. `boot`: the file with this power-on's id. What runs already goes on
    pub fn open(root: &Path, boot: &Path, places: &[Place], link: Link, now: i64) -> io::Result<Self> {
        let boot = first_line(&read(boot, 64)?).to_owned();
        if boot.is_empty() {
            return Err(ErrorKind::InvalidData.into());
        }
        let files = Files { root: root.into(), boot, places: places.to_vec() };
        match DirBuilder::new().mode(0o771).create(root.join("run/radio")) {
            Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(e),
            _ => {}
        }
        let look = files.look(link, now);
        let step = Switch::begin(want::load(&files.of("want"), &files.boot, places), &look);
        let mut radio = Self { files, switch: None };
        radio.carry_out(step);
        Ok(radio)
    }

    pub fn switch(&self) -> &Switch {
        self.switch.as_ref().expect("every request is answered at once")
    }

    fn take(&mut self) -> Switch {
        self.switch.take().expect("every request is answered at once")
    }

    fn carry_out(&mut self, step: Step) {
        match step {
            Step::Stay(switch) => self.switch = Some(switch),
            Step::Write(pending) => drop(self.write(*pending)),
        }
    }

    fn write(&mut self, pending: Pending) -> io::Result<()> {
        let request = pending.request();
        if request.forgets_the_end() {
            // What an earlier start left behind says nothing about this one. When it cannot be taken away, nothing can be written either
            for name in ["left", "why"] {
                let _ = std::fs::remove_file(self.files.of(name));
            }
        }
        let done = want::store(&self.files.of("want"), &self.files.boot, &self.files.places, request, self.files.goes_straight_on());
        self.switch = Some(pending.answered(done.is_ok()));
        done
    }

    pub fn moved(&mut self, to: Channel) {
        self.switch = Some(self.take().moved(to));
    }

    pub fn look(&self, link: Link, now: i64) -> Look {
        self.files.look(link, now)
    }

    pub fn source(&self, rx: Rx) -> &'static str {
        self.files.places[rx.0].source
    }

    pub fn boot(&self) -> &str {
        &self.files.boot
    }

    pub fn says_armed(&self) -> bool {
        self.files.says_armed()
    }

    /// Some ten times a second. `again`: one that has crashed is asked for once more
    pub fn round(&mut self, look: &Look, again: bool) {
        let step = self.take().step(look, again);
        self.carry_out(step);
    }

    /// None: refused, something says armed or nobody can tell
    pub fn choose(&mut self, next: Next, look: &Look) -> Option<io::Result<()>> {
        let choice = self.take().choose(next, look);
        self.carry(choice)
    }

    fn carry(&mut self, choice: Choice) -> Option<io::Result<()>> {
        match choice {
            Choice::Ask(pending) => Some(self.write(*pending)),
            Choice::Refused(switch) => {
                self.switch = Some(switch);
                None
            }
        }
    }

    /// None: what is asked for is neither a scan nor a look
    pub fn stop_listening(&mut self, now: i64) -> Option<io::Result<()>> {
        let choice = self.take().stop_listening(now);
        self.carry(choice)
    }

    pub fn stop(&mut self, stop: Stop<'_>, now: i64) -> io::Result<()> {
        let pending = self.take().stop(stop, now);
        self.write(pending)
    }
}
