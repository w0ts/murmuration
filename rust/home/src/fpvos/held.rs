//! The air unit's power and bandwidth are fpvOS's session's alone. It is asked over its socket, one line for each question
//! (include/fpvos_power_ask.h there). In Home's round, and never waited for.

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::{fs::File, process};

use home_ui::socket;

use super::power::{self, Shown};

const SOCKET: &str = "run/fpvos/link.sock";
const LOOK_MS: i64 = 1000;
/// While it is being saved
const SAVING_MS: i64 = 200;
/// No first line by then: the choice counts as not taken
const ANSWER_MS: i64 = 1000;
/// So long is said why a choice was not taken
const SAID_MS: i64 = 5000;
const LINE: usize = 128;

const NOT_ACCEPTED: &str = "Not accepted by fpvOS";
const NO_UNIT: &str = "No VTX linked";
const OFF: &str = "fpvOS off";
const CHANGED: &str = "Changed meanwhile";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum What {
    Power,
    Width,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Unit {
    #[default]
    None,
    Linked,
    Lost,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kept {
    /// Nobody chose it
    #[default]
    Never,
    Saving,
    Saved,
    NotSaved,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub unit: Unit,
    /// Empty: none
    pub address: String,
    pub mw: u32,
    pub mw_kept: Kept,
    pub mhz: u32,
    pub mhz_kept: Kept,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Seen {
    /// No session
    #[default]
    Off,
    /// There is one, and it says nothing
    Silent,
    Is(State),
}

/// A value over the one that was seen. In fpvOS's numbers
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub what: What,
    /// The air unit's address. Of the bandwidth: empty
    pub unit: String,
    pub shown: u32,
    pub wanted: u32,
}

/// One question. Without a line nobody has taken it yet
struct Call {
    line: Option<UnixStream>,
    text: String,
    /// `None`: what counts now
    choice: Option<Choice>,
    since: i64,
    got: Vec<u8>,
}

enum Answer {
    Later,
    Line(String),
    /// It closed without one, or not in time
    Nothing,
    /// There is no session
    Nobody,
}

pub struct Held {
    socket: PathBuf,
    asker: u32,
    number: u32,
    call: Option<Call>,
    /// Chosen while another one waits for its answer, the last one of each kind
    next: Vec<Choice>,
    /// As the session said it
    seen: Seen,
    said: [Option<(&'static str, i64)>; 2],
    look_at: i64,
    /// One silent look is no news: the session may have been busy
    misses: u32,
}

fn asker() -> u32 {
    let mut bytes = [0; 4];
    let read = File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes));
    if read.is_ok() { u32::from_ne_bytes(bytes) } else { process::id() }.max(1)
}

fn whole(text: &str) -> Option<u32> {
    let is = !text.is_empty() && !(text.len() > 1 && text.starts_with('0')) && text.bytes().all(|b| b.is_ascii_digit());
    text.parse().ok().filter(|_| is)
}

fn kept(word: &str) -> Option<Kept> {
    Some(match word {
        "never" => Kept::Never,
        "saving" => Kept::Saving,
        "saved" => Kept::Saved,
        "notsaved" => Kept::NotSaved,
        _ => return None,
    })
}

/// "1 state linked 0a1b2c3d 501 saved 20 saved"
fn state(line: &str) -> Option<State> {
    let words: Vec<&str> = line.split(' ').collect();
    let ["1", "state", unit, address, mw, mw_kept, mhz, mhz_kept] = words[..] else { return None };
    let mhz = whole(mhz).filter(|n| power::is_width(*n))?;
    let state = State { mhz, mhz_kept: kept(mhz_kept)?, ..State::default() };
    let unit = match unit {
        "none" => return ([address, mw, mw_kept] == ["-", "0", "-"]).then_some(state),
        "linked" => Unit::Linked,
        "lost" => Unit::Lost,
        _ => return None,
    };
    let is_address = address.len() == 8 && address.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let mw = whole(mw).filter(|n| is_address && power::is_level(*n))?;
    Some(State { unit, address: address.into(), mw, mw_kept: kept(mw_kept)?, ..state })
}

impl Call {
    fn step(&mut self, socket: &Path, now: i64) -> Answer {
        let late = if now - self.since >= ANSWER_MS { Answer::Nothing } else { Answer::Later };
        if self.line.is_none() {
            let mut line = match socket::call(socket) {
                Ok(line) => line,
                // as many wait there as can
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => return late,
                Err(_) => return Answer::Nobody,
            };
            // it is new, and a line is short: a part of it is none
            if line.write(self.text.as_bytes()).ok() != Some(self.text.len()) {
                return Answer::Nobody;
            }
            self.line = Some(line);
        }
        let Some(line) = &mut self.line else { return late };
        let mut bytes = [0; LINE];
        let ends = match line.read(&mut bytes) {
            Ok(0) => true,
            Ok(n) => {
                self.got.extend_from_slice(&bytes[..n]);
                false
            }
            Err(e) => !matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted),
        };
        match self.got.iter().position(|b| *b == b'\n') {
            Some(end) => Answer::Line(String::from_utf8_lossy(&self.got[..end]).into_owned()),
            None if ends || self.got.len() >= LINE => Answer::Nothing,
            None => late,
        }
    }
}

impl Held {
    pub fn new(root: &Path) -> Self {
        Self { socket: root.join(SOCKET), asker: asker(), number: 0, call: None, next: vec![], seen: Seen::Off, said: [None; 2], look_at: 0, misses: 0 }
    }

    /// As the rows show it: what was chosen last is there already, until the session says no
    pub fn shown(&self) -> Shown {
        let mut seen = self.seen.clone();
        let asked = self.call.as_ref().and_then(|c| c.choice.as_ref());
        if let Seen::Is(state) = &mut seen {
            asked.into_iter().chain(&self.next).for_each(|c| state.takes(c));
        }
        Shown { seen, said: self.said.map(|said| said.map_or("", |(text, _)| text)) }
    }

    pub fn choose(&mut self, choice: Choice, now: i64) {
        self.said[choice.what as usize] = None;
        if self.call.as_ref().is_some_and(|c| c.choice.is_some()) {
            // what waited of the same kind was seen, and never asked for: this one goes over the one before it
            let shown = self.next.iter().find(|n| (n.what, &n.unit) == (choice.what, &choice.unit)).map_or(choice.shown, |n| n.shown);
            self.next.retain(|n| n.what != choice.what);
            self.next.push(Choice { shown, ..choice });
        } else {
            self.ask(choice, now);
        }
        self.step(now);
    }

    fn ask(&mut self, choice: Choice, now: i64) {
        self.number += 1;
        let (asker, number, Choice { unit, shown, wanted, .. }) = (self.asker, self.number, &choice);
        let text = match choice.what {
            What::Power => format!("1 power {asker:08x} {number} {unit} {shown} {wanted}\n"),
            What::Width => format!("1 width {asker:08x} {number} {shown} {wanted}\n"),
        };
        self.call = Some(Call { line: None, text, choice: Some(choice), since: now, got: vec![] });
    }

    /// Whether something else is to be shown
    pub fn step(&mut self, now: i64) -> bool {
        let was = self.shown();
        self.said.iter_mut().for_each(|s| *s = s.filter(|(_, since)| now - since < SAID_MS));
        if self.call.is_none() && now >= self.look_at {
            self.call = Some(Call { line: None, text: "1 get\n".into(), choice: None, since: now, got: vec![] });
        }
        if let Some(mut call) = self.call.take() {
            match call.step(&self.socket, now) {
                Answer::Later => self.call = Some(call),
                answer => {
                    // closed before anything is said about it: a choice that was not taken by then is not taken any more
                    let choice = call.choice.take();
                    drop(call);
                    match choice {
                        Some(choice) => self.answered(&choice, &answer, now),
                        None => self.looked(&answer, now),
                    }
                }
            }
        }
        self.shown() != was
    }

    fn looked(&mut self, answer: &Answer, now: i64) {
        let state = if let Answer::Line(line) = answer { state(line) } else { None };
        self.misses = if state.is_some() { 0 } else { self.misses + 1 };
        self.seen = match (answer, state) {
            (Answer::Nobody, _) => Seen::Off,
            (_, Some(state)) => Seen::Is(state),
            _ if self.misses < 2 && self.seen != Seen::Off => return self.look_again(now),
            _ => Seen::Silent,
        };
        self.look_again(now);
    }

    fn look_again(&mut self, now: i64) {
        let is_saving = matches!(&self.seen, Seen::Is(s) if s.mw_kept == Kept::Saving || s.mhz_kept == Kept::Saving);
        self.look_at = now + if is_saving { SAVING_MS } else { LOOK_MS };
    }

    fn answered(&mut self, choice: &Choice, answer: &Answer, now: i64) {
        let why = match answer {
            Answer::Line(line) if line == "1 taken" => None,
            Answer::Line(line) if line == "1 refused none" => Some(NO_UNIT),
            // another air unit has linked since
            Answer::Line(line) if line == "1 refused other" => Some(CHANGED),
            Answer::Nobody => Some(OFF),
            _ => Some(NOT_ACCEPTED),
        };
        if let Some(why) = why {
            self.said[choice.what as usize] = Some((why, now));
            // chosen over this one
            self.next.retain(|n| n.what != choice.what);
            self.look_at = now;
        } else {
            if let Seen::Is(state) = &mut self.seen {
                state.takes(choice);
            }
            self.look_again(now);
        }
        if !self.next.is_empty() {
            let next = self.next.remove(0);
            self.ask(next, now);
        }
    }
}

impl State {
    fn takes(&mut self, c: &Choice) {
        match c.what {
            What::Power if c.unit == self.address => (self.mw, self.mw_kept) = (c.wanted, Kept::Saving),
            What::Power => {}
            What::Width => (self.mhz, self.mhz_kept) = (c.wanted, Kept::Saving),
        }
    }
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
