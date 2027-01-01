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
/// ms. DJI's user interface, and our part in it, had time for the first word: all of it is loaded 23 s after power-on. As AIR_SILENT_MS in
/// core.display's air.h
const SILENT_MS: i64 = 60_000;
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
    /// What it says of its aircraft. `armed.rs` knows what that is worth: nobody else asks here
    pub armed: Option<bool>,
    /// When it said so, on the goggles' clock. Every 2 s, also when nothing changes: an old word is none
    pub at: Option<i64>,
}

/// A receiver says it again every 2 s: an older word is one of a program that hangs
const OLD_MS: i64 = 5_000;
/// The clock is the same for all; more than this is a dead program's
const AHEAD_MS: i64 = 1_000;

impl Said {
    /// Not without a time
    pub fn is_fresh(&self, now: i64) -> bool {
        self.at.is_some_and(|at| (now - OLD_MS..=now + AHEAD_MS).contains(&at))
    }

    /// It says that there is no picture, and no signal either
    pub fn has_nothing(&self) -> bool {
        self.picture == Some(false) && self.signal.unwrap_or(0) == 0
    }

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

/// The last sure word of DJI's user interface about its link, since power-on
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Last {
    /// Never linked, or surely gone
    #[default]
    Nobody,
    Linked,
    Armed,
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
    /// The same number, when its motors were on as the link went, and nobody has answered for it; 0: of none that is known
    pub aloft: Option<i32>,
    /// The last number that a loss got; it only grows until the goggles are switched off
    pub losses: Option<i32>,
    pub signal: Option<i32>,
    pub last: Last,
    /// When this was written, ms since power-on, and whether that was a moment ago
    pub at: Option<i64>,
    pub is_fresh: bool,
    /// Well after power-on, and still no word of this start that has its time: our part in DJI's user interface does not run
    pub is_silent: bool,
    /// DJI's user interface, which writes the file
    pub pid: i32,
    pub aircraft: String,
}

impl DjiLink {
    /// Of another start of the goggles: nothing. `up`: ms since power-on. A word that is too old, cut off or without its time may still
    /// warn, but not clear: who hangs does not say that nobody is there
    pub fn parse(text: &str, boot: &str, up: Option<i64>) -> Self {
        let link = Self::words(text, boot);
        let its = of_boot(text, boot).filter(|text| text.ends_with('\n'));
        let at = its.and_then(|text| field(text, "at")?.parse::<i64>().ok()).filter(|at| *at > 0);
        if up.zip(at).is_some_and(|(up, at)| FRESH.contains(&up.saturating_sub(at))) {
            return Self { at, is_fresh: true, ..link };
        }
        Self {
            linked: link.linked.filter(|is| *is),
            armed: link.armed.filter(|is| *is),
            lost: link.lost.filter(|n| *n > 0),
            aloft: link.aloft.filter(|n| *n > 0),
            heard: false,
            at,
            is_silent: at.is_none() && !boot.is_empty() && up.is_some_and(|up| up > SILENT_MS),
            ..link
        }
    }

    /// DJI's user interface goes round at this moment: what it is told, it does. A word that is old, or from nobody, is none
    pub fn answers(text: &str, boot: &str, up: i64) -> bool {
        let at = field(text, "at").and_then(|at| at.parse::<i64>().ok()).filter(|at| *at > 0 && text.ends_with('\n'));
        at.is_some_and(|at| FRESH.contains(&up.saturating_sub(at))) && Self::words(text, boot).linked.is_some()
    }

