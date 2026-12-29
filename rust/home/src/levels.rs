//! How strong each channel is, as the scanning receiver last wrote it (run/radio/levels):
//! a line a frequency, `<MHz> <dBm> <video: 0|1>`, and `now <MHz>`, where it listens at this moment.
//! `live <source>`: this receiver listens beside its own picture now; `say <text>`: what is not as usual then.

use std::time::SystemTime;

use crate::scan::{cut, number};

/// So many are kept
pub const MOST: usize = 64;
/// The ends of a level's bar, dBm
pub const LOW: i32 = -105;
pub const HIGH: i32 = -35;

/// Above the noise, dB
const WEAK: i32 = 12;
const BUSY: i32 = 25;
/// A channel is measured where another system has nearly the same one, MHz
const NEAR: i32 = 3;
/// The longest text
const SAID: usize = 63;
/// A receiver that listens beside its picture writes at least twice a second
const STILL_MS: i64 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub mhz: i32,
    pub dbm: i32,
    pub video: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub list: Vec<Level>,
    /// What most channels have: the noise
    pub floor: i32,
    pub now: Option<i32>,
    /// The receiver that listens beside its picture, by its name in run/radio/want. Empty: none
    pub live: String,
    pub say: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heard {
    Free,
    Weak,
    Busy,
    Video,
}

fn level(line: &str) -> Option<Level> {
    let (mhz, rest) = number(line)?;
    let (dbm, rest) = number(rest)?;
    let (video, rest) = number(rest)?;
    let makes_sense = rest.is_empty() && (5000..=6100).contains(&mhz) && (-140..=20).contains(&dbm);
    makes_sense.then_some(Level { mhz: mhz as i32, dbm: dbm as i32, video: video != 0 })
}

/// The lower third, not the middle: on a busy field half of the channels are taken
fn noise(list: &[Level]) -> i32 {
    let mut dbm: Vec<i32> = list.iter().map(|l| l.dbm).collect();
    dbm.sort_unstable();
    dbm.get(dbm.len() / 3).copied().unwrap_or(0)
}

/// Lines that make no sense are left out
pub fn parse(text: &str) -> Levels {
    let list: Vec<Level> = text.lines().filter_map(level).take(MOST).collect();
    let now = text.lines().filter_map(|l| number(l.strip_prefix("now")?)).next_back();
    let said = |key: &str| text.lines().filter_map(|l| l.strip_prefix(key)).next_back().map_or(String::new(), |t| cut(t, SAID).into());
    Levels { floor: noise(&list), now: now.and_then(|(mhz, _)| i32::try_from(mhz).ok()), list, live: said("live "), say: said("say ") }
}

impl Levels {
    /// It listens to this channel right now
    pub fn is_at(&self, mhz: i32) -> bool {
        self.now.is_some_and(|now| now.abs_diff(mhz) <= NEAR as u32)
    }

    /// What was heard there, and how strong. `None`: not measured yet
    pub fn at(&self, mhz: i32) -> Option<(Heard, i32)> {
        let far = |l: &&Level| (l.mhz - mhz).abs();
        let best = self.list.iter().filter(|l| far(l) <= NEAR).min_by_key(far)?;
        let heard = match best.dbm - self.floor {
            _ if best.video => Heard::Video,
            BUSY.. => Heard::Busy,
            WEAK.. => Heard::Weak,
            _ => Heard::Free,
        };
        Some((heard, best.dbm))
    }
}

/// Whether the file is being written: what a receiver said that has ended since, or that began anew, is not true any more
#[derive(Debug, Default)]
pub struct Pulse {
    written: Option<SystemTime>,
    since: i64,
    looked: i64,
    beats: bool,
}

impl Pulse {
    /// At each look. It has to change once while somebody looks: one that is only there may be old
    pub fn beats(&mut self, written: Option<SystemTime>, now: i64) -> bool {
        let first = self.written.is_none() || now - self.looked >= STILL_MS;
        if first || written != self.written {
            (self.beats, self.written, self.since) = (!first, written, now);
        }
        self.looked = now;
        self.beats && now - self.since < STILL_MS
    }
}

impl Levels {
    /// It is not listening beside its picture now, whatever was said
    pub fn at_rest(self) -> Self {
        Self { now: None, live: String::new(), say: String::new(), ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_field() {
        let l = parse("5658 -96 0\n5695 -95 0\n5732 -97 0\n5769 -80 0\n5880 -66 0\n5806 -45 1\n5843 -94 0\n");
        assert_eq!((l.list.len(), l.floor, l.now), (7, -95, None));
        assert_eq!(l.at(5805), Some((Heard::Video, -45)));
        assert_eq!(l.at(5769), Some((Heard::Weak, -80)));
        assert_eq!(l.at(5880), Some((Heard::Busy, -66)));
        assert_eq!(l.at(5843), Some((Heard::Free, -94)));
        assert_eq!(l.at(5820), None);
    }

    #[test]
    fn nonsense_is_left_out() {
        let l = parse("5806\n5806 x 1\n99 -50 0\n5806 -500 0\n5806 -50 1 9\n\n5740 -60 0");
        assert_eq!(l.list, [Level { mhz: 5740, dbm: -60, video: false }]);
        assert_eq!(parse(""), Levels::default());
    }

    #[test]
    fn beside_its_picture() {
        let l = parse("live analog\nsay Scan paused: weak picture\nnow 5806\n5806 -50 0\n");
        assert_eq!((&*l.live, &*l.say, l.list.len()), ("analog", "Scan paused: weak picture", 1));
    }

    #[test]
    fn only_a_file_that_changes_counts() {
        let at = |s| Some(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(s));
        let mut p = Pulse::default();
        assert!(!p.beats(at(1), 10_000) && !p.beats(at(1), 10_200)); // may be old
        assert!(p.beats(at(2), 10_400) && p.beats(at(2), 12_300));
        assert!(!p.beats(at(2), 12_400)); // the receiver is gone
        assert!(p.beats(at(3), 12_500));
        assert!(!p.beats(at(4), 60_000)); // nobody looked meanwhile
        assert!(p.beats(at(5), 60_400));
    }

    #[test]
    fn where_it_listens() {
        assert!(parse("now 5806\n5806 -50 0\n").is_at(5805));
        assert!(!parse("now 5806\n").is_at(5825));
        assert!(!parse("now x\n").is_at(0));
    }
}
