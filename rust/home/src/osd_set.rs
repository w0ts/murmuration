//! What the goggles show over a receiver's picture, and where: for all receivers, and for each of them what it has of its own.
//! One text file, written whole or not at all; a line that is missing is as it was in the beginning:
//!
//! ```text
//! battery=always          a sign (Sign::KEYS): always, change, off
//! place=top  side=middle  down=0  across=0  size=normal          a line each
//! fpvos.battery=off       the same of one receiver only
//! ```

use std::io;
use std::path::Path;

use crate::channels::Source;
use crate::notes::{self, field};
use crate::scan::number;

const FILE: u64 = 4096;
pub const SIGNS: usize = 13;
/// Steps of the place, to each side
pub const STEPS: i32 = 12;

/// In the order of the page
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Sign {
    Antennas,
    Channel,
    Battery,
    Level,
    Recording,
    BitRate,
    Latency,
    Clock,
    Card,
    Picture,
    Heat,
    Loss,
    Aircraft,
}

impl Sign {
    pub const ALL: [Sign; SIGNS] = [
        Sign::Antennas,
        Sign::Channel,
        Sign::Battery,
        Sign::Level,
        Sign::Recording,
        Sign::BitRate,
        Sign::Latency,
        Sign::Clock,
        Sign::Card,
        Sign::Picture,
        Sign::Heat,
        Sign::Loss,
        Sign::Aircraft,
    ];
    const KEYS: [&'static str; SIGNS] =
        ["antennas", "channel", "battery", "level", "recording", "bitrate", "latency", "clock", "card", "picture", "heat", "loss", "aircraft"];

    fn key(self) -> &'static str {
        Self::KEYS[self as usize]
    }

    pub fn label(self) -> &'static str {
        match self {
            Sign::Antennas => "Antennas",
            Sign::Channel => "Channel",
            Sign::Battery => "Goggles battery",
            Sign::Level => "Signal (dB)",
            Sign::Recording => "Recording",
            Sign::BitRate => "Bit rate",
            Sign::Latency => "Latency",
            Sign::Clock => "Clock",
            Sign::Card => "DVR time left",
            Sign::Picture => "Video format",
            Sign::Heat => "Air unit temperature",
            Sign::Loss => "Packet loss",
            Sign::Aircraft => "Drone battery",
        }
    }

    /// Whether this receiver can tell it at all. A sign it does not know is not in its settings
    pub fn is_of(self, source: Source) -> bool {
        match self {
            Sign::BitRate | Sign::Latency => matches!(source, Source::Fpvos | Source::Dji),
            Sign::Heat | Sign::Loss => source == Source::Fpvos,
            Sign::Level => matches!(source, Source::Analog | Source::Hdzero),
            // DJI chooses its channel by itself
            Sign::Channel | Sign::Picture => source != Source::Dji,
            // over its own picture DJI's stay
            Sign::Clock | Sign::Card => source != Source::Dji,
            Sign::Aircraft => source == Source::Dji,
            _ => true,
        }
    }

    /// Only when it is asked for. DJI's own sign of the aircraft's battery always stays, since it warns
    pub fn is_extra(self) -> bool {
        matches!(self, Sign::Picture | Sign::Heat | Sign::Loss | Sign::Aircraft)
    }
}

