//! The video systems and their channels, as the four receivers know them. Only what the radio reaches: 5470-5969 MHz.

use std::sync::OnceLock;

use crate::receivers::{kept, Brought};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Dji,
    Analog,
    Fpvos,
    Hdzero,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Channel {
    pub label: &'static str,
    pub mhz: i32,
}

#[derive(Clone, Copy)]
pub struct About {
    /// In run/radio/want; DJI's is "none"
    pub id: &'static str,
    pub name: &'static str,
    pub help: &'static str,
    /// Row by row, as the grid shows them
    pub channels: &'static [&'static [Channel]],
    /// The channel of a new aircraft
    pub usual: &'static str,
    /// Of the drawing
    pub rotor: i32,
}

/// The other program that receives analog video; the user sees one Analog
pub const RAVEN: &str = "raven";

/// The installed part that a receiver is, by its name in run/radio/want
pub fn part_of(engine: &str) -> &str {
    if engine == RAVEN {
        "twotoz_analog"
    } else {
        engine
    }
}

const fn ch(label: &'static str, mhz: i32) -> Channel {
    Channel { label, mhz }
}

const RACE: &[Channel] = &[ch("R1", 5658), ch("R2", 5695), ch("R3", 5732), ch("R4", 5769), ch("R5", 5806), ch("R6", 5843), ch("R7", 5880), ch("R8", 5917)];

const ANALOG: &[&[Channel]] = &[
    &[ch("A1", 5865), ch("A2", 5845), ch("A3", 5825), ch("A4", 5805), ch("A5", 5785), ch("A6", 5765), ch("A7", 5745), ch("A8", 5725)],
    &[ch("B1", 5733), ch("B2", 5752), ch("B3", 5771), ch("B4", 5790), ch("B5", 5809), ch("B6", 5828), ch("B7", 5847), ch("B8", 5866)],
    &[ch("E1", 5705), ch("E2", 5685), ch("E3", 5665), ch("E4", 5645), ch("E5", 5885), ch("E6", 5905), ch("E7", 5925), ch("E8", 5945)],
    &[ch("F1", 5740), ch("F2", 5760), ch("F3", 5780), ch("F4", 5800), ch("F5", 5820), ch("F6", 5840), ch("F7", 5860), ch("F8", 5880)],
    RACE,
];
const FPVOS: &[&[Channel]] = &[&[ch("CH 23", 5740), ch("CH 24", 5770), ch("CH 25", 5805), ch("CH 15", 5839)]];
const HDZERO: &[&[Channel]] = &[
    RACE,
    &[ch("E1", 5705), ch("F1", 5740), ch("F2", 5760), ch("F4", 5800)],
    &[ch("L4", 5473), ch("L5", 5510), ch("L6", 5547), ch("L7", 5584), ch("L8", 5621)],
];

const ABOUT: [About; 4] = [
    About { id: "none", name: "DJI", help: "DJI menus and drones", channels: &[], usual: "", rotor: 22 },
    About { id: "analog", name: "Analog", help: "5.8 GHz analog video", channels: ANALOG, usual: "R5", rotor: 28 },
    About { id: "fpvos", name: "fpvOS", help: "Digital link, one-time pairing", channels: FPVOS, usual: "CH 15", rotor: 25 },
    About { id: "open_ofdm", name: "HDZero", help: "OpenOFDM, receive only", channels: HDZERO, usual: "R1", rotor: 25 },
];

static OF_PACKAGES: OnceLock<[About; 4]> = OnceLock::new();

/// Once, before anything is shown. Raven is behind Analog's name, so its file changes nothing here
pub fn take(brought: &[Brought]) {
    let _ = OF_PACKAGES.set(with(brought));
}

fn with(brought: &[Brought]) -> [About; 4] {
    ABOUT.map(|own| match brought.iter().find(|b| b.engine == own.id).map(|b| &b.what) {
        Some(Ok(f)) => About { name: kept(&f.name), help: kept(&f.help), usual: kept(&f.usual), channels: f.kept(), ..own },
        _ => own,
    })
}

impl Source {
    pub const ALL: [Source; 4] = [Source::Dji, Source::Analog, Source::Fpvos, Source::Hdzero];

    pub fn about(self) -> &'static About {
        &OF_PACKAGES.get().unwrap_or(&ABOUT)[self as usize]
    }

    /// Also a channel that only Home's own list has: an aircraft on it is kept, though it cannot be started
    pub fn knows(self, label: &str) -> bool {
        self.mhz(label).is_some() || ABOUT[self as usize].channels.iter().copied().flatten().any(|c| c.label == label)
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let by_id = Self::ALL.into_iter().find(|s| s.about().id == id);
        by_id.or((id == RAVEN).then_some(Source::Analog))
    }

    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % Self::ALL.len()]
    }

    /// `None`: not in its list
    pub fn mhz(self, label: &str) -> Option<i32> {
        self.about().channels.iter().copied().flatten().find(|c| c.label == label).map(|c| c.mhz)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As long as some of Home is C there are two lists
    #[test]
    fn the_same_as_in_c() {
        let c = include_str!("../../../home/ui/channels.c");
        let lines = |rows: &[&[Channel]]| {
            let row = |r: &&[Channel]| r.iter().map(|c| format!("{{ \"{}\", {} }}", c.label, c.mhz)).collect::<Vec<_>>().join(", ");
            rows.iter().map(row).collect::<Vec<_>>()
        };
        for rows in [ANALOG, FPVOS, HDZERO] {
            let all = lines(rows).join(", END,\n    ");
            assert!(c.contains(&all), "{all}");
        }
        for a in &ABOUT {
            assert!(c.contains(&format!("{{ \"{}\", \"{}\", \"{}\", ", a.id, a.name, a.help)), "{}", a.id);
            assert!(c.contains(&format!("\"{}\", {} }},", a.usual, a.rotor)), "{}", a.id);
        }
    }

    #[test]
    fn of_a_package() {
        let file = crate::receivers::File::parse("receiver=1\nsource=fpvos\nname=New\nhelp=h\nusual=X\nchannel=X 5800\n").unwrap();
        let all = with(&[Brought { engine: "fpvos", what: Ok(file) }, Brought { engine: "open_ofdm", what: Err("x".into()) }]);
        assert_eq!((all[2].name, all[2].usual, all[2].channels[0][0].mhz, all[2].rotor), ("New", "X", 5800, 25));
        assert_eq!((all[1].channels, all[3].channels), (ANALOG, HDZERO));
    }

    #[test]
    fn by_name() {
        assert_eq!((Source::from_id("raven"), Source::from_id("none"), Source::from_id("wifi")), (Some(Source::Analog), Some(Source::Dji), None));
        assert_eq!((Source::Hdzero.mhz("F4"), Source::Hdzero.mhz("F3"), Source::Dji.mhz("")), (Some(5800), None, None));
    }
}
