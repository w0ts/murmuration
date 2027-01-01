//! What the receiver that runs says about its picture (run/radio/signs, a line each), and what of it is shown now.
//!
//! ```text
//! source=fpvos
//! channel=CH 15
//! ants=12                bits: the antennas in use, 1 is the first one of the strip
//! bars=0,0,3,3           of each antenna, 0 to 4: only when each was measured
//! link=3                 else of all together
//! db=-62                 the strongest antenna's level
//! picture=720p60
//! kbps=24310  latency=28  heat=62  loss=4        only a receiver that is told so; latency in ms, loss of a thousand
//! aircraft=71            percent of its battery, from DJI
//! lost=<ms>              no picture since then
//! away=1                 the screen is DJI's camera view
//! warn=<text>            as many as there are
//! note=<text>            for a moment, after a change
//! at=<ms>                when it was written, the last line. All times: since the goggles were started
//! ```

use crate::channels::Source;
use crate::goggles_osd::{Antenna, Osd, Warning, LOW_BATTERY};
use crate::notes::field;
use crate::osd_set::{Set, Sign, When, RECEIVERS, SIGNS};
use crate::scan::{cut, number};
use crate::storage::FULL_BYTES;

/// Older: the receiver stands still or has ended. It writes at least each second
pub const OLD_MS: i64 = 2500;
/// The same for run/radio/status, which is written every 2 s
const STATUS_OLD_MS: i64 = 5000;
/// "After a change" is shown for so long
const CHANGE_MS: i64 = 5000;
const TEXT: usize = 40;
const WARNINGS: usize = 3;
/// The air unit does not take the region's limit (fpvos_air.h). For after the landing
const VTX_LIMIT: &str = "VTX over limit";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    pub source: Source,
    pub channel: String,
    pub antennas: Option<[Antenna; 4]>,
    pub link: Option<i32>,
    pub db: Option<i32>,
    pub picture: Option<String>,
    pub kbps: Option<i32>,
    pub latency: Option<i32>,
    pub heat: Option<i32>,
    pub loss: Option<i32>,
    pub aircraft: Option<i32>,
    pub lost: Option<i64>,
    /// No picture on this channel yet: "Searching on F2 5760 MHz". Not in the file, see `searches`
    pub searching: Option<String>,
    pub away: bool,
    pub warn: Vec<String>,
    pub note: Option<String>,
    pub at: i64,
}

fn antennas(text: &str) -> Option<[Antenna; 4]> {
    let (used, _) = number(field(text, "ants")?)?;
    let mut bars = field(text, "bars").unwrap_or_default().split(',');
    let mut one = || number(bars.next()?).map(|(n, _)| n.clamp(0, 4) as i32);
    Some(std::array::from_fn(|i| Antenna { used: used >> i & 1 != 0, bars: one() }))
}

impl Signs {
    /// `None`: it is not whole, or nobody we know
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.strip_suffix('\n')?;
        let (at, _) = number(field(text, "at")?)?;
        let name = field(text, "source")?;
        let source = RECEIVERS.iter().find(|r| r.1 == name)?.0;
        let int = |key| number(field(text, key)?).and_then(|(n, _)| i32::try_from(n).ok());
        let some = |key| field(text, key).filter(|t| !t.is_empty()).map(|t| cut(t, TEXT).to_owned());
        let knows = |sign: Sign, v: Option<i32>| v.filter(|_| sign.is_of(source));
        Some(Self {
            source,
            channel: some("channel").unwrap_or_default(),
            antennas: antennas(text),
            link: int("link").map(|n| n.clamp(0, 4)),
            db: knows(Sign::Level, int("db")),
            picture: some("picture"),
            kbps: knows(Sign::BitRate, int("kbps")),
            latency: knows(Sign::Latency, int("latency")),
            heat: knows(Sign::Heat, int("heat")),
            loss: knows(Sign::Loss, int("loss")),
            aircraft: knows(Sign::Aircraft, int("aircraft").filter(|n| (0..=100).contains(n))),
            lost: field(text, "lost").and_then(number).map(|(n, _)| n),
            searching: None,
            away: int("away") == Some(1),
            warn: text.lines().filter_map(|l| l.strip_prefix("warn=")).take(WARNINGS).map(|t| cut(t, TEXT).into()).collect(),
            note: some("note"),
            at,
        })
    }

    /// What is said until a channel's first picture, alike for all receivers. `status`: run/radio/status, where each of them says
    /// whether a picture comes, and the frequency. A picture that was there before is lost, not searched for
    pub fn searches(&self, status: &str, now: i64) -> Option<String> {
        let mhz = self.mhz(status, now)?;
        if field(status, "video") != Some("0") || self.lost.is_some() || self.away {
            return None;
        }
        Some(format!("Searching on {} {mhz} MHz", self.channel))
    }

    /// The frequency of this channel, while run/radio/status is this receiver's and fresh
    pub fn mhz(&self, status: &str, now: i64) -> Option<i64> {
        let is = |key| field(status, key);
        let name = RECEIVERS.iter().find(|r| r.0 == self.source)?.1;
        let ours = is("source") == Some(name) && is("channel") == Some(&*self.channel);
        let told = number(is("at")?).is_some_and(|(at, _)| (0..STATUS_OLD_MS).contains(&(now - at)));
        number(is("mhz")?).map(|(mhz, _)| mhz).filter(|_| ours && told)
    }

    pub fn is_fresh(&self, now: i64) -> bool {
        (0..OLD_MS).contains(&(now - self.at))
    }
}

