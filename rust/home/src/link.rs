//! What the running receiver says about its picture (run/radio/status), and what DJI's own link has (run/radio/dji)

use std::ops::RangeInclusive;

use crate::home::Ground;
use crate::notes::{field, of_boot};
use crate::scan::{cut, number};

/// A signal has as many bars
const BARS: i32 = 4;
const SOURCE: usize = 15;
const CHANNEL: usize = 7;
const AIRCRAFT: usize = 23;
/// ms, how old DJI's word may be: one is written every 2 s, and a user interface that is slow for 5 s is not taken for a dead one.
/// As forks/tinkerglass/device/sdk/tg_dji.h
const FRESH: RangeInclusive<i64> = -1000..=10_000;

/// The last line with this key that has a number which can be
fn last(text: &str, key: &str, can_be: impl Fn(i32) -> bool) -> Option<i32> {
    let numbers = text.split('\n').filter_map(|l| number(l.strip_prefix(key)?.strip_prefix('=')?));
    numbers.filter_map(|(n, _)| i32::try_from(n).ok()).filter(|n| can_be(*n)).last()
}

fn yes_or_no(text: &str, key: &str) -> Option<bool> {
    last(text, key, |n| n == 0 || n == 1).map(|n| n == 1)
}

fn bars(text: &str) -> Option<i32> {
    last(text, "signal", |n| (0..=BARS).contains(&n))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Said {
    /// Empty: it says nothing yet
    pub source: String,
    pub channel: String,
    pub mhz: i32,
    pub picture: Option<bool>,
    pub signal: Option<i32>,
    /// Its aircraft; only from a receiver that knows, and only while it does
    pub armed: Option<bool>,
    /// When it said so, on the goggles' clock. Every 2 s, also when nothing changes: an old word is none
    pub at: Option<i64>,
}

impl Said {
    pub fn parse(text: &str) -> Self {
        let own = |key: &str, room: usize| cut(field(text, key).unwrap_or_default(), room).to_owned();
        Self {
            source: own("source", SOURCE),
            channel: own("channel", CHANNEL),
            mhz: last(text, "mhz", |_| true).unwrap_or(0),
            picture: yes_or_no(text, "video"),
            signal: bars(text),
            armed: yes_or_no(text, "armed"),
            at: field(text, "at").and_then(number).map(|(at, _)| at).filter(|at| *at > 0),
        }
    }

    /// A file that another receiver left behind is about that one
    pub fn is_about(&self, source: &str, channel: &str) -> bool {
        !self.source.is_empty() && (&*self.source, &*self.channel) == (source, channel)
    }
}

/// Each `None`: nobody says it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DjiLink {
    pub linked: Option<bool>,
    /// Never `Some(false)` of one that is linked: that word can be an old one
    pub armed: Option<bool>,
    /// DJI's radio itself has just answered, twice, that nobody is linked
    pub heard: bool,
    /// The number of the last aircraft that was lost and not known to be disarmed; 0: none
    pub lost: Option<i32>,
    /// The last number that a loss got; it only grows until the goggles are switched off
    pub losses: Option<i32>,
    pub signal: Option<i32>,
    /// DJI's user interface, which writes the file
    pub pid: i32,
    pub aircraft: String,
}

impl DjiLink {
    /// Of another start of the goggles: nothing. `up`: ms since power-on. A word that is too old, cut off or without its time may still
    /// warn, but not clear: who hangs does not say that nobody is there
    pub fn parse(text: &str, boot: &str, up: Option<i64>) -> Self {
        let link = Self::words(text, boot);
        let at = field(text, "at").and_then(|at| at.parse::<i64>().ok()).filter(|at| *at > 0 && text.ends_with('\n'));
        if up.zip(at).is_some_and(|(up, at)| FRESH.contains(&up.saturating_sub(at))) {
            return link;
        }
        Self { linked: link.linked.filter(|is| *is), armed: link.armed.filter(|is| *is), lost: link.lost.filter(|n| *n > 0), heard: false, ..link }
    }

    fn words(text: &str, boot: &str) -> Self {
        let Some(text) = of_boot(text, boot) else { return Self::default() };
        let lost = last(text, "lost", |n| n >= 0);
        let linked = yes_or_no(text, "linked");
        Self {
            linked,
            armed: yes_or_no(text, "armed").filter(|armed| *armed || linked == Some(false)),
            heard: yes_or_no(text, "heard") == Some(true),
            lost,
            losses: last(text, "losses", |n| n >= 0).max(lost),
            signal: bars(text),
            pid: last(text, "pid", |_| true).unwrap_or(0),
            aircraft: cut(field(text, "aircraft").unwrap_or_default(), AIRCRAFT).into(),
        }
    }

    /// What stands against taking the radio from it now. `answered`: the loss that the user has answered for, or that followed from
    /// it; 0: none
    pub fn ground(&self, answered: i32) -> Ground {
        match (self.linked, self.lost) {
            (Some(true), _) => Ground::Linked,
            (None, _) | (_, None) => Ground::Unknown,
            (_, Some(lost)) if lost != 0 && lost != answered => Ground::Lost,
            _ => Ground::Free,
        }
    }
}

/// What stands against taking the radio from DJI, and the last loss when it was looked at: with another one it is another question
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stands {
    pub why: Ground,
    pub losses: Option<i32>,
}

impl Stands {
    /// The user said of it that it is so. The last loss that this is about: taking the radio from an aircraft that is, or may be,
    /// connected is a loss too. 0: none
    pub fn good_for(self) -> i32 {
        let taken = i32::from(self.why != Ground::Lost);
        self.losses.filter(|_| self.why != Ground::Free).and_then(|n| n.checked_add(taken)).unwrap_or(0)
    }

