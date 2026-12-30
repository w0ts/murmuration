//! What the flight controller says about itself. The places of the bytes are those of Betaflight 4.1 to 2026.12 (MSP API
//! 1.42 to 1.49), `src/main/msp/msp.c` there.

pub fn u16_at(p: &[u8], at: usize) -> Option<u16> {
    let two = p.get(at..at + 2)?;
    Some(u16::from_le_bytes([two[0], two[1]]))
}

fn text(p: &[u8]) -> String {
    let end = p.iter().position(|b| *b == 0).unwrap_or(p.len());
    let clean = |b: &u8| {
        if (32..127).contains(b) {
            *b as char
        } else {
            '?'
        }
    };
    p[..end].iter().map(clean).collect::<String>().trim().into()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Identity {
    /// Its own number, so that the old values of one aircraft never go to another.
    pub uid: String,
    /// `BTFL` for Betaflight.
    pub variant: String,
    pub version: String,
    pub api: (u8, u8),
    pub board: String,
}

/// The oldest and the newest MSP that this was checked against.
const KNOWN: std::ops::RangeInclusive<u8> = 42..=49;

impl Identity {
    /// Why nothing may be written to it.
    pub fn only_shown(&self) -> Option<&'static str> {
        if self.variant != "BTFL" {
            return Some("Not Betaflight. Read only");
        }
        match self.api {
            (1, minor) if KNOWN.contains(&minor) => None,
            (1, minor) if minor < *KNOWN.start() => Some("Betaflight older than 4.1. Read only"),
            _ => Some("Betaflight version not supported yet. Read only"),
        }
    }

    pub fn name(&self) -> String {
        let variant = match self.variant.as_str() {
            "BTFL" => "Betaflight",
            "INAV" => "INAV",
            other => other,
        };
        format!("{variant} {}", self.version)
    }
}

pub fn variant(p: &[u8]) -> Option<String> {
    p.get(..4).map(text)
}

pub fn version(p: &[u8]) -> Option<String> {
    match p {
        // since 2025 the first number is the year
        [year, month, patch, ..] if *year >= 20 => Some(format!("20{year}.{month}.{patch}")),
        [major, minor, patch, ..] => Some(format!("{major}.{minor}.{patch}")),
        _ => None,
    }
}

pub fn api(p: &[u8]) -> Option<(u8, u8)> {
    Some((*p.get(1)?, *p.get(2)?))
}

/// The name of its target; older ones have only four letters.
pub fn board(p: &[u8]) -> Option<String> {
    let short = text(p.get(..4)?);
    let long = p.get(8).and_then(|n| p.get(9..9 + *n as usize)).map(text);
    Some(long.filter(|l| !l.is_empty()).unwrap_or(short))
}

pub fn uid(p: &[u8]) -> Option<String> {
    Some(p.get(..12)?.iter().map(|b| format!("{b:02x}")).collect())
}

/// The same number as its command line prints it: three words of 32 bits, where MSP sends the lowest byte of each first.
pub fn printed_uid(said: &str) -> Option<String> {
    let number = said.trim().strip_prefix("mcu_id ")?;
    if number.len() != 24 || !number.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let two = |word: usize, byte: usize| &number[word * 8 + byte * 2..][..2];
    let all = (0..3).flat_map(|w| (0..4).rev().map(move |b| two(w, b)));
    Some(all.collect::<String>().to_lowercase())
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub armed: bool,
    pub has_level: bool,
    pub pid_profile: u8,
    pub pid_profiles: u8,
    pub rate_profile: u8,
    /// None: this version has no such profiles.
    pub battery_profile: Option<u8>,
    pub load: u16,
    /// Why it does not arm, a bit for each reason; the last of `reasons` is the arm switch.
    pub blocks: u32,
    pub reasons: u8,
}