/// The goggles' card, for recordings
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Space {
    /// So many seconds of a recording
    Left(i64),
    Full,
    Missing,
    /// A computer at the cable has it
    Away,
}

/// How fast a recording fills the card. Before one was measured: DJI's recorder, as DJI's own sign counts (2h18min for 31.3 GB)
#[derive(Clone, Copy, Debug)]
pub struct Rate {
    a_second: i64,
    /// Since when it records; when it was looked at first, and what was free then
    from: Option<(i64, i64, i64)>,
}

impl Default for Rate {
    fn default() -> Self {
        Self { a_second: 3_750_000, from: None }
    }
}

impl Rate {
    /// Room may be taken in large pieces: not told by less
    const LONG_MS: i64 = 120_000;

    /// `free`: bytes, None without a card. `since`: when the recording that runs has begun
    pub fn look(&mut self, free: Option<i64>, since: Option<i64>, now: i64) -> Space {
        let Some(free) = free else {
            self.from = None;
            return Space::Missing;
        };
        self.from = since.map(|is| self.from.filter(|f| f.0 == is).unwrap_or((is, now, free)));
        if let Some((_, at, was)) = self.from.filter(|f| now - f.1 >= Self::LONG_MS && f.2 > free) {
            self.a_second = ((was - free) * 1000 / (now - at)).clamp(500_000, 200_000_000);
        }
        match free - FULL_BYTES {
            ..0 => Space::Full,
            room => Space::Left(room / self.a_second),
        }
    }
}

/// What the goggles know themselves
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Goggles {
    pub battery: Option<(i32, bool)>,
    /// Since when they record
    pub recording: Option<i64>,
    pub card: Option<Space>,
    /// "14:32"
    pub clock: String,
    /// The last recording ended by itself, or did not begin; for some seconds
    pub trouble: Option<String>,
}

/// "Signal lost", and since how many seconds
pub fn lost(seconds: i64) -> String {
    match seconds {
        ..=0 => "Signal lost".into(),
        s => format!("Signal lost {s}s"),
    }
}

/// The warnings, the red ones first: only amber ones may be left out. They are never switched off
pub fn warnings(s: &Signs, g: &Goggles, now: i64) -> Vec<Warning> {
    let mut all = Vec::new();
    all.extend(s.lost.map(|since| Warning::red(lost((now - since) / 1000))));
    all.extend(g.trouble.iter().map(Warning::red));
    all.extend(s.searching.iter().map(Warning::amber));
    let (limit, others): (Vec<_>, Vec<_>) = s.warn.iter().partition(|w| w.starts_with(VTX_LIMIT));
    all.extend(others.into_iter().map(Warning::amber));
    all.extend((g.card == Some(Space::Full)).then(|| Warning::amber("SD card full")));
    if let Some((percent, false)) = g.battery.filter(|b| b.0 <= LOW_BATTERY) {
        all.push(Warning { text: format!("Goggles battery {percent}%"), red: percent <= LOW_BATTERY / 3 });
    }
    all.extend(limit.into_iter().map(Warning::amber));
    all.sort_by_key(|w| !w.red);
    all.truncate(WARNINGS);
    all
}

