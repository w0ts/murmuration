//! What can be changed on the flight controller, and within which limits: Betaflight's own (`src/main/cli/settings.c`,
//! `ratesSettingLimits`). Bytes that are not ours go back as they came.

use crate::fc::u16_at;
use crate::profiles::Profiles;

pub const AXES: [&str; 3] = ["Roll", "Pitch", "Yaw"];
pub const NAME_MAX: usize = 16;

#[derive(Clone, Debug, PartialEq)]
pub struct Vtx {
    pub band: u8,
    pub channel: u8,
    pub power: u8,
    pub pit: bool,
    /// Only counts without a band.
    pub mhz: u16,
    /// These two only go back as they came.
    pub low_power_disarm: u8,
    pub pit_mhz: u16,
}

/// What the flight controller says about its video transmitter.
#[derive(Clone, Debug, PartialEq)]
pub struct VtxState {
    pub vtx: Vtx,
    pub is_there: bool,
    pub bands: u8,
    pub powers: u8,
}

const NO_VTX: u8 = 0xff;
/// Its answer to a band and channel in one number ends here (`VTXCOMMON_MSP_BANDCHAN_CHKVAL`).
const CHANNELS: u8 = 8;

impl VtxState {
    pub fn read(p: &[u8]) -> Option<Self> {
        let vtx = Vtx {
            band: *p.get(1)?,
            channel: *p.get(2)?,
            power: *p.get(3)?,
            pit: *p.get(4)? != 0,
            mhz: u16_at(p, 5)?,
            low_power_disarm: *p.get(8)?,
            pit_mhz: u16_at(p, 9)?,
        };
        Some(VtxState {
            vtx,
            is_there: p[0] != NO_VTX && p[0] != 0 && p[7] != 0,
            bands: if *p.get(11)? == 1 { *p.get(12)? } else { 0 },
            powers: if p[11] == 1 { *p.get(14)? } else { 0 },
        })
    }
}

impl Vtx {
    /// For the file of the old values: all of it, in this order.
    pub fn to_bytes(&self) -> [u8; 9] {
        let ([m0, m1], [p0, p1]) = (self.mhz.to_le_bytes(), self.pit_mhz.to_le_bytes());
        let pit = self.pit.into();
        let Vtx {
            band,
            channel,
            power,
            low_power_disarm,
            ..
        } = *self;
        [band, channel, power, pit, m0, m1, low_power_disarm, p0, p1]
    }
    pub fn from_bytes(p: &[u8]) -> Option<Self> {
        let [band, channel, power, pit, m0, m1, low_power_disarm, p0, p1] = *p else {
            return None;
        };
        Some(Vtx {
            band,
            channel,
            power,
            pit: pit != 0,
            mhz: u16::from_le_bytes([m0, m1]),
            low_power_disarm,
            pit_mhz: u16::from_le_bytes([p0, p1]),
        })
    }
    fn write(&self) -> Vec<u8> {
        let place = match self.band {
            0 => self.mhz,
            band => {
                u16::from(band - 1) * u16::from(CHANNELS)
                    + u16::from(self.channel.saturating_sub(1))
            }
        };
        let mhz = if self.band == 0 { self.mhz } else { 0 };
        let mut p = place.to_le_bytes().to_vec();
        p.extend([self.power, self.pit.into(), self.low_power_disarm]);
        p.extend(self.pit_mhz.to_le_bytes());
        p.extend([self.band, self.channel]);
        p.extend(mhz.to_le_bytes());
        p
    }
    /// The frequency follows from band and channel.
    fn is_same(&self, other: &Self) -> bool {
        let mhz = if self.band == 0 { self.mhz } else { other.mhz };
        Vtx {
            mhz,
            ..self.clone()
        } == *other
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rates(Vec<u8>);

/// Which byte: for roll, pitch, yaw.
const RC_RATE: [usize; 3] = [0, 12, 11];
const SUPER: [usize; 3] = [2, 3, 4];
const EXPO: [usize; 3] = [1, 13, 10];
const LIMIT_KIND: usize = 14;
const LIMIT: usize = 15;
const RATES_KIND: usize = 22;
pub const LIMIT_KINDS: [&str; 3] = ["off", "scale", "clip"];
/// Betaflight, Raceflight, KISS, Actual, Quick: the highest rate, super rate and expo.
const RATES_MAX: [[u8; 3]; 5] = [
    [255, 100, 100],
    [200, 255, 100],
    [255, 99, 100],
    [200, 200, 100],
    [255, 200, 100],
];
const RATES_NAMES: [&str; 5] = ["Betaflight", "Raceflight", "KISS", "Actual", "Quick"];

/// One number that the user can change.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    RcRate(usize),
    Super(usize),
    Expo(usize),
    ThrottleKind,
    ThrottleLimit,
    P(usize),
    I(usize),
    D(usize),
    CellLowest,
    CellWarning,
    CellFull,
    Capacity,
}

impl Rates {
    pub fn read(p: &[u8]) -> Option<Self> {
        // the kinds of rates came with 4.2; before, they are Betaflight's
        (p.len() > LIMIT && p.len() <= 64).then(|| Rates(p.into()))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    fn kind(&self) -> usize {
        self.0.get(RATES_KIND).map_or(0, |k| *k as usize)
    }
    pub fn kind_name(&self) -> &'static str {
        rates_name(self.0.get(RATES_KIND).copied().unwrap_or(0))
    }
}

pub const RATES_TYPE: &str = "Rates type";

pub fn rates_name(kind: u8) -> &'static str {
    RATES_NAMES
        .get(usize::from(kind))
        .copied()
        .unwrap_or("unknown")
}

