//! Everything that changes something on the flight controller. Before each single command: is nothing armed, here and there?
//! After it: does the flight controller have the new value?

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use tg_air::{Air, Question};

use crate::craft::{status, values, Craft};
use crate::line::{Fault, Line};
use crate::msp::command::*;
use crate::values::{not_allowed, Part, Values};

const SAVING: Duration = Duration::from_secs(3);
/// A VTX takes a while to say that it is in pit mode.
const TAKES: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(200);
/// Calibrating takes less than half a second.
const LOOK_CLOSELY: Duration = Duration::from_millis(40);
const CALIBRATES: Duration = Duration::from_secs(8);
const RESTART: u8 = 0;
const UPDATE_MODE: u8 = 1;

type Outcome = Result<(), String>;

pub struct Change<'a> {
    pub line: &'a mut Line,
    pub root: &'a Path,
    /// The question about aircraft in the air that the user answered with yes.
    pub answered: Option<Question>,
    /// A command was sent: from here on nobody may say that nothing was changed.
    pub touched: bool,
}

fn told(fault: Fault) -> String {
    fault.text().into()
}

impl Change<'_> {
    fn is_safe(&mut self) -> Outcome {
        let air = Air::look(self.root);
        if !air.allows(self.answered) {
            let question = air.question().map(Question::text);
            return Err(question.unwrap_or("Drone armed".into()));
        }
        match status(self.line) {
            Ok(s) if s.armed => Err("Drone armed".into()),
            Ok(_) => Ok(()),
            Err(fault) => Err(told(fault)),
        }
    }

    /// The only way to the commands below.
    fn tell(&mut self, command: u8, payload: &[u8], patience: Duration) -> Result<Vec<u8>, String> {
        self.is_safe()?;
        self.touched = true;
        self.line.ask_for(command, payload, patience).map_err(told)
    }

    /// From what the user saw to what they want. `limits`: of this flight controller; none for values that it had itself.
    pub fn write(&mut self, limits: Option<&Craft>, from: &Values, to: &Values) -> Outcome {
        let mut parts = from.parts(to);
        // the profiles that are in use come first: the time in another one is as short as it can be
        parts.sort_by_key(|p| match p {
            Part::Rates(p, _) => u8::from(from.rate_profile != Some(*p)),
            Part::Pids(p, _) => u8::from(from.pid_profile != Some(*p)),
            Part::RateProfile(_) | Part::PidProfile(_) => 2,
            _ => 0,
        });
        if let Some(craft) = limits {
            if let Some(why) = not_allowed(from, &from.with(to), craft.identity.api.1) {
                return Err(why);
            }
            if parts
                .iter()
                .any(|p| matches!(p, Part::Vtx(v) if !craft.has_place(v)))
            {
                return Err("Channel or power not supported by VTX".into());
            }
        }
        let written = parts.iter().try_for_each(|part| {
            self.choose_profile_of(part)?;
            self.write_part(from, part)
        });
        // where it shall be; after a failure, where it was
        let end = if written.is_ok() {
            from.with(to)
        } else {
            from.clone()
        };
        let rates = self.choose(end.rate_profile.map(Part::RateProfile).as_ref());
        let pids = self.choose(end.pid_profile.map(Part::PidProfile).as_ref());
        written.and(rates).and(pids)
    }

    fn choose_profile_of(&mut self, part: &Part) -> Outcome {
        let profile = match part {
            Part::Rates(p, _) => Part::RateProfile(*p),
            Part::Pids(p, _) => Part::PidProfile(*p),
            _ => return Ok(()),
        };
        self.choose(Some(&profile))
    }

    fn choose(&mut self, part: Option<&Part>) -> Outcome {
        let now = values(self.line).map_err(told)?;
        match part {
            Some(part) if !part.is_in(&now) => self.send(part),
            _ => Ok(()),
        }
    }

    fn write_part(&mut self, from: &Values, part: &Part) -> Outcome {
        let now = values(self.line).map_err(told)?;
        if part.is_in(&now) {
            return Ok(());
        }
        if part.differs(from, &now) {
            return Err(format!(
                "{} was changed meanwhile. Check the value",
                part.label()
            ));
        }
        self.send(part)
    }

    fn send(&mut self, part: &Part) -> Outcome {
        let (command, payload) = part.write();
        self.tell(command, &payload, SAVING)?;
        let end = Instant::now() + TAKES;
        loop {
            if part.is_in(&values(self.line).map_err(told)?) {
                return Ok(());
            }
            if Instant::now() > end {
                return Err(format!("{}: rejected by flight controller", part.label()));
            }
            sleep(LOOK_AGAIN);
        }
    }

    /// For good: until here a flight controller without power forgets the changes.
    pub fn save(&mut self) -> Outcome {
        let before = values(self.line).map_err(told)?;
        self.tell(EEPROM_WRITE, &[], SAVING)?;
        let after = values(self.line).map_err(told)?;
        match after.parts(&before).first() {
            None => Ok(()),
            Some(part) => Err(format!(
                "{} differs after saving. Check the value",
                part.label()
            )),
        }
    }

    /// Betaflight saves everything at the end of it, so nothing unsaved may be there.
    pub fn calibrate(&mut self) -> Outcome {
        if !status(self.line).map_err(told)?.has_level {
            return Err("No accelerometer".into());
        }
        self.tell(ACC_CALIBRATION, &[], SAVING)?;
        let end = Instant::now() + CALIBRATES;
        let mut began = false;
        while Instant::now() < end {
            sleep(LOOK_CLOSELY);
            let calibrating = status(self.line).map_err(told)?.is_calibrating();
            if began && !calibrating {
                return Ok(());
            }
            began |= calibrating;
        }
        Err(match began {
            true => "Calibration not finished. Keep the drone still and check the level".into(),
            false => "Calibration not confirmed. Check the level before flying".into(),
        })
    }

    pub fn restart(&mut self) -> Outcome {
        self.leave(RESTART)
    }

    pub fn update_mode(&mut self) -> Outcome {
        self.leave(UPDATE_MODE)
    }

    fn leave(&mut self, how: u8) -> Outcome {
        match self.tell(REBOOT, &[how], SAVING)?.first() {
            Some(answer) if *answer == how => Ok(()),
            _ => Err("Restart not confirmed".into()),
        }
    }
}

#[cfg(test)]
#[path = "change_tests.rs"]
mod tests;
