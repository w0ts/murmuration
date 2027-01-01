//! How strong each channel is, as the scanning receiver last wrote it (run/radio/levels):
//! a line a frequency, `<MHz> <dBm> <video: 0|1>`, and behind that, if it knows, how many ms ago it listened there, or the least, the most
//! and that: `<MHz> <dBm> <video> <age>`, `<MHz> <dBm> <video> <least> <most> <age>`. The dBm are what is usual there. And `now <MHz>`, where it listens at this moment.
//! `by <source> <ms>`: who measured, and when it did last, since power-on; no time: it has not yet.
//! `live <source>`: this receiver listens beside its own picture now; `say <text>`: what is not as usual then, or, alone, why it does not.

use std::time::SystemTime;

use crate::quietest::{quietest, Noise};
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
/// Channels that a receiver listens to as one, MHz
const SAME: i32 = 2;
/// The longest text
const SAID: usize = 63;
/// So many channels behind the one it listens to can be told apart
pub const TRAIL_LONG: usize = 3;
/// A receiver that listens beside its picture writes at least twice a second
const STILL_MS: i64 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Level {
    pub mhz: i32,
    /// The usual one
    pub dbm: i32,
    pub video: bool,
    /// The least and the most of a while
    pub range: Option<(i32, i32)>,
}

/// So much more than usual, now and then, dB: something that sends in bursts. Who that is nobody knows
const BURSTS: i32 = 10;

