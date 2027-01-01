//! The air unit's power and bandwidth, as they are shown. Only fpvOS's session has them, and is asked (held.rs): here is no file.

use super::held::{Choice, Kept, Seen, State, Unit, What};
use crate::field::{Field, Kind};

pub(crate) const POWER: &str = "air_power";
pub(crate) const WIDTH: &str = "max_bandwidth";
/// As a number, "up to" is one more
const OPTIONS: [u32; 4] = [25, 101, 201, 501];
/// All that the list in fpvOS can have
const LEVELS: [u32; 10] = [25, 100, 150, 200, 316, 400, 500, 1000, 2000, 4000];
const WIDTHS: [u32; 4] = [5, 10, 20, 40];

const OFF: &str = "fpvOS off";
const SILENT: &str = "No answer";
const NO_UNIT: &str = "No VTX linked";
const SAVING: &str = "Saving";
const NOT_SAVED: &str = "Not saved";

/// What the session said last, and why the last choice was not taken. Empty: it was
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub seen: Seen,
    /// Of the power, and of the bandwidth
    pub said: [&'static str; 2],
}

pub fn what(key: &str) -> Option<What> {
    match key {
        POWER => Some(What::Power),
        WIDTH => Some(What::Width),
        _ => None,
    }
}

pub(super) fn is_level(mw: u32) -> bool {
    LEVELS.contains(&mw) || (mw > 26 && LEVELS.contains(&(mw - 1)))
}

pub(super) fn is_width(mhz: u32) -> bool {
    WIDTHS.contains(&mhz)
}

/// "Up to 200 mW", "20 MHz"
fn text(what: What, n: u32) -> String {
    match what {
        What::Width => format!("{n} MHz"),
        What::Power if LEVELS.contains(&n) => format!("{n} mW"),
        What::Power => format!("Up to {} mW", n - 1),
    }
}

pub(super) fn number(what: What, text: &str) -> Option<u32> {
    let (up_to, rest) = text.strip_prefix("Up to ").map_or((0, text), |rest| (1, rest));
    let digits = rest.strip_suffix(if what == What::Power { " mW" } else { " MHz" })?;
    let n = digits.parse::<u32>().ok()?.checked_add(up_to)?;
    let is = match what {
        What::Power => is_level(n) && (up_to == 1) != LEVELS.contains(&n),
        What::Width => is_width(n) && up_to == 0,
    };
    is.then_some(n)
}

impl Shown {
    fn state(&self) -> Option<&State> {
        match &self.seen {
            Seen::Is(state) => Some(state),
            _ => None,
        }
    }

    /// What a choice of `text` would be, over what is shown. `None`: there is nothing to choose
    pub fn choice(&self, what: What, text: &str) -> Option<Choice> {
        let (state, wanted) = (self.state()?, number(what, text)?);
        let (unit, shown) = match what {
            What::Power if state.unit == Unit::None => return None,
            What::Power => (state.address.clone(), state.mw),
            What::Width => (String::new(), state.mhz),
        };
        Some(Choice { what, unit, shown, wanted })
    }

    /// Whether this choice may still be made: another unit, or another value with a higher one wanted, is not what was seen
    pub fn still(&self, was: &Choice) -> bool {
        let now = self.choice(was.what, &text(was.what, was.wanted));
        now.is_some_and(|now| now.unit == was.unit && (now.shown == was.shown || now.wanted <= now.shown))
    }

    /// The air unit that the page is about. Empty: none
    pub fn unit(&self) -> &str {
        self.state().map_or("", |s| &s.address)
    }

    /// Why there is no value, or the value with its state
    fn value(&self, what: What) -> (Result<u32, &'static str>, Kept) {
        let state = match &self.seen {
            Seen::Off => return (Err(OFF), Kept::Saved),
            Seen::Silent => return (Err(SILENT), Kept::Saved),
            Seen::Is(state) => state,
        };
        match what {
            What::Power if state.unit == Unit::None => (Err(NO_UNIT), Kept::Saved),
            What::Power => (Ok(state.mw), state.mw_kept),
            What::Width => (Ok(state.mhz), state.mhz_kept),
        }
    }

    /// The row without the region's limit
    pub(crate) fn field(&self, what: What) -> Field {
        let (key, label, help) = match what {
            What::Power => (POWER, "VTX power", "Upper limit. Local regulations apply"),
            What::Width => (WIDTH, "Max bandwidth", "Wider: less range. Short dropout at 40 MHz"),
        };
        let f =
            Field { kind: Kind::Choice, live: true, ends: what == What::Power, key: key.into(), label: label.into(), help: help.into(), ..Field::default() };
        match self.value(what).0 {
            Err(why) => Field { value: why.into(), ..f },
            Ok(now) => {
                let mut all = if what == What::Power { OPTIONS } else { WIDTHS }.to_vec();
                // the list in fpvOS has more: this one is between its neighbours
                all.push(now);
                all.sort_unstable();
                all.dedup();
                Field { value: text(what, now), choices: all.into_iter().map(|n| text(what, n)).collect(), ..f }
            }
        }
    }

    /// What goes before the row's help. Empty: nothing
    pub(crate) fn news(&self, what: What) -> &'static str {
        match (self.said[what as usize], self.value(what).1) {
            ("", Kept::Saving) => SAVING,
            ("", Kept::NotSaved) => NOT_SAVED,
            (said, _) => said,
        }
    }
}

#[cfg(test)]
#[path = "power_tests.rs"]
pub(crate) mod tests;
