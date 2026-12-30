//! The file of the old values: a line for each, its bytes in hexadecimal digits as the flight controller sent them, and a sum
//! at the end. A file with anything odd in it is not read at all: its values would be written to a flight controller.
//!
//! ```text
//! betaflight 1
//! saved
//! old name 0 71756164
//! now rates 1 07014344...
//! sum 1f2e3d4c
//! ```

use crate::keep::{Begun, Kept};
use crate::profiles::Profiles;
use crate::values::{Battery, Pids, Rates, Values, Vtx};

/// The number is this format's.
const HEAD: &str = "betaflight 1";
const SUM: &str = "sum ";
const SAVED: &str = "saved";
const STORED: &str = "stored";
const TRIED: &str = "tried";
const FORTH: &str = "begun forth";
const BACK: &str = "begun back";
/// The longest one that a flight controller sends is much shorter.
const MOST: usize = 255;

/// FNV-1a: finds a file that is damaged, no more.
pub fn sum(text: &str) -> u32 {
    let step = |sum: u32, b: u8| (sum ^ u32::from(b)).wrapping_mul(0x0100_0193);
    text.bytes().fold(0x811c_9dc5, step)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.as_bytes();
    if digits.len() % 2 != 0 || digits.len() > 2 * MOST {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16);
    let byte = |two: &[u8]| u8::try_from(digit(two[0])? * 16 + digit(two[1])?).ok();
    digits.chunks(2).map(byte).collect()
}

fn lines(text: &mut String, whose: &str, values: &Values) {
    let mut line = |what: &str, profile: u8, bytes: &[u8]| {
        *text += &format!("{whose} {what} {profile} {}\n", hex(bytes));
    };
    if let Some(name) = &values.name {
        line("name", 0, name.as_bytes());
    }
    if let Some(vtx) = &values.vtx {
        line("vtx", 0, &vtx.to_bytes());
    }
    if let Some(battery) = &values.battery {
        line("battery", 0, battery.bytes());
    }
    if let Some(profile) = values.rate_profile {
        line("rate_profile", profile, &[]);
    }
    if let Some(profile) = values.pid_profile {
        line("pid_profile", profile, &[]);
    }
    for (profile, rates) in values.rates.iter() {
        line("rates", *profile, rates.bytes());
    }
    for (profile, pids) in values.pids.iter() {
        line("pids", *profile, pids.bytes());
    }
}

/// What a line says, on its own.
fn value(what: &str, profile: u8, bytes: &[u8]) -> Option<Values> {
    let none = Values::default();
    Some(match what {
        "name" => Values {
            name: Some(String::from_utf8(bytes.into()).ok()?),
            ..none
        },
        "vtx" => Values {
            vtx: Some(Vtx::from_bytes(bytes)?),
            ..none
        },
        "battery" => Values {
            battery: Some(Battery::read(bytes)?),
            ..none
        },
        "rate_profile" => Values {
            rate_profile: Some(profile),
            ..none
        },
        "pid_profile" => Values {
            pid_profile: Some(profile),
            ..none
        },
        "rates" => Values {
            rates: Profiles::one(profile, Some(Rates::read(bytes)?)),
            ..none
        },
        "pids" => Values {
            pids: Profiles::one(profile, Some(Pids::read(bytes)?)),
            ..none
        },
        _ => return None,
    })
}

pub fn write(kept: &Kept) -> String {
    let mut text = format!("{HEAD}\n");
    let mut mark = |is: bool, what: &str| {
        if is {
            text += what;
            text += "\n";
        }
    };
    let back = kept.begun.as_ref().map(|b| b.back);
    mark(kept.saved, SAVED);
    mark(kept.stored.is_some(), STORED);
    mark(kept.tried.is_some(), TRIED);
    mark(back == Some(false), FORTH);
    mark(back == Some(true), BACK);
    lines(&mut text, "old", &kept.old);
    lines(&mut text, "now", &kept.now);
    lines(&mut text, "at", &kept.at);
    if let Some(stored) = &kept.stored {
        lines(&mut text, STORED, stored);
    }
    if let Some(tried) = &kept.tried {
        lines(&mut text, TRIED, tried);
    }
    if let Some(begun) = &kept.begun {
        lines(&mut text, "begun", &begun.to);
    }
    format!("{text}{SUM}{:08x}\n", sum(&text))
}

