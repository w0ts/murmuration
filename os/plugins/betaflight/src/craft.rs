//! Everything about the flight controller on the line.

use crate::fc::{self, Band, Identity, Status};
use crate::line::{Fault, Line};
use crate::msp::command::*;
use crate::values::{Battery, Pids, Rates, Values, Vtx, VtxState};

/// Betaflight's table of channels has no more of either.
const TABLE_MAX: u8 = 8;
/// From this version on Betaflight has sliders that calculate PIDs.
const SLIDERS_SINCE: u8 = 44;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Craft {
    pub identity: Identity,
    pub status: Status,
    /// In hundredths of a volt.
    pub voltage: u16,
    pub values: Values,
    /// The VTX answers the flight controller.
    pub has_vtx: bool,
    /// Betaflight's sliders are in use: its own program may set the PIDs again.
    pub has_sliders: bool,
    pub bands: Vec<Band>,
    pub powers: Vec<String>,
}

fn understood<T>(value: Option<T>) -> Result<T, Fault> {
    value.ok_or(Fault::Strange)
}

/// A question that not every flight controller knows.
fn may<T>(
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
    let status = status(line)?;
    let rates = may(line.ask(RC_TUNING, &[]), Rates::read)?;
    let pids = may(line.ask(PID, &[]), Pids::read)?;
    let name = |p: &[u8]| String::from_utf8(p.into()).ok();
    Ok(Values {
        name: may(line.ask(NAME, &[]), name)?,
        vtx: vtx(line)?.map(|v| v.vtx),
        battery: may(line.ask(BATTERY_CONFIG, &[]), Battery::read)?,
        rate_profile: Some(status.rate_profile),
        pid_profile: Some(status.pid_profile),
        rates: rates
            .map(|r| (status.rate_profile, r))
            .into_iter()
            .collect(),
        pids: pids.map(|p| (status.pid_profile, p)).into_iter().collect(),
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
            values: values(line)?,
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
        Ok(craft)
    }

    /// What changes by itself.
    pub fn look(&mut self, line: &mut Line) -> Result<(), Fault> {
        self.status = status(line)?;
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
