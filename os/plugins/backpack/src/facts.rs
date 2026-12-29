//! What the program says, a line at a time (`mods/backpack/src/tell.h`).

use std::time::{Duration, Instant};

const NOW: Duration = Duration::from_secs(5);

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
    pub others: u32,
    pub bay: Heard,
    /// Of the other Wi-Fi on the same chip. 0: none.
    pub wifi_mhz: u16,
    pub head: Head,
    /// Whether the radio has a drone. `None`: it does not say.
    pub drone: Option<bool>,
}

impl Facts {
    /// Takes one line. A message is for the user's rules, and `true` means that it may be the radio's memory.
    /// A line that is not understood changes nothing: the program may be newer.
    pub fn take(&mut self, line: &str, now: Instant) -> Option<(Message, bool)> {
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
            "others" => self.others = number()?,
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
            "link" => {
                self.drone = match rest {
                    "on" => Some(true),
                    "off" => Some(false),
                    _ => None,
                }
            }
            "channel" | "record" => return message(what, rest),
            _ => {}
        }
        None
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
    fn channels() {
        let all = [2412, 2437, 2462, 2472, 2484, 5180, 0].map(channel_of);
        assert_eq!(
            all,
            [Some(1), Some(6), Some(11), Some(13), Some(14), None, None]
        );
    }
}
