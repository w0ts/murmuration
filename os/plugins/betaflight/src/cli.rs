//! Betaflight's own command line, on the same serial line as MSP: for the full backup and its way back. While it is open the
//! flight controller cannot be armed. It is only left with a restart, `exit` (nothing is kept) or `save`.
//!
//! Outside of it some letters mean something else to Betaflight (`R` starts the update mode): so no text is sent before its
//! prompt was seen.

use std::time::{Duration, Instant};

use crate::line::{Fault, Line};

/// So long nothing comes, and it has stopped. A dump comes in one go.
const PATIENCE: Duration = Duration::from_secs(3);
/// The longest answer, a dump of everything, takes a second or two.
const LONGEST: Duration = Duration::from_secs(12);
const PROBE: Duration = Duration::from_millis(400);
/// It writes its memory first.
const SAVES: Duration = Duration::from_secs(8);
const PROMPT: &[u8] = b"\r\n# ";
/// A comment behind each command: its echo says that the command is done, without waiting for silence.
const MARK: &str = "#@";
const DONE: &[u8] = b"# #@\r\n\r\n# ";
/// Each command that went wrong says so, in every version.
const WRONG: &str = "###ERROR";
/// Its longest line, and none of it is run: what a pulled cable left there is rubbed out.
const RUB_OUT: [u8; 256] = [127; 256];
/// Outside of the command line this means nothing; inside it is an unknown command.
const NOTHING: &[u8] = b"!\n";

/// Whether the service was told to end.
type Ended = Box<dyn Fn() -> bool>;

pub struct Cli<'a> {
    line: &'a mut Line,
    is_ended: Ended,
}

/// How a `save` ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Saved {
    /// It said that it restarts, which comes after its memory is written.
    Yes,
    /// Nothing was kept.
    No,
    /// The line went before an answer.
    Unknown,
}

fn has(all: &[u8], what: &[u8]) -> bool {
    all.windows(what.len()).any(|w| w == what)
}

/// Whether a flight controller without answers waits in its command line: a cable came out while it was open.
pub fn is_open(line: &mut Line) -> Result<bool, Fault> {
    line.quiet()?;
    line.say(&RUB_OUT, PROBE)?;
    line.say(NOTHING, PROBE)?;
    let mut heard = vec![];
    match until(line, &mut heard, PROBE, &never, |h| h.ends_with(PROMPT)) {
        Ok(()) => Ok(true),
        Err(Fault::Silent) => Ok(false),
        Err(fault) => Err(fault),
    }
}

/// The way out of the command line is taken also after that.
fn never() -> bool {
    false
}

/// From what was heard after `save`. None: something more has to come. Its answer passes through a prompt by itself, so only
/// an error before one is a no.
fn save_ended(heard: &[u8]) -> Option<Saved> {
    match () {
        () if has(heard, b"Rebooting") => Some(Saved::Yes),
        () if has(heard, WRONG.as_bytes()) && heard.ends_with(PROMPT) => Some(Saved::No),
        () => None,
    }
}

fn until(
    line: &mut Line,
    heard: &mut Vec<u8>,
    patience: Duration,
    is_ended: &dyn Fn() -> bool,
    done: impl Fn(&[u8]) -> bool,
) -> Result<(), Fault> {
    let end = Instant::now() + LONGEST;
    while !done(heard) {
        if Instant::now() > end {
            return Err(Fault::Silent);
        }
        if is_ended() {
            return Err(Fault::Gone);
        }
        heard.extend(line.hear(patience)?);
    }
    Ok(())
}

impl<'a> Cli<'a> {
    /// `is_open` said yes.
    pub fn found(line: &'a mut Line) -> Self {
        let is_ended = Box::new(never);
        Cli { line, is_ended }
    }

    pub fn enter(line: &'a mut Line, is_ended: Ended) -> Result<Self, Fault> {
        line.quiet()?;
        line.say(b"#", PATIENCE)?;
        let mut heard = vec![];
        until(line, &mut heard, PATIENCE, &never, |h| {
            h.ends_with(PROMPT) && has(h, b"CLI")
        })?;
        Ok(Cli { line, is_ended })
    }

    /// What it answers, with plain ends of lines. `Refused`: the command went wrong.
    pub fn ask(&mut self, command: &str) -> Result<String, Fault> {
        let sent = format!("{command}\n{MARK}\n");
        self.line.say(sent.as_bytes(), PATIENCE)?;
        let mut heard = vec![];
        until(self.line, &mut heard, PATIENCE, &self.is_ended, |h| {
            h.ends_with(DONE)
        })?;
        let said = String::from_utf8_lossy(&heard[..heard.len() - DONE.len()]);
        // its echo: did all of the command arrive?
        let echo = format!("{command}\r\n");
        let said = said.strip_prefix(&echo).ok_or(Fault::Strange)?;
        if said.contains(WRONG) {
            return Err(Fault::Refused);
        }
        Ok(said.replace('\r', ""))
    }

    /// It restarts, with what it had saved.
    pub fn leave(self) -> Result<(), Fault> {
        self.line.say(b"exit\n", PATIENCE)?;
        match until(self.line, &mut vec![], PATIENCE, &never, |h| {
            has(h, b"Rebooting")
        }) {
            Ok(()) | Err(Fault::Gone) => Ok(()),
            Err(fault) => Err(fault),
        }
    }

    pub fn save(self) -> Saved {
        if self.line.say(b"save\n", PATIENCE).is_err() {
            return Saved::Unknown;
        }
        let mut heard = vec![];
        let _ = until(self.line, &mut heard, SAVES, &never, |h| {
            save_ended(h).is_some()
        });
        save_ended(&heard).unwrap_or(Saved::Unknown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// USB brings the answer in pieces, and each of them may be the last for a while.
    #[test]
    fn half_an_answer_to_a_save_is_no_answer() {
        let yes = b"save\r\n\r\n# saving\r\n\r\nRebooting";
        for end in 0..yes.len() {
            assert_eq!(save_ended(&yes[..end]), None, "{end}");
        }
        assert_eq!(save_ended(yes), Some(Saved::Yes));
        let no = b"save\r\n###ERROR IN save: PLEASE FIX ERRORS THEN 'SAVE'###\r\n\r\n# ";
        for end in 0..no.len() {
            assert_eq!(save_ended(&no[..end]), None, "{end}");
        }
        assert_eq!(save_ended(no), Some(Saved::No));
    }
}