const LEVEL_SENSOR: u16 = 1;
/// The arm switch is always the first of the flight modes that it sends (`packFlightModeFlags`).
const ARMED: u8 = 1;
const CALIBRATING: u32 = 1 << 12;

const REASONS: [&str; 25] = [
    "no gyro",
    "failsafe",
    "no RC signal",
    "RC signal just recovered",
    "failsafe switch",
    "runaway take-off",
    "crash detected",
    "throttle not low",
    "not level",
    "boot grace time",
    "prearm switch is off",
    "CPU load too high",
    "calibrating",
    "CLI active",
    "CMS menu active",
    "BST",
    "blocked by configurator",
    "paralyzed",
    "no GPS fix",
    "GPS rescue switch",
    "no motor telemetry",
    "restart required",
    "DShot",
    "accelerometer not calibrated",
    "no motor protocol",
];

impl Status {
    pub fn read(p: &[u8]) -> Option<Self> {
        let more = (*p.get(15)? & 15) as usize;
        let blocks = p.get(17 + more..21 + more);
        Some(Status {
            armed: p[6] & ARMED != 0,
            has_level: u16_at(p, 4)? & LEVEL_SENSOR != 0,
            pid_profile: p[10],
            load: u16_at(p, 11)?,
            pid_profiles: p[13],
            rate_profile: p[14],
            // after the blocks: 1 for the restart, 2 for the temperature, 1 for the count of rate profiles, 1 for these
            battery_profile: p.get(26 + more).copied(),
            reasons: blocks.map_or(0, |_| p[16 + more]),
            blocks: blocks.map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        })
    }

    pub fn is_calibrating(&self) -> bool {
        self.blocks & CALIBRATING != 0
    }

    /// In words. The arm switch only when it is the only reason: it is on in every other case too.
    pub fn why_not_armed(&self) -> Vec<&'static str> {
        let switch = self.reasons.checked_sub(1).map(u32::from);
        let on = (0..32).filter(|bit| self.blocks >> bit & 1 == 1);
        let named: Vec<_> = on
            .filter(|bit| Some(*bit) != switch)
            .map(|bit| {
                REASONS
                    .get(bit as usize)
                    .copied()
                    .unwrap_or("another reason")
            })
            .collect();
        if named.is_empty() && self.blocks != 0 {
            return vec!["arm switch on"];
        }
        named
    }
}

/// In hundredths of a volt.
pub fn voltage(p: &[u8]) -> Option<u16> {
    u16_at(p, 7).or_else(|| p.first().map(|tenths| u16::from(*tenths) * 10))
}

/// A band of the flight controller's own table of channels.
#[derive(Clone, Debug, PartialEq)]
pub struct Band {
    pub letter: char,
    pub mhz: Vec<u16>,
}

pub fn band(p: &[u8]) -> Option<Band> {
    let name = *p.get(1)? as usize;
    let rest = p.get(2 + name..)?;
    let count = *rest.get(2)? as usize;
    let mhz = (0..count)
        .map(|i| u16_at(rest, 3 + 2 * i))
        .collect::<Option<_>>()?;
    let letter = Some(*rest.first()? as char).filter(char::is_ascii_graphic);
    Some(Band {
        letter: letter.unwrap_or('?'),
        mhz,
    })
}

