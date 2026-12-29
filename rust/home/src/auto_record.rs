//! "Auto-record", the same for all receivers: what the user chose for all of them and for one alone (kept in the fleet's file), and
//! when a recording begins and ends by it. Home does it itself, by the same request as its Record (recorder.rs), and by what every
//! receiver says of its picture and its aircraft (link.rs): the receivers' own settings for it mean three different things, and
//! fpvOS leaves its own out where Home has a recorder. They are taken over once and switched off (`OLD`).
//!
//! Whatever the user does comes first: what was begun by hand is not ended here, and what was ended by hand does not begin again
//! until the picture was gone, or the aircraft was disarmed. Never on DJI's own link: DJI has its own setting.

use home_ui::Key;

use crate::channels::Source;
use crate::fleet::Fleet;

/// No picture for so long: it is over. As Analog had it
const GONE_MS: i64 = 5_000;
/// No picture for so long: the aircraft may be another one, or was switched off
const FORGET_MS: i64 = 300_000;
/// The picture is back, and the aircraft was armed: it has so long to say that it is not
const BACK_MS: i64 = 4_000;
/// A start shows by then: HDZero waits for the panel first
const ANSWER_MS: i64 = 6_000;
const TRIES: u32 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Off,
    Video,
    Armed,
}

impl When {
    pub const ALL: [When; 3] = [When::Off, When::Video, When::Armed];

    pub fn said(self) -> &'static str {
        match self {
            When::Off => "Off",
            When::Video => "With video",
            When::Armed => "While armed",
        }
    }

    fn key(self) -> &'static str {
        match self {
            When::Off => "off",
            When::Video => "video",
            When::Armed => "armed",
        }
    }

    pub fn read(text: &str) -> Option<When> {
        Self::ALL.into_iter().find(|w| w.key() == text)
    }
}

/// Nobody can say of an analog picture whether its aircraft is armed: it has no text, only pixels
pub fn knows_armed(source: Source) -> bool {
    !matches!(source, Source::Analog | Source::Dji)
}

/// For all receivers, and for each of them what it has of its own
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub all: When,
    pub own: [Option<When>; 4],
}

impl Choice {
    /// What was chosen for this one
    pub fn chosen(&self, source: Source) -> When {
        self.own[source as usize].unwrap_or(self.all)
    }

    /// What it does by that. Too much is recorded rather than no flight at all
    pub fn of(&self, source: Source) -> When {
        match self.chosen(source) {
            _ if source == Source::Dji => When::Off,
            When::Armed if !knows_armed(source) => When::Video,
            when => when,
        }
    }

    pub fn with(self, source: Source, own: Option<When>) -> Choice {
        let mut out = self;
        out.own[source as usize] = own.filter(|_| source != Source::Dji);
        out
    }

    /// The lines of the fleet's file
    pub fn text(&self) -> String {
        let all = (self.all != When::Off).then(|| format!("record={}\n", self.all.key()));
        let own = Source::ALL.into_iter().filter_map(|s| Some(format!("record.{}={}\n", s.about().id, self.own[s as usize]?.key())));
        all.into_iter().chain(own).collect()
    }

    /// With that line of it. One that makes no sense changes nothing
    pub fn read(self, key: &str, value: &str) -> Choice {
        let Some(when) = When::read(value) else { return self };
        match key.strip_prefix("record.") {
            Some(id) => Source::from_id(id).map_or(self, |s| self.with(s, Some(when))),
            None => Choice { all: when, ..self },
        }
    }
}

/// The next of them, or with Left the one before. Around the ends
fn turn<T: Copy + PartialEq>(all: &[T], now: T, key: Key) -> T {
    let i = all.iter().position(|w| *w == now).unwrap_or(0);
    all[(i + if key == Key::Left { all.len() - 1 } else { 1 }) % all.len()]
}

pub fn turn_all(c: Choice, key: Key) -> Choice {
    Choice { all: turn(&When::ALL, c.all, key), ..c }
}

fn can(source: Source) -> impl Iterator<Item = When> {
    When::ALL.into_iter().filter(move |w| *w != When::Armed || knows_armed(source))
}

/// On its own page: as all receivers, then each value of its own
pub fn turn_own(c: Choice, source: Source, key: Key) -> Choice {
    let all: Vec<Option<When>> = std::iter::once(None).chain(can(source).map(Some)).collect();
    c.with(source, turn(&all, c.own[source as usize], key))
}