impl Level {
    pub fn has_bursts(&self) -> bool {
        self.range.is_some_and(|(_, most)| most - self.dbm >= BURSTS)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Levels {
    pub list: Vec<Level>,
    /// What most channels have: the noise
    pub floor: i32,
    pub now: Option<i32>,
    /// Where it listened when Home saw it move the last time: it moves on faster than Home looks
    pub before: Option<i32>,
    /// And before that, the latest first: enough for the trail of one that moves on by a channel at a time
    earlier: [Option<i32>; TRAIL_LONG - 1],
    /// The channel on the page that is the most free, if one is. Exactly one, also where two have nearly the same frequency
    pub quietest: Option<i32>,
    /// The receiver that listens beside its picture, by its name in run/radio/want. Empty: none
    pub live: String,
    pub say: String,
    /// The receiver that measured, by the same name, and when it did last. 0: not known
    pub by: String,
    pub heard: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Heard {
    Free,
    Weak,
    Busy,
    Video,
}

fn level(line: &str) -> Option<Level> {
    let mut all = [0; 6];
    let (mut n, mut rest) = (0, line);
    while !rest.is_empty() {
        let (is, behind) = number(rest)?;
        *all.get_mut(n)? = is;
        (n, rest) = (n + 1, behind);
    }
    let [mhz, dbm, video, ..] = all;
    let (range, age) = match n {
        3 => (None, None),
        4 => (None, Some(all[3])),
        6 => (Some((all[3], all[4])), Some(all[5])),
        _ => return None,
    };
    let is_level = |dbm: i64| (-140..=20).contains(&dbm);
    let makes_sense = (5000..=6100).contains(&mhz)
        && is_level(dbm)
        && range.is_none_or(|(least, most)| is_level(least) && is_level(most) && least <= dbm && dbm <= most)
        && age.is_none_or(|ms| ms >= 0);
    // the age is not kept: it is another one in each file, and nothing on the screen would change with it
    let range = range.map(|(least, most)| (least as i32, most as i32));
    makes_sense.then_some(Level { mhz: mhz as i32, dbm: dbm as i32, video: video != 0, range })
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
    let (live, by) = (said("live "), said("by "));
    let (by, at) = by.split_once(' ').unwrap_or((&by, ""));
    Levels {
        floor: noise(&list),
        now: now.and_then(|(mhz, _)| i32::try_from(mhz).ok()),
        before: None,
        earlier: [None; TRAIL_LONG - 1],
        quietest: None,
        list,
        by: if by.is_empty() { live.clone() } else { by.into() },
        heard: at.parse().unwrap_or(0).max(0),
        live,
        say: said("say "),
    }
}

fn same(mhz: i32, other: i32) -> bool {
    mhz.abs_diff(other) <= SAME as u32
}

/// The channels that it has just left, the last one first
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trail(Vec<i32>);

impl Trail {
    /// How long ago it was there, or on one that is the same: 0 is the last one, `TRAIL_LONG` - 1 the oldest. `None`: it was not
    pub fn step(&self, mhz: i32) -> Option<usize> {
        self.0.iter().position(|p| same(*p, mhz))
    }
}

/// From where it was to where it is, without the latter, the last one first. More than half of them: nobody knows which way it went
fn way(shown: &[i32], from: Option<i32>, to: Option<i32>) -> Option<Vec<i32>> {
    let place = |mhz: Option<i32>| shown.iter().position(|s| mhz.is_some_and(|mhz| same(*s, mhz)));
    let (from, to) = (place(from)?, place(to)?);
    let steps = (to + shown.len() - from) % shown.len();
    (steps <= shown.len() / 2).then(|| (1..=steps).map(|back| shown[(to + shown.len() - back) % shown.len()]).collect())
}

impl Levels {
    /// It listens to this channel right now
    pub fn is_at(&self, mhz: i32) -> bool {
        self.now.is_some_and(|now| same(now, mhz))
    }

    /// Only what this receiver has measured: another one hears other channels, in another way
    pub fn of(self, engine: &str) -> Self {
        if !engine.is_empty() && self.by == engine {
            self
        } else {
            Self::default()
        }
    }

    /// `shown`: the channels on the page, MHz. `near`: pictures nearer than that disturb each other. `last`: these before
    pub fn with_quietest(self, shown: &[i32], near: i32, last: &Self) -> Self {
        let heard: Vec<Noise> = self.list.iter().map(|l| Noise { mhz: l.mhz, dbm: l.dbm, most: l.range.map(|(_, most)| most) }).collect();
        // the least of the most is not always free: a weak picture is steadier than Wi-Fi. No sign then, and none beside a picture
        let is_free = |mhz: &i32| {
            let has_video = self.list.iter().any(|l| l.video && (l.mhz - mhz).abs() < near);
            !has_video && self.level(*mhz).is_some_and(|(heard, _)| heard == Heard::Free)
        };
        Self { quietest: quietest(&heard, shown, near, last.quietest).filter(is_free), ..self }
    }

    /// Read after `last`
    pub fn after(self, last: &Self) -> Self {
        if self.now == last.now {
            return Self { before: last.before, earlier: last.earlier, ..self };
        }
        let mut earlier = last.earlier;
        earlier.rotate_right(1);
        earlier[0] = last.before;
        Self { before: last.now, earlier, ..self }
    }

    /// The `TRAIL_LONG` channels before the one it listens to, as far as Home knows that it was there. Analog moves on by seven from look to
    /// look: all of them lit are half of the panel. `shown`: all channels in MHz, in the order of the screen, which is the order it listens in
    pub fn trail(&self, shown: &[i32]) -> Trail {
        let mut all: Vec<i32> = vec![];
        let mut to = self.now;
        for from in std::iter::once(self.before).chain(self.earlier) {
            let Some(way) = way(shown, from, to) else { break };
            for mhz in way {
                if !self.is_at(mhz) && !all.iter().any(|a| same(*a, mhz)) {
                    all.push(mhz);
                }
            }
            to = from;
        }
        all.truncate(TRAIL_LONG);
        Trail(all)
    }

    /// What was heard there, and how strong. `None`: not measured yet
    pub fn at(&self, mhz: i32) -> Option<(Heard, i32)> {
        self.level(mhz).map(|(heard, l)| (heard, l.dbm))
    }

    /// The same, with all that is known of it
    pub fn level(&self, mhz: i32) -> Option<(Heard, Level)> {
        let far = |l: &&Level| (l.mhz - mhz).abs();
        let best = self.list.iter().filter(|l| far(l) <= NEAR).min_by_key(far)?;
        let heard = match best.dbm - self.floor {
            _ if best.video => Heard::Video,
            BUSY.. => Heard::Busy,
            WEAK.. => Heard::Weak,
            _ => Heard::Free,
        };
        Some((heard, *best))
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
        Self { now: None, before: None, earlier: [None; TRAIL_LONG - 1], live: String::new(), say: String::new(), ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quietest_of_the_page() {
        let shown = [5658, 5695, 5732, 5769];
        let all = |third: &str| parse(&format!("5658 -80 0 -82 -70 0\n5695 -80 0 -82 -70 0\n5732 {third}\n5769 -80 0 -82 -70 0\n"));
        let is = |l: Levels| l.with_quietest(&shown, 20, &Levels::default()).quietest;
        assert_eq!(is(all("-95 0 -96 -90 0")), Some(5732));
        assert_eq!(is(all("-95 0 -96 -70 0")), None, "bursts of Wi-Fi count");
        assert_eq!(is(all("-95 0 0")), None, "the first quick round");
        assert_eq!(is(all("")), None, "not heard yet");
        // the one before stays while another one is only a little quieter
        let last = Levels { quietest: Some(5695), ..Levels::default() };
        let two = parse("5658 -80 0 -82 -70 0\n5695 -95 0 -96 -90 0\n5732 -95 0 -96 -92 0\n5769 -80 0 -82 -70 0\n");
        assert_eq!((two.clone().with_quietest(&shown, 20, &last).quietest, is(two)), (Some(5695), Some(5732)));
    }

    /// No bars, and no "Scanned just now", of a receiver that has scanned nothing
    #[test]
    fn of_the_receiver_that_measured_them() {
        let analog = parse("5658 -90 0\n5806 -50 1\nnow 5806\nby analog 81000\n");
        assert_eq!((&*analog.by, analog.heard, analog.list.len()), ("analog", 81000, 2));
        assert_eq!(analog.clone().of("analog"), analog);
        for other in ["open_ofdm", "fpvos", "raven", ""] {
            assert_eq!(analog.clone().of(other), Levels::default(), "{other}");
        }
        // a receiver that says no more than that it runs, and one that says nothing at all
        assert_eq!(parse("live analog\n5806 -50 1\n").of("analog").list.len(), 1);
        assert_eq!(parse("5806 -50 1\n").of("analog"), Levels::default());
        // not yet scanned, damaged
        assert_eq!((parse("by analog\n").heard, parse("by analog x\n").heard, parse("by analog -4\n").heard), (0, 0, 0));
        // why it cannot is its own word as well
        assert_eq!(parse("say No scan: video on\nby analog\n").of("analog").say, "No scan: video on");
    }

    /// Wi-Fi everywhere else, in bursts up to -60
    #[test]
    fn the_quietest_is_never_in_use() {
        let shown = [5658, 5695, 5732, 5769, 5806, 5843, 5880, 5917];
        let wifi: String = shown.iter().filter(|m| **m != 5732).map(|m| format!("{m} -97 0 -99 -60 0\n")).collect();
        let is = |more: &str| parse(&format!("{wifi}{more}")).with_quietest(&shown, 20, &Levels { quietest: Some(5732), ..Levels::default() }).quietest;
        assert_eq!(is("5732 -96 0 -97 -92 0\n"), Some(5732));
        assert_eq!(is("5732 -85 1 -87 -83 0\n"), None, "a weak picture");
        assert_eq!(is("5732 -72 0 -74 -70 0\n"), None, "in use, steadily");
        assert_eq!(is("5732 -96 0 -97 -92 0\n5740 -90 1 -92 -88 0\n"), None, "a picture beside it");
    }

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
        let l = parse("5806\n5806 x 1\n99 -50 0\n5806 -500 0\n5806 -50 1 9 9\n\n5740 -60 0");
        assert_eq!(l.list, [Level { mhz: 5740, dbm: -60, video: false, range: None }]);
        assert_eq!(parse(""), Levels::default());
    }

    /// Three, four or six numbers
    #[test]
    fn what_else_is_known_of_a_channel() {
        let of = |line: &str| parse(line).list.first().map(|l| (l.dbm, l.range));
        assert_eq!(of("5806 -50 1"), Some((-50, None)));
        assert_eq!(of("5806 -50 1 1300"), Some((-50, None)));
        assert_eq!(of("5806 -50 1 -61 -48 0"), Some((-50, Some((-61, -48)))));
        assert_eq!(of("5806 -50 1 -50 -50 7"), Some((-50, Some((-50, -50)))));
        for line in [
            "5806 -50 1 -61 -48",
            "5806 -50 1 -61 -48 7 1",
            "5806 -50 1 -49 -48 7",
            "5806 -50 1 -61 -51 7",
            "5806 -50 1 -61 -48 -7",
            "5806 -50 1 -7",
            "5806 -50 1 -500 -48 7",
            "5806 -50 1 x",
        ] {
            assert_eq!(of(line), None, "{line}");
        }
        // written again and nothing else: nothing is to be drawn anew
        assert_eq!(parse("5806 -50 1 -61 -48 0"), parse("5806 -50 1 -61 -48 200"));
        // it is the same channel for whoever wants less
        assert_eq!(parse("5658 -97 0\n5695 -97 0\n5806 -50 1 -61 -48 0\n").at(5805), Some((Heard::Video, -50)));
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
        assert!(!parse("now 5840\n").is_at(5843)); // F6 is listened to by itself, R6 with A2
        assert!(!parse("now x\n").is_at(0));
    }

    #[test]
    fn what_it_passed_since_the_last_look() {
        let shown = [5865, 5845, 5825, 5805, 5785, 5765, 5847];
        let at = |mhz: i32| parse(&format!("now {mhz}\n"));
        let steps = |l: &Levels, of: &[i32]| of.iter().map(|mhz| l.trail(&shown).step(*mhz)).collect::<Vec<_>>();
        let l = at(5805).after(&at(5865));
        // the last one it left first; 5847 is heard with 5845
        assert_eq!(steps(&l, &[5825, 5845, 5847, 5865, 5805, 5785]), [Some(0), Some(1), Some(1), Some(2), None, None]);
        // it has not moved on: as before
        assert_eq!(at(5805).after(&l), l);
        // round the end, and what cannot be
        assert_eq!(steps(&at(5865).after(&at(5765)), &[5847, 5765, 5785]), [Some(0), Some(1), None]);
        // 5847 on the way is where it is now, heard with 5845: no step of the trail
        assert_eq!(steps(&at(5845).after(&at(5765)), &[5865, 5765, 5847, 5845]), [Some(0), Some(1), None, None]);
        for l in [at(5825).after(&at(5785)), at(5805), at(1).after(&at(5805))] {
            assert_eq!(steps(&l, &shown), [None; 7]);
        }
    }

    /// One that listens slowly moves on by one channel or less from look to look
    #[test]
    fn the_trail_is_three_long_however_slow_it_is() {
        let shown = [5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, 5705, 5685, 5665, 5645];
        let at = |all: &[i32]| all.iter().fold(Levels::default(), |last, mhz| parse(&format!("now {mhz}\n")).after(&last));
        let steps = |l: Levels| shown.iter().filter_map(|mhz| l.trail(&shown).step(*mhz)).collect::<Vec<_>>();
        assert_eq!(steps(at(&[5865])), []);
        assert_eq!(steps(at(&[5865, 5845])), [0]);
        assert_eq!(steps(at(&[5865, 5845, 5845, 5825])), [1, 0]);
        assert_eq!(steps(at(&[5865, 5845, 5825, 5805])), [2, 1, 0]);
        assert_eq!(steps(at(&[5865, 5845, 5825, 5805, 5785])), [2, 1, 0]);
        // a fast one: the end of its way since the last look
        assert_eq!(steps(at(&[5865, 5845, 5745])), [2, 1, 0]);
        assert_eq!(at(&[5865, 5845, 5745]).trail(&shown).step(5765), Some(0));
        // it began anew somewhere else: what was before that is no way to here
        assert_eq!(steps(at(&[5845, 5825, 5865, 5845])), [0]);
    }
}