/// The value a sign had when it was last told as a change, and when that was
#[derive(Clone, Debug, Default)]
struct Told {
    number: Option<i64>,
    text: String,
    at: Option<i64>,
}

/// The temperature of the VTX: from WARM on it is shown, also with its sign off, until it is below COOL; from HOT on in red. The P1
/// alone on a desk had 88 °C after some minutes, and 94 °C on a walk
const WARM: i32 = 80;
const COOL: i32 = 76;
pub const HOT: i32 = 88;

/// Remembers what changed
#[derive(Clone, Debug, Default)]
pub struct Shown {
    told: [Told; SIGNS],
    warm: bool,
}

impl Shown {
    /// Whether this sign is shown now. `by`: a smaller difference is no change
    fn news(&mut self, sign: Sign, when: When, number: Option<i64>, by: i64, text: &str, now: i64) -> bool {
        let t = &mut self.told[sign as usize];
        let differs = match (t.number, number) {
            (Some(was), Some(is)) => (is - was).abs() >= by,
            (was, is) => was != is,
        };
        if differs || t.text != text || t.at.is_none() {
            *t = Told { number, text: text.into(), at: Some(now) };
        }
        match when {
            When::Always => true,
            When::Change => t.at.is_some_and(|at| now - at < CHANGE_MS),
            When::Off => false,
        }
    }