    /// Since the question: another aircraft, or another loss
    pub fn is_new(self, asked: Self) -> bool {
        self.why != Ground::Free && self != asked
    }
}

/// The question; "all": only the last loss has a number
pub const ASK: &str = "All DJI drones on the ground and disarmed?";
pub const YES: &str = "All disarmed";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_receiver() {
        let s = Said::parse("source=fpvos\nchannel=CH 15\nmhz=5839\nvideo=0\nsignal=3\nvideo=7\nsignal=x");
        assert_eq!((s.mhz, s.picture, s.signal), (5839, Some(false), Some(3)));
        assert!(s.is_about("fpvos", "CH 15") && !s.is_about("fpvos", "CH 25") && !Said::default().is_about("", ""));
        assert_eq!(Said::parse("video=1").picture, Some(true));
        let of = |text: &str| (Said::parse(text).armed, Said::parse(text).at);
        assert_eq!((of("armed=0\nat=5000000000\n"), of("armed=2\nat=0\n"), of("at=x")), ((Some(false), Some(5_000_000_000)), (None, None), (None, None)));
    }

    #[test]
    fn what_stands_against_it() {
        let of = |text: &str, answered| DjiLink::parse(&format!("boot=a\n{text}at=5000\n"), "a", Some(5000)).ground(answered);
        assert_eq!((of("linked=1\nlost=0\n", 0), of("linked=0\nlost=0\n", 0)), (Ground::Linked, Ground::Free));
        assert_eq!((of("linked=0\nlost=2\n", 0), of("linked=0\nlost=2\n", 1), of("linked=0\nlost=2\n", 2)), (Ground::Lost, Ground::Lost, Ground::Free));
        assert_eq!((of("linked=0\n", 0), of("lost=0\n", 0), of("linked=-1\nlost=-1\n", 0)), (Ground::Unknown, Ground::Unknown, Ground::Unknown));
        assert_eq!(DjiLink::parse("boot=a\nlinked=0\nlost=0\nat=5000\n", "b", Some(5000)).ground(0), Ground::Unknown);
        assert_eq!(DjiLink::parse("linked=0\nlost=0\nat=5000\n", "", Some(5000)).ground(0), Ground::Unknown);
    }

    #[test]
    fn an_old_word_warns_but_does_not_clear() {
        let at = |text: &str, up| DjiLink::parse(&format!("boot=a\npid=7\n{text}at=50000\n"), "a", up);
        let free = "linked=0\narmed=0\nlost=0\nlosses=2\nheard=1\n";
        for up in [50_000, 49_995, 57_300, 60_000] {
            let link = at(free, Some(up));
            assert!(link.ground(0) == Ground::Free && link.heard, "{up}: it lives, or was slow for 5 s");
        }
        // it hangs or was killed, the time is from nowhere, or there is no clock
        for up in [Some(60_001), Some(48_000), Some(i64::MAX), None] {
            let link = at(free, up);
            assert_eq!((link.ground(0), link.heard, link.armed, link.losses, link.pid), (Ground::Unknown, false, None, Some(2), 7), "{up:?}");
        }
        let there = at("linked=1\narmed=1\nlost=0\n", Some(90_000));
        assert_eq!((there.ground(0), there.armed), (Ground::Linked, Some(true)));
        assert_eq!(at("linked=0\nlost=3\n", Some(90_000)).lost, Some(3));
        let whole = format!("boot=a\npid=7\n{free}at=50000\n");
        for cut in 0..whole.len() {
            assert_ne!(DjiLink::parse(&whole[..cut], "a", Some(50_000)).ground(0), Ground::Free, "cut after {cut}");
        }
    }

    #[test]
    fn not_known_is_not_disarmed() {
        let armed = |text: &str| DjiLink::parse(&format!("boot=a\n{text}at=5000\n"), "a", Some(5000)).armed;
        assert_eq!((armed("linked=1\narmed=0\n"), armed("linked=-1\narmed=0\n"), armed("armed=0\n"), armed("linked=1\narmed=-1\n")), (None, None, None, None));
        assert_eq!((armed("linked=0\narmed=0\n"), armed("linked=1\narmed=1\n"), armed("linked=-1\narmed=1\n")), (Some(false), Some(true), Some(true)));
    }

    #[test]
    fn numbers_of_losses() {
        let of = |text: &str| DjiLink::parse(&format!("boot=a\nlinked=0\n{text}at=5000\n"), "a", Some(5000)).losses;
        assert_eq!((of("lost=0\nlosses=3\n"), of("lost=4\nlosses=3\n"), of("lost=2\n"), of("losses=-1\n")), (Some(3), Some(4), Some(2), None));
        let good = |why, losses| Stands { why, losses }.good_for();
        assert_eq!((good(Ground::Lost, Some(2)), good(Ground::Linked, Some(2)), good(Ground::Unknown, Some(0))), (2, 3, 1));
        assert_eq!((good(Ground::Free, Some(2)), good(Ground::Unknown, None), good(Ground::Linked, Some(i32::MAX))), (0, 0, 0));
        let asked = Stands { why: Ground::Lost, losses: Some(1) };
        assert!(!asked.is_new(asked) && Stands { losses: Some(2), ..asked }.is_new(asked));
        assert!(!Stands { why: Ground::Free, losses: Some(1) }.is_new(asked)); // its time was over meanwhile
    }
}