/// A setting with a few values, in their order
pub trait Choice: Copy + PartialEq + Sized + 'static {
    /// In the file, and on the page
    const ALL: &'static [(Self, &'static str, &'static str)];

    fn row(self) -> &'static (Self, &'static str, &'static str) {
        Self::ALL.iter().find(|r| r.0 == self).unwrap_or(&Self::ALL[0])
    }
    fn say(self) -> &'static str {
        self.row().2
    }
    fn read(text: &str) -> Option<Self> {
        Self::ALL.iter().find(|r| r.1 == text).map(|r| r.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Always,
    /// For some seconds
    Change,
    Off,
}

impl Choice for When {
    const ALL: &'static [(Self, &'static str, &'static str)] =
        &[(When::Always, "always", "Always"), (When::Change, "change", "After a change"), (When::Off, "off", "Off")];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
}

impl Choice for Edge {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[(Edge::Top, "top", "Top"), (Edge::Bottom, "bottom", "Bottom")];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    Left,
    #[default]
    Middle,
    Right,
}

impl Choice for Side {
    const ALL: &'static [(Self, &'static str, &'static str)] =
        &[(Side::Left, "left", "Left"), (Side::Middle, "middle", "Middle"), (Side::Right, "right", "Right")];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Size {
    #[default]
    Normal,
    Large,
}

impl Choice for Size {
    const ALL: &'static [(Self, &'static str, &'static str)] = &[(Size::Normal, "normal", "Normal"), (Size::Large, "large", "Large")];
}

/// What holds for one receiver in the end
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Set {
    pub when: [When; SIGNS],
    pub place: Edge,
    pub side: Side,
    /// Steps from there
    pub down: i32,
    pub across: i32,
    pub size: Size,
}

impl Default for Set {
    fn default() -> Self {
        let when = Sign::ALL.map(|s| if s.is_extra() { When::Off } else { When::Always });
        Self { when, place: Edge::default(), side: Side::default(), down: 0, across: 0, size: Size::default() }
    }
}

/// `None`: as for all
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Own {
    pub when: [Option<When>; SIGNS],
    pub place: Option<Edge>,
    pub side: Option<Side>,
    pub down: Option<i32>,
    pub across: Option<i32>,
    pub size: Option<Size>,
}

const N: usize = 4;
/// Those that show something of ours over their picture
pub const RECEIVERS: [(Source, &str, &str); N] =
    [(Source::Analog, "analog", "Analog"), (Source::Hdzero, "open_ofdm", "HDZero"), (Source::Fpvos, "fpvos", "fpvOS"), (Source::Dji, "dji", "DJI")];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OsdSet {
    pub all: Set,
    /// In the order of RECEIVERS
    pub own: [Own; N],
}

fn step(text: Option<&str>) -> Option<i32> {
    let (n, rest) = number(text?)?;
    rest.is_empty().then_some(n.clamp(-i64::from(STEPS), i64::from(STEPS)) as i32)
}

impl Own {
    /// `before`: of its keys, "fpvos." or nothing
    fn read(text: &str, before: &str) -> Self {
        let get = |key: &str| field(text, &format!("{before}{key}"));
        Self {
            when: Sign::ALL.map(|s| get(s.key()).and_then(When::read)),
            place: get("place").and_then(Edge::read),
            side: get("side").and_then(Side::read),
            down: step(get("down")),
            across: step(get("across")),
            size: get("size").and_then(Size::read),
        }
    }

    fn write(&self, before: &str, out: &mut String) {
        let mut line = |key: &str, value: Option<&str>| {
            if let Some(value) = value {
                out.push_str(&format!("{before}{key}={value}\n"));
            }
        };
        for (sign, when) in Sign::ALL.iter().zip(self.when) {
            line(sign.key(), when.map(|w| w.row().1));
        }
        line("place", self.place.map(|v| v.row().1));
        line("side", self.side.map(|v| v.row().1));
        line("down", self.down.map(|n| n.to_string()).as_deref());
        line("across", self.across.map(|n| n.to_string()).as_deref());
        line("size", self.size.map(|v| v.row().1));
    }

    fn over(&self, all: &Set) -> Set {
        Set {
            when: std::array::from_fn(|i| self.when[i].unwrap_or(all.when[i])),
            place: self.place.unwrap_or(all.place),
            side: self.side.unwrap_or(all.side),
            down: self.down.unwrap_or(all.down),
            across: self.across.unwrap_or(all.across),
            size: self.size.unwrap_or(all.size),
        }
    }
}

impl Set {
    fn whole(&self) -> Own {
        Own {
            when: self.when.map(Some),
            place: Some(self.place),
            side: Some(self.side),
            down: Some(self.down),
            across: Some(self.across),
            size: Some(self.size),
        }
    }
}

impl OsdSet {
    pub fn parse(text: &str) -> Self {
        Self { all: Own::read(text, "").over(&Set::default()), own: RECEIVERS.map(|(_, name, _)| Own::read(text, &format!("{name}."))) }
    }

    pub fn load(path: &Path) -> Self {
        Self::parse(&notes::read(path, FILE).unwrap_or_default())
    }

    fn text(&self) -> String {
        let mut out = String::new();
        self.all.whole().write("", &mut out);
        for (own, (_, name, _)) in self.own.iter().zip(RECEIVERS) {
            own.write(&format!("{name}."), &mut out);
        }
        out
    }

    pub fn store(&self, path: &Path) -> io::Result<()> {
        notes::store(path, &self.text())
    }

    /// What holds for this receiver. A sign that it does not know has its place all the same: the others stay where they are
    pub fn of(&self, source: Source) -> Set {
        RECEIVERS.iter().position(|r| r.0 == source).map_or(self.all, |i| self.own[i].over(&self.all))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_back_as_it_was() {
        let mut o = OsdSet::default();
        assert_eq!(OsdSet::parse(""), o);
        o.all.when[Sign::Clock as usize] = When::Change;
        o.all.down = -3;
        o.own[2].when[Sign::Latency as usize] = Some(When::Off);
        o.own[0].side = Some(Side::Right);
        assert_eq!(OsdSet::parse(&o.text()), o);
        assert_eq!(OsdSet::parse("place=nowhere\ndown=99\nacross=x\n").all, Set { down: STEPS, ..Set::default() });
    }

    #[test]
    fn a_receiver_has_its_own_and_only_what_it_knows() {
        let o = OsdSet::parse("battery=off\nopen_ofdm.battery=always\nfpvos.side=left\n");
        let when = |source, sign: Sign| o.of(source).when[sign as usize];
        assert_eq!((when(Source::Hdzero, Sign::Battery), when(Source::Analog, Sign::Battery)), (When::Always, When::Off));
        assert!(Sign::Latency.is_of(Source::Fpvos) && !Sign::Latency.is_of(Source::Hdzero) && !Sign::BitRate.is_of(Source::Analog));
        assert_eq!((o.of(Source::Fpvos).side, o.of(Source::Analog).side), (Side::Left, Side::Middle));
    }
}