    pub fn step(&mut self, s: &Signs, g: &Goggles, set: &Set, now: i64) -> Osd {
        self.warm = s.heat.is_some_and(|c| c >= WARM || (self.warm && c >= COOL));
        let warm = self.warm;
        let mut is =
            |sign: Sign, number: Option<i64>, by: i64, text: &str| sign.is_of(s.source) && self.news(sign, set.when[sign as usize], number, by, text, now);
        let wide = |v: Option<i32>| v.map(i64::from);
        let used = s.antennas.map(|all| (0..).zip(all).map(|(i, a)| i64::from(a.used) << i).sum());
        let picture = s.picture.as_deref().unwrap_or("");
        Osd {
            link: s.link,
            lost: s.lost.is_some(),
            antennas: s.antennas.filter(|_| is(Sign::Antennas, used, 1, "")),
            channel: Some(s.channel.clone()).filter(|t| is(Sign::Channel, None, 1, t) && !t.is_empty()),
            battery: g.battery.filter(|b| is(Sign::Battery, Some(b.0.into()), 10, if b.1 { "+" } else { "" })),
            db: s.db.filter(|db| is(Sign::Level, Some((*db).into()), 10, "")),
            recording: g.recording.filter(|since| is(Sign::Recording, Some(*since), 1, "")).map(|since| (now - since).max(0) / 1000),
            kbps: s.kbps.filter(|v| is(Sign::BitRate, Some((*v).into()), i64::from(v / 4).max(1000), "")),
            latency: s.latency.filter(|v| is(Sign::Latency, Some((*v).into()), 8, "")),
            clock: Some(g.clock.clone()).filter(|t| is(Sign::Clock, None, 1, t) && !t.is_empty()),
            card: g.card.filter(|v| match v {
                Space::Left(s) => is(Sign::Card, Some(*s), 600, ""),
                Space::Full => is(Sign::Card, None, 1, "full"),
                Space::Missing => is(Sign::Card, None, 1, "none"),
                Space::Away => is(Sign::Card, None, 1, "away"),
            }),
            picture: s.picture.clone().filter(|_| is(Sign::Picture, None, 1, picture)),
            heat: s.heat.filter(|_| is(Sign::Heat, wide(s.heat), 5, "") || warm),
            warm,
            loss: s.loss.filter(|_| is(Sign::Loss, wide(s.loss), 10, "")),
            aircraft: s.aircraft.filter(|_| is(Sign::Aircraft, wide(s.aircraft), 10, "")),
            warnings: warnings(s, g, now).into_iter().chain(s.note.iter().map(Warning::amber)).take(WARNINGS).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "source=fpvos\nchannel=CH 15\nants=12\nbars=0,0,3,9\nkbps=24310\nlatency=28\ndb=-60\nwarn=a\nwarn=b\nlost=9000\nat=10000\n";

    #[test]
    fn whole_or_not_at_all() {
        let s = Signs::parse(TEXT).unwrap();
        assert_eq!((s.source, &*s.channel, s.kbps, s.latency, s.db), (Source::Fpvos, "CH 15", Some(24310), Some(28), None));
        assert_eq!(s.antennas.unwrap().map(|a| (a.used, a.bars)), [(false, Some(0)), (false, Some(0)), (true, Some(3)), (true, Some(4))]);
        assert!(s.is_fresh(12_499) && !s.is_fresh(12_500) && !s.is_fresh(9_999));
        assert_eq!((Signs::parse(&TEXT[..TEXT.len() - 1]), Signs::parse("source=x\nat=1\n")), (None, None));
        let each = Signs::parse(&TEXT.replace("bars=0,0,3,9", "link=3")).unwrap();
        assert_eq!((each.antennas.unwrap()[3], each.link), (Antenna { used: true, bars: None }, Some(3)));
        let other = Signs::parse(&TEXT.replace("fpvos", "open_ofdm")).unwrap();
        assert_eq!((other.kbps, other.latency, other.db), (None, None, Some(-60)));
    }

    #[test]
    fn it_searches_until_the_first_picture() {
        let status = "source=open_ofdm\nchannel=F2\nmhz=5760\nvideo=0\nsignal=0\nat=9000\n";
        let signs = |more: &str| Signs::parse(&format!("source=open_ofdm\nchannel=F2\n{more}at=10000\n")).unwrap();
        let mut s = signs("");
        s.searching = s.searches(status, 10_000);
        assert_eq!(warnings(&s, &Goggles::default(), 10_000), [Warning::amber("Searching on F2 5760 MHz")]);
        let none = |s: &Signs, status: &str, now| assert_eq!(s.searches(status, now), None);
        none(&s, &status.replace("video=0", "video=1"), 10_000);
        none(&s, &status.replace("F2", "F4"), 10_000); // the channel before
        none(&s, &status.replace("open_ofdm", "analog"), 10_000);
        none(&s, status, 14_000); // nobody says it any more
        none(&s, "", 10_000);
        none(&signs("lost=9500\n"), status, 10_000);
        none(&signs("away=1\n"), status, 10_000);
    }

    #[test]
    fn dji_as_dji_ours_h_says_it() {
        let s = Signs::parse("source=dji\nlink=4\nkbps=24310\nlatency=28\naircraft=71\nat=10000\n").unwrap();
        assert_eq!((s.source, s.link, s.kbps, s.latency, s.aircraft), (Source::Dji, Some(4), Some(24310), Some(28), Some(71)));
        assert_eq!(Signs::parse("source=fpvos\naircraft=71\nat=1\n").unwrap().aircraft, None);
    }

    #[test]
    fn warnings_come_whatever_is_off() {
        let s = Signs::parse(TEXT).unwrap();
        let g = Goggles { battery: Some((5, false)), trouble: Some("Recording stopped".into()), ..Goggles::default() };
        let set = Set { when: [When::Off; SIGNS], ..Set::default() };
        let o = Shown::default().step(&s, &g, &set, 13_100);
        assert_eq!(o.warnings, [Warning::red("Signal lost 4s"), Warning::red("Recording stopped"), Warning::red("Goggles battery 5%")]);
        let better = Goggles { battery: Some((12, false)), ..g };
        assert_eq!(warnings(&s, &better, 13_100)[2], Warning::amber("a"));
        assert!(!Sign::ALL.iter().any(|sign| o.has(*sign)));
    }

    /// Nobody can do anything about it in flight
    #[test]
    fn the_limit_of_the_region_comes_last() {
        assert!(include_str!("../../../forks/fpvos/include/fpvos_air.h").contains(&format!("\"{VTX_LIMIT}: %d mW\"")), "as the receiver says it");
        let of = |warn: &[&str], percent| {
            let s = Signs { warn: warn.iter().map(|w| (*w).into()).collect(), ..Signs::default() };
            warnings(&s, &Goggles { battery: Some((percent, false)), card: Some(Space::Full), ..Goggles::default() }, 0)
        };
        let (heat, limit) = ("Goggles hot (88 C): low power", "VTX over limit: 500 mW");
        assert_eq!(of(&[limit], 12), [Warning::amber("SD card full"), Warning::amber("Goggles battery 12%"), Warning::amber(limit)]);
        assert_eq!(of(&[limit], 5)[0], Warning::red("Goggles battery 5%"));
        assert_eq!(of(&[heat, limit], 12), [Warning::amber(heat), Warning::amber("SD card full"), Warning::amber("Goggles battery 12%")], "heat stays first");
        assert_eq!(of(&[heat, limit], 90)[2], Warning::amber(limit));
    }

    #[test]
    fn the_time_left_as_dji_counts_it_and_then_as_measured() {
        let mut r = Rate::default();
        let min = |s| if let Space::Left(s) = s { s / 60 } else { -1 };
        assert_eq!(min(r.look(Some(31_327_911_936), None, 0)), 138); // 2h18min
        assert_eq!((r.look(None, None, 0), r.look(Some(FULL_BYTES - 1), None, 0)), (Space::Missing, Space::Full));
        let free = |s: i64| Some(30_100_000_000 - s * 10_000_000); // lossless
        assert_eq!(r.look(free(0), Some(5), 5000), Space::Left(8000));
        assert_eq!(r.look(free(119), Some(5), 124_000), Space::Left((30_000_000_000 - 1_190_000_000) / 3_750_000));
        assert_eq!(r.look(free(120), Some(5), 125_000), Space::Left(2880));
        assert_eq!(r.look(free(121), None, 126_000), Space::Left(2879));
        assert_eq!(r.look(free(500), Some(130_000), 900_000), Space::Left(2500));
        // another one begins anew
    }

    #[test]
    fn a_full_card_is_told_and_djis_picture_has_none_of_it() {
        let g = Goggles { card: Some(Space::Full), clock: "14:32".into(), ..Goggles::default() };
        let s = |source| Signs { source, ..Signs::default() };
        let (set, off) = (Set::default(), Set { when: [When::Off; SIGNS], ..Set::default() });
        let o = Shown::default().step(&s(Source::Analog), &g, &set, 1000);
        assert_eq!((o.card, o.clock.as_deref()), (Some(Space::Full), Some("14:32")));
        assert_eq!(Shown::default().step(&s(Source::Analog), &g, &off, 1000).warnings, [Warning::amber("SD card full")]);
        let dji = Shown::default().step(&s(Source::Dji), &g, &set, 1000);
        assert_eq!((dji.card, dji.clock), (None, None));
    }

    /// Its sign is off as delivered: nobody would see it coming
    #[test]
    fn a_hot_vtx_is_shown_until_it_is_cool() {
        let (mut shown, off) = (Shown::default(), Set::default());
        let mut at = |c: Option<i32>, set: &Set| {
            let s = Signs { source: Source::Fpvos, heat: c, ..Signs::default() };
            let o = shown.step(&s, &Goggles::default(), set, 1000);
            (o.heat, o.warm, o.seen(set).when[Sign::Heat as usize])
        };
        let (none, is) = ((None, false, When::Off), |c| (Some(c), true, When::Always));
        assert_eq!([79, 80, 88, 76, 75, 79].map(|c| at(Some(c), &off)), [none, is(80), is(88), is(76), none, none]);
        assert_eq!((at(Some(94), &off), at(None, &off), at(Some(78), &off)), (is(94), none, none), "another link");
        let always = Set { when: [When::Always; SIGNS], ..off };
        assert_eq!(at(Some(60), &always), (Some(60), false, When::Always));
        assert_eq!(Signs::parse("source=analog\nheat=94\nat=1\n").unwrap().heat, None);
    }

    #[test]
    fn after_a_change_for_some_seconds() {
        let (mut shown, g) = (Shown::default(), Goggles { battery: Some((76, false)), ..Goggles::default() });
        let set = Set { when: [When::Change; SIGNS], ..Set::default() };
        let mut s = Signs { source: Source::Fpvos, channel: "CH 15".into(), latency: Some(28), ..Signs::default() };
        let is = |o: Osd| (o.channel.is_some(), o.latency.is_some(), o.battery.is_some());
        assert_eq!(is(shown.step(&s, &g, &set, 1000)), (true, true, true));
        assert_eq!(is(shown.step(&s, &g, &set, 6000)), (false, false, false));
        (s.latency, s.channel) = (Some(33), "CH 16".into());
        assert_eq!(is(shown.step(&s, &g, &set, 7000)), (true, false, false));
        s.latency = Some(36);
        assert_eq!(is(shown.step(&s, &g, &set, 8000)), (true, true, false));
    }
}
