//! What the program says, a line at a time (`mods/backpack/src/tell.h`).

use std::time::{Duration, Instant};

use crate::home::ms;

const NOW: Duration = Duration::from_secs(5);
/// As Home has it (`rust/home/src/auto_record.rs`).
const UP_NOW: Duration = Duration::from_secs(10);
const DOWN_NOW: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq)]
pub enum Message {
    Channel {
        mhz: u16,
        /// Such as "R1"; empty: a frequency of no band.
        name: String,
    },
    Record {
        on: bool,
        /// This many seconds later.
        after: u16,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Head {
    #[default]
    Off,
    /// For the switch on the radio.
    Waits,
    Sends,
    Silent,
}

/// How often something was heard, and when last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Heard {
    count: u32,
    at: Option<Instant>,
}

impl Heard {
    fn note(&mut self, count: u32, now: Instant) {
        if count > self.count {
            self.at = Some(now);
        } else if count == 0 {
            self.at = None;
        }
        self.count = count;
    }
    pub fn ever(self) -> bool {
        self.at.is_some()
    }
    pub fn is_now(self, now: Instant) -> bool {
        self.at.is_some_and(|at| now.duration_since(at) < NOW)
    }
}

/// Its own words for how it goes.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Said {
    pub tone: String,
    pub value: String,
    pub detail: String,
}

impl Said {
    /// Network has the Wi-Fi, which has to be given to this program first.
    pub fn is_behind_network(&self) -> bool {
        self.value == "Wi-Fi in use" && self.detail.contains("Network")
    }
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub said: Said,
    pub listens: bool,
    pub radio: Heard,
    pub bay: Heard,
    /// Of the other Wi-Fi on the same chip. 0: none.
    pub wifi_mhz: u16,
    pub head: Head,
    /// It only listens: sending hangs the Wi-Fi chip.
    pub mute: bool,
    /// Whether the radio has a drone. `None`: it does not say.
    pub drone: Option<bool>,
    pub arm: Option<Arm>,
}

/// The flight controller's last word on it, in the telemetry that the radio passes on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    pub armed: bool,
    count: u32,
    pub at: Instant,
}

impl Arm {
    pub fn is_now(self, now: Instant) -> bool {
        now.duration_since(self.at) < if self.armed { UP_NOW } else { DOWN_NOW }
    }
}

impl Facts {
    /// Takes one line. A message is for the user's rules, and `true` means that it may be the radio's memory.
    /// A line that is not understood changes nothing: the program may be newer.
    pub fn take(&mut self, line: &str, now: Instant) -> Option<(Message, bool)> {
        self.take_at(line, now, ms())
    }

    /// `on`: the same moment by the program's clock, or a later one.
    fn take_at(&mut self, line: &str, now: Instant, on: u128) -> Option<(Message, bool)> {
        let (what, rest) = line.split_once(' ')?;
        let number = || rest.parse::<u32>().ok();
        match what {
            "status" => {
                let mut parts = rest.splitn(3, '|').map(String::from);
                let mut next = || parts.next().unwrap_or_default();
                self.said = Said {
                    tone: next(),
                    value: next(),
                    detail: next(),
                };
            }
            "listens" => self.listens = rest == "1",
            "heard" => self.radio.note(number()?, now),
            "calls" => self.bay.note(number()?, now),
            "wifi" => self.wifi_mhz = rest.parse().ok()?,
            "head" => {
                self.head = match rest {
                    "waits" => Head::Waits,
                    "sends" => Head::Sends,
                    "silent" => Head::Silent,
                    _ => Head::Off,
                }
            }
            "sends" => self.mute = rest == "0",
            "link" => {
                self.drone = match rest {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                }
            }
            "arm" => self.arm = self.armed(rest, now, on),
            "channel" | "record" => return message(what, rest),
            _ => {}
        }
        None
    }