    fn words(text: &str, boot: &str) -> Self {
        let Some(text) = of_boot(text, boot) else { return Self::default() };
        let lost = last(text, "lost", |n| n >= 0);
        let linked = yes_or_no(text, "linked");
        let was_linked = linked == Some(true) || (linked.is_none() && yes_or_no(text, "was") == Some(true));
        Self {
            last: match yes_or_no(text, "armed") {
                Some(true) => Last::Armed,
                _ if was_linked => Last::Linked,
                _ => Last::Nobody,
            },
            at: None,
            is_fresh: false,
            is_silent: false,
            linked,
            armed: yes_or_no(text, "armed").filter(|armed| *armed || linked == Some(false)),
            heard: yes_or_no(text, "heard") == Some(true),
            lost,
            aloft: last(text, "aloft", |n| n >= 0),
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

    /// One was surely armed when it was lost, and the user has not answered for it
    pub fn lost_armed(&self, answered: i32) -> bool {
        self.linked != Some(true) && self.aloft.is_some_and(|n| n > answered)
    }

    /// What is left of it when nobody writes it any more. As with a word that is too old
    pub fn of_a_dead_one(self) -> Self {
        Self { last: self.last, at: self.at, is_silent: self.is_silent, aloft: self.aloft.filter(|n| *n > 0), ..Self::default() }
    }

    /// What stands against covering its picture, or anything else that does not touch the radio. After a loss only a sure "armed" locks.
    /// No answer of DJI's user interface: its last sure word since power-on counts. `Unknown`: that was "linked", or
    /// there was none at all, and the user has not answered: `answered` for the loss, `unsure` for the word of that time, 0 for none
    pub fn screen(&self, answered: i32, unsure: Option<i64>) -> Ground {
        let is_answered = self.lost.is_some_and(|n| n > 0 && n <= answered) || unsure == Some(self.at.unwrap_or(0));
        match (self.linked, self.last) {
            _ if self.lost_armed(answered) => Ground::Lost,
            (Some(true), _) if self.is_fresh => Ground::Linked,
            (_, Last::Nobody) if self.linked.is_none() && self.is_silent && !is_answered => Ground::Unknown,
            (Some(false), _) | (_, Last::Nobody) => Ground::Free,
            (_, Last::Armed) => Ground::Linked,
            (_, Last::Linked) if is_answered => Ground::Free,
            (_, Last::Linked) => Ground::Unknown,
        }
    }

    /// For a plain setting of a guest of the web page, whose word no answer in front of the goggles is
    pub fn screen_of_guest(&self) -> Ground {
        Self { is_silent: false, ..self.clone() }.screen(0, None)
    }

    /// For the buttons of a guest of the web page, and for listening beside the picture: no answer now is `Unknown`, whatever was said before
    pub fn screen_if_known(&self) -> Ground {
        match self.ground(0) {
            Ground::Unknown => Ground::Unknown,
            _ => self.screen(0, None),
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
/// Why something that covers DJI's picture is locked
pub const LOST_ARMED: &str = "DJI drone lost while armed";
/// Or waits for an answer: one was linked, and DJI's user interface tells nothing any more, or it never told anything
pub const NO_ANSWER: &str = "DJI link unknown";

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

    /// What does not take the radio waits only for one that was surely armed when it was lost
    #[test]
    fn what_stands_against_the_screen() {
        let of = |text: &str, answered| DjiLink::parse(&format!("boot=a\n{text}at=5000\n"), "a", Some(5000)).screen(answered, None);
        // one that is switched off with its motors off
        let mini = "linked=0\narmed=-1\nlost=1\naloft=0\nlosses=1\nunit=0\nowes=1\ntype=126\naircraft=Mini 4 Pro\n";
        assert_eq!((of(mini, 0), of(&mini.replace("aloft=0\n", ""), 0)), (Ground::Free, Ground::Free));
        let armed = mini.replace("aloft=0", "aloft=1");
        assert_eq!((of(&armed, 0), of(&armed, 1)), (Ground::Lost, Ground::Free));
        assert_eq!((of("linked=1\nlost=0\naloft=0\n", 0), of("linked=-1\nlost=1\naloft=0\n", 0)), (Ground::Linked, Ground::Free));
        let radio = DjiLink::parse(&format!("boot=a\n{mini}at=5000\n"), "a", Some(5000)).ground(0);
        assert_eq!(radio, Ground::Lost, "who takes the radio asks all the same");
    }

    /// When DJI's screen program gives no answer: its last sure word since power-on
    #[test]
    fn the_last_sure_word_counts_for_the_screen() {
        let at = |text: &str, up: i64, answered, unsure| DjiLink::parse(&format!("boot=a\npid=7\n{text}at=50000\n"), "a", Some(up)).screen(answered, unsure);
        let of = |text: &str, answered| at(text, 50_000, answered, None);
        assert_eq!(DjiLink::parse("", "a", Some(5)).screen(0, None), Ground::Free, "never linked");
        assert_eq!(DjiLink::parse("boot=b\nlinked=1\nlost=0\nat=5\n", "a", Some(5)).screen(0, None), Ground::Free, "before power-on");
        assert_eq!((of("linked=-1\nlost=0\n", 0), of("linked=-1\nlost=1\naloft=0\n", 0)), (Ground::Free, Ground::Free), "surely gone");
        assert_eq!(at("linked=0\nlost=0\n", 90_000, 0, None), Ground::Free, "and an old word");
        let was = "linked=-1\narmed=-1\nlost=1\naloft=0\nwas=1\n";
        assert_eq!((of(was, 0), of(was, 1), at(was, 90_000, 0, None)), (Ground::Unknown, Ground::Free, Ground::Unknown), "linked: a question");
        let old = "linked=1\narmed=-1\nlost=0\n";
        assert_eq!((at(old, 90_000, 0, None), at(old, 90_000, 0, Some(50_000)), at(old, 90_000, 0, Some(4))), (Ground::Unknown, Ground::Free, Ground::Unknown));
        assert_eq!(at(old, 50_000, 0, Some(50_000)), Ground::Linked, "it answers again");
        assert_eq!((of(&was.replace("armed=-1", "armed=1"), 1), at(&old.replace("-1", "1"), 90_000, 0, None)), (Ground::Linked, Ground::Linked), "armed");
        assert_eq!(of(&was.replace("aloft=0", "aloft=1"), 0), Ground::Lost);
        let radio = |text: &str, up| DjiLink::parse(&format!("boot=a\n{text}at=50000\n"), "a", Some(up)).ground(0);
        assert_eq!((radio(was, 50_000), radio("linked=-1\nlost=0\n", 50_000)), (Ground::Unknown, Ground::Unknown), "who takes the radio asks all the same");
        let guest = |text: &str| DjiLink::parse(&format!("boot=a\n{text}at=50000\n"), "a", Some(50_000)).screen_if_known();
        assert_eq!((DjiLink::default().screen_if_known(), guest("linked=-1\nlost=0\n")), (Ground::Unknown, Ground::Unknown), "a guest");
        assert_eq!((guest("linked=0\nlost=0\n"), guest("linked=0\nlost=1\naloft=1\n")), (Ground::Free, Ground::Lost));
    }

    /// Our part in DJI's screen program does not run, or its file cannot be read
    #[test]
    fn no_word_at_all_is_asked_about_once() {
        let late = SILENT_MS + 1;
        let of = |text: &str, up, unsure| DjiLink::parse(text, "a", up).screen(0, unsure);
        let (another, cut) = ("boot=b\nlinked=1\nlost=0\nat=70000\n", "boot=a\nlinked=-1\nlost=0\nat=70");
        for none in ["", "\0\n", another, cut] {
            assert_eq!((of(none, Some(SILENT_MS), None), of(none, None, None)), (Ground::Free, Ground::Free), "{none:?}: it has only begun");
            assert_eq!((of(none, Some(late), None), of(none, Some(late), Some(0))), (Ground::Unknown, Ground::Free), "{none:?}");
            assert_eq!(DjiLink::parse(none, "a", Some(late)).of_a_dead_one().screen(0, None), Ground::Unknown, "{none:?}");
        }
        assert_eq!(of("boot=a\nlinked=0\nlost=0\nat=5\n", Some(late), None), Ground::Free, "an old word is one");
        assert_eq!(of("boot=a\nlinked=1\nlost=0\nat=5\n", Some(late), Some(0)), Ground::Unknown, "no answer to one that was linked");
        assert_eq!(of("boot=a\narmed=1\n", Some(late), Some(0)), Ground::Linked, "armed");
        let guest = |text: &str| DjiLink::parse(text, "a", Some(late)).screen_of_guest();
        assert_eq!((guest(""), guest("boot=a\nlinked=1\nlost=0\nat=5\n")), (Ground::Free, Ground::Unknown), "a guest's plain setting: as before");
    }

    #[test]
    fn whether_djis_part_answers() {
        let is = |text: &str| DjiLink::answers(text, "a", 60_000);
        let all = ["boot=a\nlinked=0\nat=50000\n", "boot=a\nlinked=1\nat=60000\n", "boot=a\nlinked=0\nat=49999\n", "boot=a\nlinked=-1\nat=60000\n"];
        assert_eq!(all.map(is), [true, true, false, false]);
        assert_eq!(["boot=b\nlinked=0\nat=60000\n", "boot=a\nlinked=0\nat=60000", "boot=a\nlinked=0\n", ""].map(is), [false; 4]);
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