/// The bytes of a block that no [`Spot`] is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hidden {
    Rates,
    Pids,
    Battery,
}

impl Hidden {
    /// Its name and its first byte when it has two. None: a spot has it, or it says the same again.
    pub fn name(self, at: usize) -> Option<(String, Option<usize>)> {
        let one = |name: &str| Some((name.into(), None));
        let two = |name: &str, first| Some((name.into(), Some(first)));
        match (self, at) {
            (Hidden::Rates, 0..=4 | 10..=15) => None,
            (Hidden::Rates, 5) => one("TPA"),
            (Hidden::Rates, 6) => one("Throttle mid"),
            (Hidden::Rates, 7) => one("Throttle expo"),
            (Hidden::Rates, 8 | 9) => two("TPA breakpoint", 8),
            (Hidden::Rates, 16 | 17) => two("Roll rate limit", 16),
            (Hidden::Rates, 18 | 19) => two("Pitch rate limit", 18),
            (Hidden::Rates, 20 | 21) => two("Yaw rate limit", 20),
            (Hidden::Rates, RATES_KIND) => one(RATES_TYPE),
            (Hidden::Rates, 23) => one("Throttle hover"),
            (Hidden::Rates, _) => one(&format!("Rate setting {at}")),
            (Hidden::Pids, 0..=8) => None,
            (Hidden::Pids, 9) => one("Angle strength"),
            (Hidden::Pids, 10) => one("Horizon strength"),
            (Hidden::Pids, 11) => one("Horizon transition"),
            (Hidden::Pids, _) => one(&format!("PID setting {at}")),
            (Hidden::Battery, 0..=4 | 7..=12) => None,
            (Hidden::Battery, 5) => one("Voltage source"),
            (Hidden::Battery, 6) => one("Current source"),
            (Hidden::Battery, _) => one(&format!("Battery setting {at}")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pids(Vec<u8>);

impl Pids {
    pub fn read(p: &[u8]) -> Option<Self> {
        (p.len() >= 9 && p.len() <= 64).then(|| Pids(p.into()))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Battery(Vec<u8>);

impl Battery {
    pub fn read(p: &[u8]) -> Option<Self> {
        (p.len() >= 13 && p.len() <= 64).then(|| Battery(p.into()))
    }
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
    /// Its first bytes say the voltages again, in tenths. Betaflight takes the last ones.
    fn write(&self) -> Vec<u8> {
        let mut p = self.0.clone();
        for (tenths, at) in [7, 9, 11].into_iter().enumerate() {
            p[tenths] =
                u8::try_from((u16_at(&self.0, at).unwrap_or(0) + 5) / 10).unwrap_or(u8::MAX);
        }
        p
    }
}

/// Only what is known. As the flight controller has it, or as it should become.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Values {
    pub name: Option<String>,
    pub vtx: Option<Vtx>,
    pub battery: Option<Battery>,
    pub rate_profile: Option<u8>,
    pub pid_profile: Option<u8>,
    /// By profile, counted from 0.
    pub rates: Profiles<Rates>,
    pub pids: Profiles<Pids>,
}

/// A profile as people count them. The flight controller may answer with any number.
pub fn shown(profile: u8) -> u16 {
    u16::from(profile) + 1
}

/// One thing that is written, and read back, at a time.
#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Name(String),
    Vtx(Vtx),
    Battery(Battery),
    RateProfile(u8),
    PidProfile(u8),
    Rates(u8, Rates),
    Pids(u8, Pids),
}

impl Part {
    /// The command and what goes with it.
    pub fn write(&self) -> (u8, Vec<u8>) {
        use crate::msp::command::*;
        match self {
            Part::Name(name) => (SET_NAME, name.clone().into_bytes()),
            Part::Vtx(vtx) => (SET_VTX_CONFIG, vtx.write()),
            Part::Battery(battery) => (SET_BATTERY_CONFIG, battery.write()),
            Part::RateProfile(profile) => (SELECT_SETTING, vec![0x80 | profile]),
            Part::PidProfile(profile) => (SELECT_SETTING, vec![*profile]),
            Part::Rates(_, rates) => (SET_RC_TUNING, rates.0.clone()),
            Part::Pids(_, pids) => (SET_PID, pids.0.clone()),
        }
    }

    pub fn is_in(&self, now: &Values) -> bool {
        match self {
            Part::Name(name) => now.name.as_ref() == Some(name),
            Part::Vtx(vtx) => now.vtx.as_ref().is_some_and(|v| vtx.is_same(v)),
            Part::Battery(b) => now.battery.as_ref().is_some_and(|n| n.0[3..] == b.0[3..]),
            Part::RateProfile(p) => now.rate_profile == Some(*p),
            Part::PidProfile(p) => now.pid_profile == Some(*p),
            Part::Rates(p, rates) => now.rates.get(*p) == Some(rates),
            Part::Pids(p, pids) => now.pids.get(*p) == Some(pids),
        }
    }

    /// Whether it is another one in `now` than in `then`.
    pub fn differs(&self, then: &Values, now: &Values) -> bool {
        match self {
            Part::Name(_) => then.name != now.name,
            Part::Vtx(_) => then.vtx != now.vtx,
            Part::Battery(_) => then.battery != now.battery,
            Part::RateProfile(_) => then.rate_profile != now.rate_profile,
            Part::PidProfile(_) => then.pid_profile != now.pid_profile,
            // one that nobody knew is no other one
            Part::Rates(p, _) => then
                .rates
                .get(*p)
                .is_some_and(|t| now.rates.get(*p) != Some(t)),
            Part::Pids(p, _) => then
                .pids
                .get(*p)
                .is_some_and(|t| now.pids.get(*p) != Some(t)),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Part::Name(_) => "Craft name".into(),
            Part::Vtx(_) => "VTX".into(),
            Part::Battery(_) => "Battery".into(),
            Part::RateProfile(_) => "Rate profile".into(),
            Part::PidProfile(_) => "PID profile".into(),
            Part::Rates(p, _) => format!("Rates of profile {}", shown(*p)),
            Part::Pids(p, _) => format!("PIDs of profile {}", shown(*p)),
        }
    }
}

impl Values {
    /// What has to be written to come from `self` to `to`. The profiles that shall be active come last.
    pub fn parts(&self, to: &Values) -> Vec<Part> {
        let mut all = vec![];
        all.extend(to.name.clone().map(Part::Name));
        all.extend(to.vtx.clone().map(Part::Vtx));
        all.extend(to.battery.clone().map(Part::Battery));
        all.extend(to.rates.iter().map(|(p, r)| Part::Rates(*p, r.clone())));
        all.extend(to.pids.iter().map(|(p, r)| Part::Pids(*p, r.clone())));
        all.extend(to.rate_profile.map(Part::RateProfile));
        all.extend(to.pid_profile.map(Part::PidProfile));
        all.retain(|part| !part.is_in(self));
        all
    }

    /// Only which profiles are active.
    pub fn is_choice(&self) -> bool {
        let rest = Values {
            rate_profile: None,
            pid_profile: None,
            ..self.clone()
        };
        rest == Values::default()
    }

    /// What in `now` is not as it was here. A profile that only one of them knows is no difference.
    pub fn moved(&self, now: &Values) -> Option<Part> {
        let is_known = |p: &Part| match p {
            Part::Rates(p, _) => self.rates.get(*p).is_some(),
            Part::Pids(p, _) => self.pids.get(*p).is_some(),
            _ => true,
        };
        // the active profile first: the others follow from it
        let mut parts = self.parts(now);
        parts.reverse();
        parts.into_iter().find(is_known)
    }

    /// With everything that `newer` knows.
    pub fn with(&self, newer: &Values) -> Values {
        Values {
            name: newer.name.clone().or(self.name.clone()),
            vtx: newer.vtx.clone().or(self.vtx.clone()),
            battery: newer.battery.clone().or(self.battery.clone()),
            rate_profile: newer.rate_profile.or(self.rate_profile),
            pid_profile: newer.pid_profile.or(self.pid_profile),
            rates: self.rates.with_all(&newer.rates),
            pids: self.pids.with_all(&newer.pids),
        }
    }

    fn bytes(&self, spot: Spot) -> Option<&[u8]> {
        Some(match spot {
            Spot::P(_) | Spot::I(_) | Spot::D(_) => &self.pids.get(self.pid_profile?)?.0,
            Spot::CellLowest | Spot::CellWarning | Spot::CellFull | Spot::Capacity => {
                &self.battery.as_ref()?.0
            }
            _ => &self.rates.get(self.rate_profile?)?.0,
        })
    }

    /// Of the profile that is active.
    pub fn get(&self, spot: Spot) -> Option<u16> {
        let p = self.bytes(spot)?;
        match spot.place() {
            (at, true) => u16_at(p, at),
            (at, false) => p.get(at).map(|b| u16::from(*b)),
        }
    }

    pub fn set(&self, spot: Spot, value: u16) -> Values {
        let Some(mut bytes) = self.bytes(spot).map(<[u8]>::to_vec) else {
            return self.clone();
        };
        match spot.place() {
            (at, true) => bytes[at..at + 2].copy_from_slice(&value.to_le_bytes()),
            (at, false) => bytes[at] = u8::try_from(value).unwrap_or(u8::MAX),
        }
        let mut new = self.clone();
        match (spot.profile_kind(), self.rate_profile, self.pid_profile) {
            (None, ..) => new.battery = Some(Battery(bytes)),
            (Some(true), Some(p), _) => new.rates = self.rates.with(p, Rates(bytes)),
            (Some(false), _, Some(p)) => new.pids = self.pids.with(p, Pids(bytes)),
            _ => {}
        }
        new
    }

    /// The lowest and the highest that Betaflight takes. `api`: the second number of its MSP.
    pub fn limits(&self, spot: Spot, api: u8) -> (u16, u16) {
        let kind = self
            .rate_profile
            .and_then(|p| self.rates.get(p))
            .map_or(0, Rates::kind);
        // a kind of rates that is not known: the lowest of all
        let most = |column: usize| {
            let known = RATES_MAX.get(kind).map(|row| row[column]);
            known
                .or(RATES_MAX.iter().map(|row| row[column]).min())
                .unwrap_or(0)
                .into()
        };
        match spot {
            Spot::RcRate(_) => (1, most(0)),
            Spot::Super(_) => (0, most(1)),
            Spot::Expo(_) => (0, most(2)),
            Spot::ThrottleKind => (0, LIMIT_KINDS.len() as u16 - 1),
            Spot::ThrottleLimit => (25, 100),
            Spot::P(_) | Spot::I(_) | Spot::D(_) => (0, if api < 44 { 200 } else { 250 }),
            // Betaflight takes 1.00 to 5.00 V and any order; no battery of an aircraft has such cells
            Spot::CellLowest => (250, self.get(Spot::CellWarning).unwrap_or(0).min(440)),
            Spot::CellWarning => (
                self.get(Spot::CellLowest).unwrap_or(500).max(250),
                self.get(Spot::CellFull).unwrap_or(0).min(440),
            ),
            Spot::CellFull => (self.get(Spot::CellWarning).unwrap_or(500).max(350), 440),
            Spot::Capacity => (0, 20_000),
        }
    }
}

impl Spot {
    pub fn all() -> impl Iterator<Item = Spot> {
        let axes = (0..3).flat_map(|a| {
            [
                Spot::RcRate(a),
                Spot::Super(a),
                Spot::Expo(a),
                Spot::P(a),
                Spot::I(a),
                Spot::D(a),
            ]
        });
        axes.chain([
            Spot::ThrottleKind,
            Spot::ThrottleLimit,
            Spot::CellLowest,
            Spot::CellWarning,
            Spot::CellFull,
            Spot::Capacity,
        ])
    }

    /// `true`: it belongs to the rate profile, `false`: to the PID profile.
    pub fn profile_kind(self) -> Option<bool> {
        match self {
            Spot::P(_) | Spot::I(_) | Spot::D(_) => Some(false),
            Spot::CellLowest | Spot::CellWarning | Spot::CellFull | Spot::Capacity => None,
            _ => Some(true),
        }
    }

    /// Which byte, and whether it is two of them.
    fn place(self) -> (usize, bool) {
        match self {
            Spot::RcRate(axis) => (RC_RATE[axis], false),
            Spot::Super(axis) => (SUPER[axis], false),
            Spot::Expo(axis) => (EXPO[axis], false),
            Spot::ThrottleKind => (LIMIT_KIND, false),
            Spot::ThrottleLimit => (LIMIT, false),
            Spot::P(axis) => (axis * 3, false),
            Spot::I(axis) => (axis * 3 + 1, false),
            Spot::D(axis) => (axis * 3 + 2, false),
            Spot::Capacity => (3, true),
            Spot::CellLowest => (7, true),
            Spot::CellFull => (9, true),
            Spot::CellWarning => (11, true),
        }
    }

    pub fn label(self) -> String {
        match self {
            Spot::RcRate(axis) => format!("{} rate", AXES[axis]),
            Spot::Super(axis) => format!("{} super rate", AXES[axis]),
            Spot::Expo(axis) => format!("{} expo", AXES[axis]),
            Spot::ThrottleKind => "Throttle limit".into(),
            Spot::ThrottleLimit => "Throttle limit at".into(),
            Spot::P(axis) => format!("{} P", AXES[axis]),
            Spot::I(axis) => format!("{} I", AXES[axis]),
            Spot::D(axis) => format!("{} D", AXES[axis]),
            Spot::CellLowest => "Minimum cell voltage".into(),
            Spot::CellWarning => "Warning cell voltage".into(),
            Spot::CellFull => "Maximum cell voltage".into(),
            Spot::Capacity => "Capacity".into(),
        }
    }

    pub fn show(self, value: u16) -> String {
        match self {
            Spot::CellLowest | Spot::CellWarning | Spot::CellFull => {
                format!("{}.{:02} V", value / 100, value % 100)
            }
            Spot::Capacity => format!("{value} mAh"),
            Spot::ThrottleLimit => format!("{value}%"),
            Spot::ThrottleKind => LIMIT_KINDS
                .get(usize::from(value))
                .map_or(value.to_string(), |k| (*k).into()),
            _ => value.to_string(),
        }
    }

    /// The small and the big step.
    pub fn steps(self) -> (u16, u16) {
        match self {
            Spot::Capacity => (50, 500),
            _ => (1, 10),
        }
    }
}

/// Only letters that Betaflight's own font has, and that its command line takes: else no backup brings the name back.
pub fn is_name(name: &str) -> bool {
    let is_good = |b: u8| (32..127).contains(&b) && !matches!(b, b'#' | b'?');
    name.len() <= NAME_MAX && name.bytes().all(is_good) && name.trim() == name
}

/// The first thing in `to` that is out of its limits and was not so in `from`.
pub fn not_allowed(from: &Values, to: &Values, api: u8) -> Option<String> {
    if to
        .name
        .as_ref()
        .is_some_and(|n| to.name != from.name && !is_name(n))
    {
        return Some("Craft name: character not supported".into());
    }
    let changed = Spot::all().filter(|s| to.get(*s).is_some() && to.get(*s) != from.get(*s));
    let mut out = changed.filter(|spot| {
        let (low, high) = to.limits(*spot, api);
        !to.get(*spot).is_some_and(|v| (low..=high).contains(&v))
    });
    out.next()
        .map(|spot| format!("{}: invalid value", spot.label()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{BATTERY, PIDS, RATES, VTX};

    fn values() -> Values {
        Values {
            name: Some("quad".into()),
            vtx: Some(VtxState::read(&VTX).unwrap().vtx),
            battery: Battery::read(&BATTERY),
            rate_profile: Some(1),
            pid_profile: Some(0),
            rates: [(1, Rates::read(&RATES).unwrap())].into(),
            pids: [(0, Pids::read(&PIDS).unwrap())].into(),
        }
    }

    #[test]
    fn any_profile_has_a_name() {
        let rates = Rates::read(&RATES).unwrap();
        assert_eq!(Part::Rates(0, rates.clone()).label(), "Rates of profile 1");
        assert_eq!(Part::Rates(255, rates).label(), "Rates of profile 256");
    }

    #[test]
    fn a_vtx_goes_back_as_betaflight_reads_it() {
        let state = VtxState::read(&VTX).unwrap();
        assert!(state.is_there);
        assert_eq!((state.bands, state.powers), (5, 3));
        let vtx = Vtx {
            band: 5,
            channel: 3,
            power: 2,
            pit: true,
            ..state.vtx.clone()
        };
        let place = 4 * 8 + 2;
        assert_eq!(vtx.write(), [place, 0, 2, 1, 1, 0, 0, 5, 3, 0, 0]);
        let free = Vtx {
            band: 0,
            channel: 0,
            mhz: 5800,
            ..vtx.clone()
        };
        assert_eq!(free.write(), [0xa8, 0x16, 2, 1, 1, 0, 0, 0, 0, 0xa8, 0x16]);
        assert!(
            vtx.is_same(&Vtx {
                mhz: 5732,
                ..vtx.clone()
            }),
            "its frequency follows"
        );
        assert!(!free.is_same(&Vtx {
            mhz: 5732,
            ..free.clone()
        }));
        for cut in 0..15 {
            assert_eq!(VtxState::read(&VTX[..cut]), None);
        }
        let mut none = VTX;
        none[0] = NO_VTX;
        assert!(!VtxState::read(&none).unwrap().is_there);
    }

    #[test]
    fn one_number_changes_one_byte() {
        let now = values();
        for spot in Spot::all() {
            let old = now.get(spot).unwrap();
            let new = now.set(spot, old ^ 1);
            assert_eq!(new.get(spot), Some(old ^ 1), "{spot:?}");
            let same = Spot::all().filter(|s| *s != spot);
            for other in same {
                assert_eq!(new.get(other), now.get(other), "{spot:?} moved {other:?}");
            }
            assert_eq!(now.parts(&new).len(), 1);
        }
    }

    #[test]
    fn the_places_are_betaflights() {
        let v = values();
        assert_eq!(
            [
                v.get(Spot::RcRate(0)),
                v.get(Spot::RcRate(1)),
                v.get(Spot::RcRate(2))
            ],
            [Some(7), Some(12), Some(11)]
        );
        assert_eq!(
            [
                v.get(Spot::Expo(0)),
                v.get(Spot::Expo(1)),
                v.get(Spot::Expo(2))
            ],
            [Some(1), Some(13), Some(10)]
        );
        assert_eq!(
            [v.get(Spot::P(0)), v.get(Spot::I(1)), v.get(Spot::D(2))],
            [Some(45), Some(84), Some(0)]
        );
        assert_eq!(v.get(Spot::CellLowest), Some(330));
        assert_eq!(v.get(Spot::CellFull), Some(430));
        assert_eq!(v.get(Spot::CellWarning), Some(350));
        assert_eq!(v.get(Spot::Capacity), Some(1500));
        assert_eq!(v.rates.get(1).unwrap().kind_name(), "Actual");
    }

    #[test]
    fn limits_count_for_what_was_changed() {
        let now = values();
        assert_eq!(not_allowed(&now, &now, 46), None);
        for (spot, good, bad) in [
            (Spot::RcRate(0), 200, 201),
            (Spot::RcRate(0), 1, 0),
            (Spot::Expo(2), 100, 101),
            (Spot::P(1), 250, 251),
            (Spot::ThrottleLimit, 25, 24),
            (Spot::ThrottleKind, 2, 3),
            (Spot::CellWarning, 430, 431),
            (Spot::CellLowest, 250, 249),
            (Spot::CellFull, 440, 441),
            (Spot::Capacity, 20_000, 20_001),
        ] {
            assert_eq!(
                not_allowed(&now, &now.set(spot, good), 46),
                None,
                "{spot:?} {good}"
            );
            assert!(
                not_allowed(&now, &now.set(spot, bad), 46).is_some(),
                "{spot:?} {bad}"
            );
        }
        assert!(not_allowed(&now, &now.set(Spot::P(0), 201), 43).is_some());
        // Betaflight sends what it has: that alone is no reason to refuse another change
        let odd = now.set(Spot::ThrottleLimit, 10);
        assert_eq!(not_allowed(&odd, &odd.set(Spot::P(0), 50), 46), None);
        for bad in ["Dröhne", "12345678901234567", " a", "a\u{7}"] {
            let new = Values {
                name: Some(bad.into()),
                ..now.clone()
            };
            assert!(not_allowed(&now, &new, 46).is_some(), "{bad}");
        }
    }

    #[test]
    fn a_battery_says_its_volts_twice() {
        let new = values().set(Spot::CellLowest, 344);
        assert_eq!(new.battery.unwrap().write()[..3], [34, 43, 35]);
    }

    #[test]
    fn active_profiles_are_chosen_last() {
        let now = values();
        let to = Values {
            rate_profile: Some(0),
            rates: [(1, now.set(Spot::Expo(0), 9).rates.get(1).unwrap().clone())].into(),
            ..Values::default()
        };
        let labels: Vec<_> = now.parts(&to).iter().map(Part::label).collect();
        assert_eq!(labels, ["Rates of profile 2", "Rate profile"]);
        assert_eq!(now.with(&to).rate_profile, Some(0));
        assert_eq!(now.with(&to).name.as_deref(), Some("quad"));
    }
}
