//! Everything about the flight controller on the line.

use crate::fc::{self, Band, Identity, Status};
use crate::line::{Fault, Line};
use crate::look::Look;
use crate::msp::command::*;
use crate::profiles::Profiles;
use crate::values::{Battery, Pids, Rates, Values, Vtx, VtxState};

/// Betaflight's table of channels has no more of either.
const TABLE_MAX: u8 = 8;
const TRIES: usize = 3;
/// From this version on Betaflight has sliders that calculate PIDs.
const SLIDERS_SINCE: u8 = 44;
/// From this version on there are battery profiles.
const BATTERY_PROFILES_SINCE: u8 = 48;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Craft {
    pub identity: Identity,
    pub status: Status,
    /// In hundredths of a volt.
    pub voltage: u16,
    pub values: Values,
    /// Only to look at: from 2026.6 on it belongs to a battery profile, and the flight controller may change to another one.
    pub battery: Option<Battery>,
    /// The VTX answers the flight controller.
    pub has_vtx: bool,
    /// Betaflight's sliders are in use: its own program may set the PIDs again.
    pub has_sliders: bool,
    pub bands: Vec<Band>,
    pub powers: Vec<String>,
    /// Only to look at.
    pub look: Look,
}

fn understood<T>(value: Option<T>) -> Result<T, Fault> {
    value.ok_or(Fault::Strange)
}

/// A question that not every flight controller knows.
pub fn may<T>(
    answer: Result<Vec<u8>, Fault>,
    read: impl Fn(&[u8]) -> Option<T>,
) -> Result<Option<T>, Fault> {
    match answer {
        Ok(p) => Ok(read(&p)),
        Err(Fault::Refused) => Ok(None),
        Err(fault) => Err(fault),
    }
}

pub fn status(line: &mut Line) -> Result<Status, Fault> {
    understood(Status::read(&line.ask(STATUS_EX, &[])?))
}

fn identity(line: &mut Line) -> Result<Identity, Fault> {
    Ok(Identity {
        variant: understood(fc::variant(&line.ask(FC_VARIANT, &[])?))?,
        api: understood(fc::api(&line.ask(API_VERSION, &[])?))?,
        version: understood(fc::version(&line.ask(FC_VERSION, &[])?))?,
        board: understood(fc::board(&line.ask(BOARD_INFO, &[])?))?,
        uid: may(line.ask(UID, &[]), fc::uid)?.unwrap_or_default(),
    })
}

fn vtx(line: &mut Line) -> Result<Option<VtxState>, Fault> {
    may(line.ask(VTX_CONFIG, &[]), VtxState::read)
}

/// As they are now, for the profiles that are active.
pub fn values(line: &mut Line) -> Result<Values, Fault> {
    values_at(line).map(|(_, values)| values)
}

/// A switch may change the profile between two questions: then once more.
fn values_at(line: &mut Line) -> Result<(Status, Values), Fault> {
    let mut before = status(line)?;
    for _ in 0..TRIES {
        let values = values_of(line, &before)?;
        let after = status(line)?;
        let is_same = (
            before.rate_profile,
            before.pid_profile,
            before.battery_profile,
        ) == (after.rate_profile, after.pid_profile, after.battery_profile);
        if is_same {
            return Ok((after, values));
        }
        before = after;
    }
    Err(Fault::Silent)
}

fn values_of(line: &mut Line, status: &Status) -> Result<Values, Fault> {
    let battery = may(line.ask(BATTERY_CONFIG, &[]), Battery::read)?;
    let rates = may(line.ask(RC_TUNING, &[]), Rates::read)?;
    let pids = may(line.ask(PID, &[]), Pids::read)?;
    let name = |p: &[u8]| String::from_utf8(p.into()).ok();
    Ok(Values {
        name: may(line.ask(NAME, &[]), name)?,
        vtx: vtx(line)?.map(|v| v.vtx),
        battery: battery.filter(|_| status.battery_profile.is_none()),
        rate_profile: Some(status.rate_profile),
        pid_profile: Some(status.pid_profile),
        rates: Profiles::one(status.rate_profile, rates),
        pids: Profiles::one(status.pid_profile, pids),
    })
}

impl Craft {
    pub fn read(line: &mut Line) -> Result<Self, Fault> {
        let identity = identity(line)?;
        if identity.only_shown().is_some() {
            return Ok(Craft {
                identity,
                ..Craft::default()
            });
        }
        let mut craft = Craft {
            identity,
            ..Craft::default()
        };
        if let Some(state) = vtx(line)? {
            craft.has_vtx = state.is_there;
            for number in 1..=state.bands.min(TABLE_MAX) {
                craft
                    .bands
                    .push(understood(fc::band(&line.ask(VTXTABLE_BAND, &[number])?))?);
            }
            for number in 1..=state.powers.min(TABLE_MAX) {
                craft.powers.push(understood(fc::power(
                    &line.ask(VTXTABLE_POWERLEVEL, &[number])?,
                ))?);
            }
        }
        if craft.identity.api.1 >= SLIDERS_SINCE {
            let mode = may(line.ask(SIMPLIFIED_TUNING, &[]), |p| p.first().copied())?;
            craft.has_sliders = mode.is_some_and(|m| m != 0);
        }
        craft.look(line)?;
        // the status says so too: both have to
        let has_profiles = craft.status.battery_profile.is_some();
        if has_profiles != (craft.identity.api.1 >= BATTERY_PROFILES_SINCE) {
            return Err(Fault::Strange);
        }
        Ok(craft)
    }

    /// What changes by itself, or from the transmitter.
    pub fn look(&mut self, line: &mut Line) -> Result<(), Fault> {
        (self.status, self.values) = values_at(line)?;
        self.battery = may(line.ask(BATTERY_CONFIG, &[]), Battery::read)?;
        self.look = Look::read(line, self.identity.api.1)?;
        self.voltage = may(line.ask(ANALOG, &[]), fc::voltage)?.unwrap_or(0);
        Ok(())
    }

    /// Why nothing may be changed on it.
    pub fn only_shown(&self) -> Option<&'static str> {
        let nameless = self.identity.uid.is_empty();
        let no_copy = nameless.then_some("No device ID, backup not possible. Read only");
        self.identity.only_shown().or(no_copy)
    }

    /// 0: this band has no such channel.
    pub fn mhz(&self, band: u8, channel: u8) -> u16 {
        let band = usize::from(band)
            .checked_sub(1)
            .and_then(|b| self.bands.get(b));
        let channel = usize::from(channel).checked_sub(1);
        band.zip(channel)
            .and_then(|(b, c)| b.mhz.get(c))
            .copied()
            .unwrap_or(0)
    }

    /// Whether the VTX's own table has it. A frequency without a band is only taken back, never chosen.
    pub fn has_place(&self, vtx: &Vtx) -> bool {
        let power = (1..=self.powers.len()).contains(&vtx.power.into());
        power && (vtx.band == 0 || self.mhz(vtx.band, vtx.channel) != 0)
    }
}
