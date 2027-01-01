//! The program that switches DJI's radio off (rest.rs) is started, watched and ended here. When, and what is asked: home-pages, dji_off.rs.
//! Without the file `data/home/dji_cut` nothing of it runs.
//!
//! The link comes back when the user leaves Home for DJI's picture or opens a page of DJI's, when a receiver or anything else is asked
//! for (the program sees that by itself), when Home ends, and after 10 minutes. If the program was killed, it is started once more
//! to put the radio back, also by the next Home.

use std::fs::{self, File, TryLockError};
use std::io::ErrorKind;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use home_pages::dji_off::{request, End, LOCK, NOTE, REQUEST, SWITCH};
use home_pages::home::Place;
use home_pages::notes;
use home_pages::receive::Doing;
use home_ui::{child, tg};

use crate::rest::REST_ARG;
use crate::App;

const LOOK_MS: i64 = 1000;
const TRIES: u32 = 3;
const NOT_BACK: &str = "DJI radio not responding. Restart the goggles";

/// Another one still has it, such as that of the Home before this one, which puts the radio back by itself
fn is_at_it(lock: &Path) -> bool {
    File::open(lock).is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

#[derive(Default)]
pub(crate) struct Runs {
    child: Option<Child>,
    /// It is told to put the radio back
    told: bool,
    /// How often it was put back for one that was killed
    tries: u32,
    next: i64,
}

impl App {
    /// Whether it runs. If not, the log says why
    fn dji_off_start(&mut self, what: &str) -> bool {
        let Some(boot) = self.radio.as_ref().map(|r| r.boot().to_owned()) else { return false };
        let mut command = Command::new(tg::installed("mods/home/bin/home"));
        command.args([REST_ARG, what]).arg(&self.places.root).arg("/").arg(boot);
        // not ended together with us: it has to put the radio back
        match command.stdin(Stdio::null()).process_group(0).spawn() {
            Ok(child) => {
                (self.dji_off.child, self.dji_off.told) = (Some(child), what != "off");
                self.receive.link_end.is_off = true;
                self.receive.listened = Some(self.now);
                true
            }
            Err(why) => {
                tg::log('E', &format!("DJI's radio, {what}: {why}"));
                false
            }
        }
    }

    pub(crate) fn dji_off_begins(&mut self, losses: i32) {
        let Some(boot) = self.radio.as_ref().map(|r| r.boot().to_owned()) else { return };
        if self.dji_off.child.is_some() {
            return;
        }
        let asked = notes::store(&self.places.root.join(REQUEST), &request(&boot, losses));
        if let Err(why) = &asked {
            tg::log('W', &format!("{REQUEST}: {why}"));
        }
        if asked.is_ok() && self.dji_off_start("off") {
            tg::log('I', "DJI's link is ended by the user");
            self.say("Ending DJI link");
        } else {
            self.receive.link_end_failed();
            self.say("Link not ended");
        }
    }

    /// The program puts DJI's radio back
    pub(crate) fn dji_off_ends(&mut self) {
        let Some(child) = self.dji_off.child.as_ref().filter(|_| !self.dji_off.told) else { return };
        self.dji_off.told = true;
        match fs::remove_file(self.places.root.join(REQUEST)) {
            Err(why) if why.kind() != ErrorKind::NotFound => {
                tg::log('W', &format!("{REQUEST}: {why}"));
                child::end(child);
            }
            _ => {}
        }
    }

    /// DJI's own screen, a receiver or a scan needs the radio. The switch asks for nothing before it is there again
    fn needs_radio(&self) -> bool {
        self.screen.is_none() || self.receive.doing != Doing::Idle || matches!(self.place, Place::Dji | Place::DjiPair | Place::DjiAsk)
    }

    fn dji_off_ended(&mut self) {
        let Some(child) = &mut self.dji_off.child else { return };
        let end = match child.try_wait() {
            Ok(None) => {
                self.receive.listened = Some(self.now);
                return;
            }
            Ok(Some(status)) => End::of(status.code()),
            Err(why) => {
                tg::log('E', &format!("DJI's radio: {why}"));
                None
            }
        };
        self.dji_off.child = None;
        self.receive.link_end.is_off = false;
        tg::log('I', &format!("DJI's radio: {end:?}"));
        match end {
            Some(End::Back) => {
                self.dji_off.tries = 0;
                self.say("DJI link on");
            }
            Some(End::Refused) => {
                self.receive.link_end_failed();
                self.say("Link not ended: drone state changed");
            }
            Some(End::Failed) => self.say("Link not ended"),
            Some(End::NotBack) => {
                self.dji_off.tries = TRIES;
                self.say(NOT_BACK);
            }
            // killed: the note is there, if it had begun
            None => self.dji_off.next = self.now,
        }
        self.dirty = true;
    }

    /// A program that was killed, or both it and Home
    fn dji_off_left(&mut self) {
        let Some(radio) = &self.radio else { return };
        let noted = notes::beginning(&self.places.root.join(NOTE), 80).is_some_and(|text| text.trim() == radio.boot());
        if !noted || self.dji_off.tries >= TRIES || is_at_it(&self.places.root.join(LOCK)) {
            return;
        }
        self.dji_off.tries += 1;
        tg::log('W', "DJI's radio was left off: it is put back");
        self.dji_off_start("back");
    }

    pub(crate) fn dji_off_tick(&mut self) {
        self.dji_off_ended();
        if self.dji_off.child.is_some() {
            if self.needs_radio() {
                self.dji_off_ends();
            }
            return;
        }
        if (self.dji_off.next - LOOK_MS..self.dji_off.next).contains(&self.now) {
            return;
        }
        self.dji_off.next = self.now + LOOK_MS;
        self.receive.link_end.may = notes::beginning(&self.places.root.join(SWITCH), 15).is_some_and(|text| text.trim() == "on");
        self.dji_off_left();
    }
}
