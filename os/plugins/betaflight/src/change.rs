//! Everything that changes something on the flight controller. Before each single command: is nothing armed, here and there?
//! After it: does the flight controller have the new value?

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use tg_air::{Air, Question};

use crate::craft::{status, values, Craft};
use crate::fc::Status;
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

/// The profiles that this change chose last, to reach their values.
#[derive(Default)]
struct Mine {
    rates: Vec<u8>,
    pids: Vec<u8>,
}

fn active(values: &Values, is_rates: bool) -> Option<u8> {
    if is_rates {
        values.rate_profile
    } else {
        values.pid_profile
    }
}

fn choice(is_rates: bool, profile: u8) -> Part {
    if is_rates {
        Part::RateProfile(profile)
    } else {
        Part::PidProfile(profile)
    }
}

fn meanwhile(what: &str) -> String {
    format!("{what} was changed meanwhile. Check the value")
}

fn told(fault: Fault) -> String {
    fault.text().into()
}

impl Change<'_> {
    pub fn is_safe(&mut self) -> Result<Status, String> {
        let air = Air::look(self.root);
        if !air.allows(self.answered) {
            let question = air.question().map(Question::text);
            return Err(question.unwrap_or("Drone armed".into()));
        }
        match status(self.line) {
            Ok(s) if s.armed => Err("Drone armed".into()),
            Ok(s) => Ok(s),
            Err(fault) => Err(told(fault)),
        }
    }

    /// The only way to the commands below.
    fn tell(&mut self, command: u8, payload: &[u8], patience: Duration) -> Result<Vec<u8>, String> {
        self.is_safe()?;
        self.pass(command, payload, patience)
    }

    fn pass(&mut self, command: u8, payload: &[u8], patience: Duration) -> Result<Vec<u8>, String> {
        self.touched = true;
        self.line.ask_for(command, payload, patience).map_err(told)
    }

    /// From what the user saw to what they want. `limits`: of this flight controller; none for values that it had itself.
    pub fn write(&mut self, limits: Option<&Craft>, from: &Values, to: &Values) -> Outcome {
        let parts = from.parts(to);
        // the profiles that are in use come first: the time in another one is as short as it can be
        let turn = |p: &Part| match p {
            Part::Rates(p, _) => u8::from(from.rate_profile != Some(*p)),
            Part::Pids(p, _) => u8::from(from.pid_profile != Some(*p)),
            Part::RateProfile(_) | Part::PidProfile(_) => 2,
            _ => 0,
        };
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
        // a switch of the transmitter or the stick menu can change it too, and the page did not say so
        let now = values(self.line).map_err(told)?;
        let is_other = |then: Option<u8>, now: Option<u8>| then.is_some() && then != now;
        if is_other(from.rate_profile, now.rate_profile) {
            return Err(meanwhile("Rate profile"));
        }
        if is_other(from.pid_profile, now.pid_profile) {
            return Err(meanwhile("PID profile"));
        }
        let is_active = |p: &Part| match p {
            Part::Rates(p, _) => now.rates.get(*p).is_some(),
            Part::Pids(p, _) => now.pids.get(*p).is_some(),
            _ => true,
        };
        let mut seen = parts.iter().filter(|p| is_active(p) && !p.is_in(&now));
        if let Some(part) = seen.find(|p| p.differs(from, &now)) {
            return Err(meanwhile(&part.label()));
        }
        let in_turn = (0..=1).flat_map(|now| parts.iter().filter(move |p| turn(p) == now));
        let mut mine = Mine::default();
        let written = in_turn.into_iter().try_for_each(|part| {
            self.choose_profile_of(part, from, &mut mine)?;
            self.write_part(from, part)
        });
        // where it shall be; after a failure, where it was
        let end = if written.is_ok() {
            from.with(to)
        } else {
            from.clone()
        };
        let rates = self.settle(true, from, &end, &mine.rates);
        let pids = self.settle(false, from, &end, &mine.pids);
        written.and(rates).and(pids)
    }

    fn choose_profile_of(&mut self, part: &Part, from: &Values, mine: &mut Mine) -> Outcome {
        let (is_rates, wanted) = match part {
            Part::Rates(p, _) => (true, *p),
            Part::Pids(p, _) => (false, *p),
            _ => return Ok(()),
        };
        let now = active(&values(self.line).map_err(told)?, is_rates);
        if now == Some(wanted) {
            return Ok(());
        }
        let chosen = if is_rates {
            &mut mine.rates
        } else {
            &mut mine.pids
        };
        if now != chosen.last().copied().or(active(from, is_rates)) {
            return Err(meanwhile("Active profile"));
        }
        // also when no answer comes: it may have been taken over
        chosen.push(wanted);
        self.send(&choice(is_rates, wanted))
    }

    /// To the profile that shall be active. One that somebody else chose since then stays.
    fn settle(&mut self, is_rates: bool, from: &Values, end: &Values, mine: &[u8]) -> Outcome {
        let (first, wanted) = (active(from, is_rates), active(end, is_rates));
        let now = active(&values(self.line).map_err(told)?, is_rates);
        // the last choice may not have been taken over: then it is still the one before
        let is_ours = match mine {
            [] => now == first,
            _ => mine.iter().rev().take(2).any(|p| now == Some(*p)),
        };
        match wanted {
            Some(profile) if now != wanted && is_ours => self.send(&choice(is_rates, profile)),
            // it was asked for, and somebody was faster
            Some(_) if now != wanted && wanted != first => Err(meanwhile("Active profile")),
            _ => Ok(()),
        }
    }

    fn write_part(&mut self, from: &Values, part: &Part) -> Outcome {
        let now = values(self.line).map_err(told)?;
        if part.is_in(&now) {
            return Ok(());
        }
        if part.differs(from, &now) {
            return Err(meanwhile(&part.label()));
        }
        self.send(part)
    }

    fn send(&mut self, part: &Part) -> Outcome {
        let (command, payload) = part.write();
        let status = self.is_safe()?;
        // these go to the active profile, whichever that is
        let is_there = match part {
            Part::Rates(p, _) => status.rate_profile == *p,
            Part::Pids(p, _) => status.pid_profile == *p,
            _ => true,
        };
        if !is_there {
            return Err(meanwhile("Active profile"));
        }
        self.pass(command, &payload, SAVING)?;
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

    /// Saving keeps all that the flight controller has: is it still what the page showed?
    fn is_as_seen(&mut self, seen: &Values) -> Result<Values, String> {
        let now = values(self.line).map_err(told)?;
        match seen.moved(&now) {
            Some(part) => Err(meanwhile(&part.label())),
            None => Ok(now),
        }
    }

    /// For good: until here a flight controller without power forgets the changes.
    pub fn save(&mut self, seen: &Values) -> Outcome {
        let before = self.is_as_seen(seen)?;
        let answer = self.tell(EEPROM_WRITE, &[], SAVING);
        // it said no: nothing was stored
        self.touched &= answer != Err(told(Fault::Refused));
        answer?;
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
    pub fn calibrate(&mut self, seen: &Values) -> Outcome {
        self.is_as_seen(seen)?;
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