/// Over its picture: only what it does. The value of all receivers is not one of its own
pub fn turn_flying(c: Choice, source: Source, key: Key) -> Choice {
    let all: Vec<When> = can(source).collect();
    let next = turn(&all, c.of(source), key);
    let common = c.with(source, None);
    c.with(source, Some(next).filter(|w| *w != common.of(source)))
}

/// The receivers' own settings from before: part, key, its value for "on" and for "off", and what "on" is here
const OLD: [(&str, Source, &str, &str, &str, When); 3] = [
    ("analog", Source::Analog, "auto_rec", "on", "off", When::Video),
    ("fpvos", Source::Fpvos, "auto_record", "on", "off", When::Armed),
    ("open_ofdm", Source::Hdzero, "rec_start", "Automatic", "Switch or button", When::Video),
];

/// Whether this setting of a receiver's is Home's now
pub fn is_old(part: &str, key: &str) -> bool {
    OLD.iter().any(|o| (o.0, o.2) == (part, key))
}

/// What a receiver still has switched on goes to its own value here, and off there: part, key and value for that
pub fn adopt(fleet: &Fleet, value: impl Fn(&str, &str) -> Option<String>) -> Option<(Fleet, Vec<(&'static str, &'static str, &'static str)>)> {
    let on: Vec<_> = OLD.into_iter().filter(|(part, _, key, on, ..)| value(part, key).as_deref() == Some(*on)).collect();
    let record = on.iter().fold(fleet.record, |c, (_, source, .., when)| c.with(*source, Some(*when)));
    (!on.is_empty()).then(|| (Fleet { record, ..fleet.clone() }, on.iter().map(|(part, _, key, _, off, _)| (*part, *key, *off)).collect()))
}

// ---- while a receiver runs ----

/// What is seen of the receiver that runs, some times a second
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    pub now: i64,
    pub when: When,
    /// `None`: it does not say, or its last word is old
    pub picture: Option<bool>,
    pub armed: Option<bool>,
    /// Whether it records. `None`: it cannot now
    pub records: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Ready,
    /// A start was asked for then, for so many times
    Asked(i64, u32),
    /// It runs, and was begun here
    Own,
    /// The user has it, or it ended: not before the next picture or flight
    Out,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Auto {
    state: State,
    /// Since when there is a picture, or none
    there: Option<i64>,
    gone: Option<i64>,
    /// As it was said last on this channel
    armed: Option<bool>,
}

impl Auto {
    fn look(&mut self, s: &Seen) {
        match s.picture {
            Some(true) => {
                self.there.get_or_insert(s.now);
                self.gone = None;
            }
            Some(false) => {
                self.gone.get_or_insert(s.now);
                self.there = None;
            }
            None => {}
        }
        self.armed = s.armed.or(self.armed.filter(|_| !self.gone_for(s.now, FORGET_MS)));
    }

    /// Another channel of the same receiver: another aircraft, and the recording goes on
    pub fn moved(&mut self) {
        *self = Self { state: self.state, ..Self::default() };
    }

    fn gone_for(&self, now: i64, ms: i64) -> bool {
        self.gone.is_some_and(|since| now - since >= ms)
    }

    fn begins(&self, s: &Seen) -> bool {
        let there = |ms| s.picture == Some(true) && self.there.is_some_and(|since| s.now - since >= ms);
        match s.when {
            When::Off => false,
            When::Video => there(0),
            When::Armed => there(0) && s.armed == Some(true) || there(BACK_MS) && self.armed == Some(true),
        }
    }

    fn is_over(&self, s: &Seen) -> bool {
        self.gone_for(s.now, GONE_MS) || (s.when == When::Armed && self.armed == Some(false))
    }

    /// What is asked of the recorder: `Some(true)`: begin. `room`: whether there is any on the card, looked at before a start
    pub fn step(&mut self, s: &Seen, room: impl Fn() -> bool) -> Option<bool> {
        self.look(s);
        let Some(records) = s.records else {
            // the receiver ended, and the recording with it: once it is back that is a new start
            if matches!(self.state, State::Asked(..) | State::Own) {
                self.state = State::Ready;
            }
            return None;
        };
        if s.when == When::Off {
            self.state = State::Ready; // what runs goes on
            return None;
        }
        match self.state {
            State::Asked(..) | State::Own if self.is_over(s) => {
                self.state = State::Ready;
                return Some(false);
            }
            State::Asked(..) if records => self.state = State::Own,
            State::Asked(at, _) if s.now - at < ANSWER_MS => {}
            State::Asked(_, tries) if tries < TRIES && room() => return self.ask(s.now, tries + 1),
            State::Asked(..) => self.state = State::Out,
            State::Own if !records => self.state = State::Out,
            State::Own => {}
            State::Out if self.is_over(s) => self.state = State::Ready,
            State::Out => {}
            State::Ready if !self.begins(s) => {}
            State::Ready if records => self.state = State::Out,
            State::Ready if room() => return self.ask(s.now, 1),
            State::Ready => {}
        }
        None
    }

    fn ask(&mut self, now: i64, tries: u32) -> Option<bool> {
        self.state = State::Asked(now, tries);
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANALOG: Source = Source::Analog;
    const HDZERO: Source = Source::Hdzero;

    /// A receiver that obeys, looked at once a second
    #[derive(Default)]
    struct Run {
        auto: Auto,
        now: i64,
        when: When,
        records: bool,
        asked: Vec<bool>,
        full: bool,
        deaf: bool,
    }

    impl Run {
        fn new(when: When) -> Run {
            Run { when, ..Run::default() }
        }

        fn go(&mut self, seconds: i64, picture: bool, armed: Option<bool>) -> &mut Self {
            for _ in 0..seconds {
                self.now += 1000;
                let seen = Seen { now: self.now, when: self.when, picture: Some(picture), armed, records: Some(self.records) };
                let full = self.full;
                if let Some(on) = self.auto.step(&seen, || !full) {
                    self.asked.push(on);
                    self.records = if self.deaf { self.records } else { on };
                }
            }
            self
        }

        fn asked(&mut self) -> Vec<bool> {
            std::mem::take(&mut self.asked)
        }
    }

    #[test]
    fn with_video() {
        let mut r = Run::new(When::Video);
        assert_eq!(r.go(10, false, None).asked(), []);
        assert_eq!(r.go(1, true, None).asked(), [true]);
        assert_eq!(r.go(60, true, None).go(4, false, None).go(9, true, None).asked(), [], "a short loss is one recording");
        assert_eq!(r.go(6, false, None).asked(), [false]);
        assert_eq!(r.go(60, false, None).go(3, true, None).asked(), [true]);
    }

    #[test]
    fn while_armed() {
        let mut r = Run::new(When::Armed);
        assert_eq!(r.go(20, true, None).go(20, true, Some(false)).asked(), []);
        assert_eq!(r.go(3, true, Some(true)).asked(), [true]);
        assert_eq!(r.go(30, true, None).asked(), [], "not known any more: it goes on");
        assert_eq!(r.go(1, true, Some(false)).asked(), [false]);
        // lost in flight: the text says nothing of armed after that
        r.go(3, true, Some(true)).go(8, false, None);
        assert_eq!(r.asked(), [true, false]);
        assert_eq!(r.go(3, true, None).asked(), []);
        assert_eq!(r.go(3, true, None).asked(), [true]);
        // and one that was switched off and on says so in time
        r.go(1, true, Some(false)).go(1, true, Some(true)).go(8, false, None).asked();
        assert_eq!(r.go(2, true, None).go(20, true, Some(false)).go(20, true, None).asked(), []);
        // long gone: another aircraft
        r.go(1, true, Some(true)).go(400, false, None).asked();
        assert_eq!(r.go(60, true, None).asked(), []);
    }

    #[test]
    fn the_user_comes_first() {
        let mut r = Run::new(When::Video);
        r.go(3, true, None).asked();
        r.records = false;
        assert_eq!(r.go(60, true, None).asked(), [], "ended by hand, or the card is full");
        assert_eq!(r.go(6, false, None).go(1, true, None).asked(), [true]);
        let mut r = Run { records: true, ..Run::new(When::Video) };
        assert_eq!(r.go(5, true, None).go(9, false, None).asked(), [], "begun by hand");
    }

    #[test]
    fn another_value_while_it_runs() {
        let mut r = Run::new(When::Off);
        assert_eq!(r.go(5, true, Some(true)).asked(), []);
        r.when = When::Video;
        assert_eq!(r.go(1, true, Some(true)).asked(), [true]);
        r.go(1, true, Some(true));
        r.when = When::Off;
        assert_eq!(r.go(9, false, None).asked(), [], "what runs goes on");
    }

    #[test]
    fn no_room_and_no_answer() {
        let mut r = Run { full: true, ..Run::new(When::Video) };
        assert_eq!(r.go(20, true, None).asked(), []);
        r.full = false;
        assert_eq!(r.go(1, true, None).asked(), [true], "another card");
        let mut r = Run { deaf: true, ..Run::new(When::Video) };
        assert_eq!(r.go(90, true, None).asked(), [true; 3]);
    }

    #[test]
    fn a_crash_and_another_channel() {
        let mut r = Run::new(When::Video);
        r.go(3, true, None).asked();
        r.auto.moved();
        assert_eq!(r.go(3, true, None).go(6, false, None).asked(), [false], "still its own");
        r.go(3, true, None).asked();
        let gone = Seen { now: r.now, when: r.when, picture: None, armed: None, records: None };
        assert_eq!(r.auto.step(&gone, || true), None);
        r.records = false;
        assert_eq!(r.go(3, true, None).asked(), [true], "it came back");
    }

    #[test]
    fn nothing_is_known() {
        let mut auto = Auto::default();
        let seen = |now, picture, records| Seen { now, when: When::Video, picture, armed: None, records };
        assert_eq!(auto.step(&seen(1, Some(true), None), || true), None, "no recorder");
        assert_eq!(auto.step(&seen(2, None, Some(false)), || true), None, "an old word is none");
        assert_eq!(auto.step(&seen(3, Some(true), Some(false)), || true), Some(true));
        assert_eq!(auto.step(&seen(4, None, Some(true)), || true), None);
        assert_eq!(auto.step(&seen(60_000, None, Some(true)), || true), None, "a receiver that hangs");
    }

    #[test]
    fn for_all_or_for_one() {
        let c = Choice { all: When::Armed, ..Choice::default() };
        assert_eq!(Source::ALL.map(|s| c.of(s)), [When::Off, When::Video, When::Armed, When::Armed], "DJI, Analog and the others");
        let own = c.with(HDZERO, Some(When::Off));
        assert_eq!((own.of(HDZERO), own.with(HDZERO, None)), (When::Off, c));
        assert_eq!(own.text(), "record=armed\nrecord.open_ofdm=off\n");
        let read = own.text().lines().filter_map(|l| l.split_once('=')).fold(Choice::default(), |c, (k, v)| c.read(k, v));
        assert_eq!(read, own);
        assert_eq!(own.read("record", "x").read("record.x", "off").read("record.dji", "video"), own);
        assert_eq!(Choice::default().text(), "");
    }

    #[test]
    fn it_turns() {
        let steps = |source, n| {
            let mut c = Choice::default();
            (0..n)
                .map(|_| {
                    c = turn_own(c, source, Key::Right);
                    c.own[source as usize].map_or("all", When::said)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(steps(HDZERO, 4), ["Off", "With video", "While armed", "all"]);
        assert_eq!(steps(ANALOG, 3), ["Off", "With video", "all"]);
        assert_eq!(turn_own(Choice::default(), ANALOG, Key::Left).own[ANALOG as usize], Some(When::Video));
        assert_eq!(turn_all(Choice::default(), Key::Left).all, When::Armed);
        // over the picture: back at the value of all receivers it has none of its own
        let on = turn_flying(Choice::default(), ANALOG, Key::Right);
        assert_eq!((on.of(ANALOG), turn_flying(on, ANALOG, Key::Right)), (When::Video, Choice::default()));
    }

    #[test]
    fn what_was_on_before_stays() {
        let had = |part: &str, key: &str| match (part, key) {
            ("fpvos", "auto_record") => Some("on".into()),
            ("open_ofdm", "rec_start") => Some("Automatic".into()),
            ("analog", "auto_rec") => Some("off".into()),
            _ => None,
        };
        let (fleet, off) = adopt(&Fleet::default(), had).unwrap();
        assert_eq!(fleet.record.own, [None, None, Some(When::Armed), Some(When::Video)]);
        assert_eq!(off, [("fpvos", "auto_record", "off"), ("open_ofdm", "rec_start", "Switch or button")]);
        assert_eq!(adopt(&Fleet::default(), |_, _| None), None);
    }
}