pub fn read(text: &str) -> Option<Kept> {
    let end = text.rfind(SUM)?;
    let (all, last) = text.split_at(end);
    if last != format!("{SUM}{:08x}\n", sum(all)) {
        return None;
    }
    let mut all = all.lines();
    if all.next()? != HEAD {
        return None;
    }
    let begun = |back| Begun {
        to: Values::default(),
        back,
    };
    all.try_fold(Kept::default(), |kept, line| {
        Some(match line {
            SAVED => Kept {
                saved: true,
                ..kept
            },
            STORED => Kept {
                stored: Some(Values::default()),
                ..kept
            },
            TRIED => Kept {
                tried: Some(Values::default()),
                ..kept
            },
            FORTH => Kept {
                begun: Some(begun(false)),
                ..kept
            },
            BACK => Kept {
                begun: Some(begun(true)),
                ..kept
            },
            _ => with_line(kept, line)?,
        })
    })
}

fn with_line(mut kept: Kept, line: &str) -> Option<Kept> {
    let mut words = line.split(' ');
    let (whose, what) = (words.next()?, words.next()?);
    let (profile, bytes) = (words.next()?.parse().ok()?, unhex(words.next()?)?);
    let one = value(what, profile, &bytes)?;
    let place = match whose {
        "old" => &mut kept.old,
        "now" => &mut kept.now,
        "at" => &mut kept.at,
        STORED => kept.stored.as_mut()?,
        TRIED => kept.tried.as_mut()?,
        "begun" => &mut kept.begun.as_mut()?.to,
        _ => return None,
    };
    *place = place.with(&one);
    words.next().is_none().then_some(kept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{BATTERY, PIDS, RATES, VTX};
    use crate::values::VtxState;

    fn full(name: &str) -> Values {
        let rates = Rates::read(&RATES).unwrap();
        Values {
            name: Some(name.into()),
            vtx: Some(VtxState::read(&VTX).unwrap().vtx),
            battery: Battery::read(&BATTERY),
            rate_profile: Some(2),
            pid_profile: Some(0),
            rates: [(0, rates.clone()), (2, rates)].into(),
            pids: [(0, Pids::read(&PIDS).unwrap())].into(),
        }
    }

    fn all() -> Kept {
        Kept {
            old: full("quad"),
            now: full(""),
            saved: true,
            stored: Some(full("a b")),
            tried: Some(full("c")),
            begun: Some(Begun {
                to: full("x"),
                back: true,
            }),
            at: Values {
                rate_profile: Some(255),
                ..Values::default()
            },
        }
    }

    #[test]
    fn it_comes_back_as_it_was() {
        let empty = Kept {
            stored: Some(Values::default()),
            begun: Some(Begun {
                to: Values::default(),
                back: false,
            }),
            ..Kept::default()
        };
        for kept in [Kept::default(), empty, all()] {
            assert_eq!(read(&write(&kept)), Some(kept));
        }
        assert!(write(&all()).contains("\nold name 0 71756164\n"));
    }

    #[test]
    fn a_damaged_file_is_none() {
        let whole = write(&all());
        for cut in 0..whole.len() {
            assert_eq!(read(&whole[..cut]), None, "cut at {cut}");
        }
        for at in 0..whole.len() {
            let mut other = whole.clone().into_bytes();
            other[at] ^= 1;
            assert_eq!(read(&String::from_utf8(other).unwrap()), None, "{at}");
        }
    }

    #[test]
    fn an_odd_line_is_not_passed_over() {
        let file = |line: &str| {
            let text = format!("{HEAD}\n{line}\n");
            read(&format!("{text}{SUM}{:08x}\n", sum(&text)))
        };
        assert!(file("old name 0 71").is_some());
        for line in [
            "",
            "old",
            "old name 0 7",
            "old name 0 7x",
            "old name 0 +1",
            "old name 0 ff",
            "old name 0 71 71",
            "old name 256 71",
            "old rates 0 0102",
            "old pids 0 0102",
            "old battery 0 0102",
            "old vtx 0 0102",
            "old other 0 71",
            "who name 0 71",
            "stored name 0 71",
            "begun name 0 71",
        ] {
            assert_eq!(file(line), None, "{line}");
        }
        let (text, other) = (write(&all()), "betaflight 2");
        let text = text.replace(HEAD, other);
        let text = &text[..text.rfind(SUM).unwrap()];
        assert_eq!(read(&format!("{text}{SUM}{:08x}\n", sum(text))), None);
    }
}