    /// The same count is the same word, said again. It is as old as the program says: the line may have waited in the pipe.
    fn armed(&self, rest: &str, now: Instant, on: u128) -> Option<Arm> {
        let mut parts = rest.split(' ');
        let (armed, count, said) = (parts.next()?, parts.next()?, parts.next()?);
        let armed = match armed {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        let count = count.parse().ok()?;
        let ago = u64::try_from(on.checked_sub(said.parse().ok()?)?).ok()?;
        let new = Arm {
            armed,
            count,
            at: now.checked_sub(Duration::from_millis(ago))?,
        };
        let same = self.arm.filter(|a| (a.armed, a.count) == (armed, count));
        Some(same.unwrap_or(new))
    }

    /// Only what was said and is not too old. `false`: disarmed, or nobody knows.
    pub fn is_armed(&self, now: Instant) -> bool {
        self.arm.is_some_and(|arm| arm.armed && arm.is_now(now))
    }

    /// Whether the other Wi-Fi costs range or messages.
    pub fn is_apart(&self) -> bool {
        self.wifi_mhz != 0 && channel_of(self.wifi_mhz) != Some(1)
    }
}

fn message(what: &str, rest: &str) -> Option<(Message, bool)> {
    let fields: Vec<&str> = rest.split(' ').collect();
    let [first, second, memory] = fields[..] else {
        return None;
    };
    let message = match what {
        "record" => Message::Record {
            on: first == "1",
            after: second.parse().ok()?,
        },
        _ => Message::Channel {
            mhz: first.parse().ok()?,
            name: Some(second)
                .filter(|n| *n != "-")
                .unwrap_or_default()
                .into(),
        },
    };
    Some((message, memory == "1"))
}

/// The number of a 2.4 GHz channel.
pub fn channel_of(mhz: u16) -> Option<u16> {
    match mhz {
        2412..=2472 => Some((mhz - 2407) / 5),
        2484 => Some(14),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let (mut f, now) = (Facts::default(), Instant::now());
        for line in [
            "status green|Waiting|Best on Wi-Fi channel 1",
            "listens 1",
            "heard 3",
            "others 2",
            "calls 0",
            "wifi 2437",
            "head sends",
            "link on",
        ] {
            assert_eq!(f.take(line, now), None);
        }
        assert_eq!(
            (&*f.said.value, &*f.said.detail),
            ("Waiting", "Best on Wi-Fi channel 1")
        );
        assert!(f.listens && f.radio.is_now(now) && !f.radio.is_now(now + NOW) && f.radio.ever());
        assert!(!f.bay.ever() && f.is_apart() && f.head == Head::Sends && f.drone == Some(true));
        f.take("wifi 2412", now);
        f.take("heard 0", now);
        assert!(!f.is_apart() && !f.radio.ever());
        let r1 = Message::Channel {
            mhz: 5658,
            name: "R1".into(),
        };
        assert_eq!(f.take("channel 5658 R1 1", now), Some((r1, true)));
        let bare = Message::Channel {
            mhz: 5600,
            name: String::new(),
        };
        assert_eq!(f.take("channel 5600 - 0", now), Some((bare, false)));
        let rec = Message::Record { on: true, after: 3 };
        assert_eq!(f.take("record 1 3 0", now), Some((rec, false)));
        for bad in [
            "",
            "x",
            "channel 5658",
            "channel x R1 0",
            "heard x",
            "new 1",
            "record 1 x 0",
        ] {
            assert_eq!(f.take(bad, now), None, "{bad}");
        }
    }

    #[test]
    fn the_word_on_arming_has_an_age() {
        let (mut f, start) = (Facts::default(), Instant::now());
        let at = |s| start + Duration::from_secs(s);
        let on = |s: u64| 100_000 + u128::from(s) * 1000;
        let mut said = |line: &str, s| {
            f.take_at(line, at(s), on(s));
            f.arm.map(|a| (a.armed, a.at))
        };
        assert_eq!(said("arm none", 0), None);
        assert_eq!(said("arm 0 1 101000", 1), Some((false, at(1))));
        assert_eq!(
            said("arm 0 1 101000", 3),
            Some((false, at(1))),
            "the same word"
        );
        assert_eq!(
            said("arm 0 2 105000", 6),
            Some((false, at(5))),
            "as old as it is"
        );
        assert!(f.arm.unwrap().is_now(at(8)) && !f.arm.unwrap().is_now(at(9)));
        assert!(!f.is_armed(at(6)), "disarmed");
        let mut said = |line: &str, s| {
            f.take_at(line, at(s), on(s));
            f.arm.map(|a| (a.armed, a.at))
        };
        assert_eq!(said("arm 1 3 106000", 6), Some((true, at(6))));
        assert!(f.arm.unwrap().is_now(at(15)) && !f.arm.unwrap().is_now(at(16)));
        assert!(f.is_armed(at(15)) && !f.is_armed(at(16)), "too old");
        for odd in [
            "arm x 4 106000",
            "arm 1",
            "arm 1 4",
            "arm 1 4 x",
            "arm 1 4 107001",
            "arm none",
        ] {
            f.take_at(odd, at(7), on(7));
            assert_eq!(f.arm, None, "{odd}: better none than a wrong one");
        }
    }

    /// The service stood still, and the line waited in the pipe meanwhile
    #[test]
    fn a_line_that_waited_is_old() {
        let (mut f, start) = (Facts::default(), Instant::now());
        let now = start + Duration::from_secs(9);
        f.take_at("arm 0 1 100000", now, 109_000);
        assert_eq!(f.arm.map(|a| a.at), Some(start));
        assert!(!f.arm.unwrap().is_now(now));
    }

    #[test]
    fn channels() {
        let all = [2412, 2437, 2462, 2472, 2484, 5180, 0].map(channel_of);
        assert_eq!(
            all,
            [Some(1), Some(6), Some(11), Some(13), Some(14), None, None]
        );
    }
}