pub fn power(p: &[u8]) -> Option<String> {
    let label = text(p.get(4..4 + *p.get(3)? as usize)?);
    Some(if label.is_empty() {
        u16_at(p, 1)?.to_string()
    } else {
        label
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Betaflight 4.5 sends it, with 3 more bytes of flight modes.
    fn status(modes: u8, blocks: u32) -> Vec<u8> {
        let mut p = vec![
            125, 0, 0, 0, 0x21, 0, modes, 0, 0, 0, 1, 12, 0, 4, 2, 0x03, 9, 9, 9, 26,
        ];
        p.extend(blocks.to_le_bytes());
        p.extend([0, 40, 0]);
        p
    }

    #[test]
    fn both_ways_to_say_the_number_are_the_same() {
        let bytes: Vec<u8> = (0..12).collect();
        let printed = "\nmcu_id 03020100070605040b0a0908\n";
        assert_eq!(printed_uid(printed), uid(&bytes));
        for odd in ["", "mcu_id 0302", "mcu_id 03020100070605040b0a09zz", "x"] {
            assert_eq!(printed_uid(odd), None);
        }
    }

    #[test]
    fn a_status_is_read() {
        let s = Status::read(&status(0, 1 << 7 | 1 << 16 | 1 << 25)).unwrap();
        assert!(!s.armed && s.has_level && !s.is_calibrating());
        assert_eq!(
            (s.pid_profile, s.pid_profiles, s.rate_profile, s.load),
            (1, 4, 2, 12)
        );
        assert_eq!(
            s.why_not_armed(),
            ["throttle not low", "blocked by configurator"]
        );
        assert!(Status::read(&status(1, 0)).unwrap().armed);
        assert!(!Status::read(&status(2, 0)).unwrap().armed, "another mode");
        assert_eq!(
            Status::read(&status(0, 1 << 25)).unwrap().why_not_armed(),
            ["arm switch on"]
        );
        assert!(Status::read(&status(0, 1 << 12)).unwrap().is_calibrating());
        for cut in 0..16 {
            assert_eq!(Status::read(&status(0, 0)[..cut]), None);
        }
        assert_eq!(Status::read(&status(0, 1)[..20]).unwrap().blocks, 0);
    }

    #[test]
    fn battery_profiles_are_seen() {
        let old = [status(0, 0), vec![4]].concat();
        assert_eq!(Status::read(&old).unwrap().battery_profile, None);
        let new = [old, vec![3, 2]].concat();
        assert_eq!(Status::read(&new).unwrap().battery_profile, Some(2));
    }

    #[test]
    fn who_it_is() {
        let mut it = Identity {
            variant: variant(b"BTFL").unwrap(),
            ..Identity::default()
        };
        it.version = version(&[4, 5, 1]).unwrap();
        it.api = api(&[0, 1, 46]).unwrap();
        assert_eq!(
            (it.name().as_str(), it.only_shown()),
            ("Betaflight 4.5.1", None)
        );
        assert_eq!(version(&[25, 12, 1]).unwrap(), "2025.12.1");
        for (api, variant) in [
            ((1, 41), "BTFL"),
            ((1, 50), "BTFL"),
            ((2, 45), "BTFL"),
            ((1, 46), "INAV"),
        ] {
            let other = Identity {
                api,
                variant: variant.into(),
                ..it.clone()
            };
            assert!(other.only_shown().is_some(), "{api:?} {variant}");
        }
        assert_eq!(board(b"S405\0\0\x02\x1f\x04F405").unwrap(), "F405");
        assert_eq!(board(b"S405").unwrap(), "S405");
        assert_eq!(uid(&[0xab; 12]).unwrap(), "ab".repeat(12));
        assert_eq!(uid(&[1; 11]), None);
    }

    #[test]
    fn its_tables() {
        let p = [
            5, 8, b'R', b'A', b'C', b'E', 0, 0, 0, 0, b'R', 1, 2, 0x1a, 0x16, 0x3f, 0x16,
        ];
        assert_eq!(
            band(&p),
            Some(Band {
                letter: 'R',
                mhz: vec![5658, 5695]
            })
        );
        assert_eq!(band(&p[..16]), None);
        assert_eq!(power(&[2, 200, 0, 3, b'2', b'0', b'0']).unwrap(), "200");
        assert_eq!(power(&[2, 25, 0, 0]).unwrap(), "25");
        assert_eq!(voltage(&[168, 0, 0, 0, 0, 0, 0, 0x94, 0x06]), Some(1684));
        assert_eq!(voltage(&[168]), Some(1680));
    }
}
