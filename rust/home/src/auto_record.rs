//! "Auto-record", the same for all receivers: what the user chose for all of them and for one alone (kept in the fleet's file), and
//! when a recording begins and ends by it. Home does it itself, by the same request as its Record (recorder.rs), and by what every
//! receiver says of its picture and its aircraft (link.rs): the receivers' own settings for it mean three different things, and
//! fpvOS leaves its own out where Home has a recorder. They are taken over once and switched off (`OLD`).
//!
//! Whatever the user does comes first: what was begun by hand is not ended here, and what was ended by hand does not begin again
//! until the picture was gone, or the aircraft was disarmed. Never on DJI's own link: DJI has its own setting.
//!
//! "While armed" goes by what is surely said (armed.rs). As long as nothing is known, all is recorded with video: too much rather than
//! no flight. On an analog receiver "With video" is "While armed" while ELRS Backpack is on (`Backpack`), unless the user chose it with
//! the Backpack on (`When::Hand`).

use home_ui::Key;

use crate::channels::Source;
use crate::fleet::Fleet;

/// No picture for so long: it is over. As Analog had it
const GONE_MS: i64 = 5_000;
/// A new picture, or one that is back: its text has so long to say "disarmed", else every battery plugged in is a short file
const TEXT_MS: i64 = 4_000;
/// A start shows by then: HDZero waits for the panel first
const ANSWER_MS: i64 = 6_000;
const TRIES: u32 = 3;
/// "Disarmed" is said for so long: the flight is over. A crash and a new start are one recording
const DISARMED_MS: i64 = 5_000;
/// The telemetry may end just as the aircraft arms: a "disarmed" holds a recording back no longer than this. It has to be above the longest
/// gap of a healthy link, or the table is recorded in many short files
pub const DOWN_MS: i64 = 4_000;
/// Who does something that only a drone on the ground allows wants a younger one than that. How often Backpack speaks on a healthy link is
/// not measured yet: its log says it each minute ("arm state from telemetry: every ... ms")
pub const SURE_MS: i64 = 1_000;
/// "Armed" in the telemetry. An older one is none: then it goes on with video
pub const UP_MS: i64 = 10_000;
/// Whose last word got old may be in the air, for as long as a battery lasts
pub const DOUBT_MS: i64 = 1_800_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    #[default]
    Off,
    Video,
    Armed,
    /// With video, chosen while the Backpack was on: also with it
    Hand,
}

impl When {
    pub const ALL: [When; 3] = [When::Off, When::Video, When::Armed];

    pub fn said(self) -> &'static str {
        match self {
            When::Off => "Off",
            When::Video | When::Hand => "With video",
            When::Armed => "While armed",
        }
    }

    fn key(self) -> &'static str {
        match self {
            When::Off => "off",
            When::Video | When::Hand => "video",
            When::Armed => "armed",
        }
    }

    pub fn read(text: &str) -> Option<When> {
        Self::ALL.into_iter().find(|w| w.key() == text)
    }
}

/// What ELRS Backpack says of the aircraft (radio_wish.rs)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backpack {
    /// Off, or it has no bind phrase and hears no radio
    #[default]
    Off,
    /// The flight controller's word on arming. `None`: none so far, or an old one
    On(Option<bool>),
}

/// What is known now by one of the two ways to hear of the arming, each with its own rules for what is old: the flight controller in
/// the telemetry (radio_wish.rs), and the radio in its call (call_arm.rs)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Word {
    #[default]
    Nothing,
    Armed,
    Disarmed,
    /// It spoke, and then nothing more came: it may be in the air
    Doubt,
}

impl Backpack {
    /// `None`: that way is not there at all. They may speak of two aircraft, so when in doubt it is recorded: "armed" of one is enough,
    /// and "disarmed" counts only when nobody has become silent
    pub fn heard(telemetry: Option<Word>, call: Option<Word>) -> Backpack {
        if telemetry.is_none() && call.is_none() {
            return Backpack::Off;
        }
        let says = |word| telemetry == Some(word) || call == Some(word);
        Backpack::On(if says(Word::Armed) { Some(true) } else { (says(Word::Disarmed) && !says(Word::Doubt)).then_some(false) })
    }

    /// Whether this receiver's aircraft is known by it alone: "With video" is "While armed" there
    pub fn is_for(self, source: Source) -> bool {
        self != Backpack::Off && source == Source::Analog
    }
}

/// "With video" as it is stored when it is chosen now
fn video(by_radio: bool) -> When {
    if by_radio {
        When::Hand
    } else {
        When::Video
    }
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
    pub fn of(&self, source: Source, backpack: Backpack) -> When {
        match self.chosen(source) {
            _ if source == Source::Dji => When::Off,
            When::Hand => When::Video,
            When::Video if backpack.is_for(source) => When::Armed,
            when => when,
        }
    }

    pub fn with(self, source: Source, own: Option<When>) -> Choice {
        let mut out = self;
        out.own[source as usize] = own.filter(|_| source != Source::Dji);
        out
    }

    /// The lines of the fleet's file. A Home from before the Backpack's word reads "video", and leaves the line after it out
    pub fn text(&self) -> String {
        let lines = |key: &str, when: When| format!("{key}={}\n{}", when.key(), if when == When::Hand { format!("{key}.hand=1\n") } else { String::new() });
        let all = (self.all != When::Off).then(|| lines("record", self.all));
        let own = Source::ALL.into_iter().filter_map(|s| Some(lines(&format!("record.{}", s.about().id), self.own[s as usize]?)));
        all.into_iter().chain(own).collect()
    }

    /// With that line of it. One that makes no sense changes nothing
    pub fn read(self, key: &str, value: &str) -> Choice {
        if let Some(of) = key.strip_suffix(".hand") {
            let by_hand = |when| if when == When::Video && value == "1" { When::Hand } else { when };
            return match of.strip_prefix("record.") {
                Some(id) => Source::from_id(id).map_or(self, |s| self.with(s, self.own[s as usize].map(by_hand))),
                None => Choice { all: by_hand(self.all), ..self },
            };
        }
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

pub fn turn_all(c: Choice, key: Key, backpack: Backpack) -> Choice {
    let video = video(backpack != Backpack::Off);
    let now = if c.all == When::Hand || c.all == When::Video { video } else { c.all };
    Choice { all: turn(&[When::Off, video, When::Armed], now, key), ..c }
}

/// What can be chosen for this one, and what it does now, among those
fn can(c: Choice, source: Source, backpack: Backpack) -> (Vec<When>, When) {
    let video = video(backpack.is_for(source));
    let armed = (source != Source::Dji).then_some(When::Armed);
    let now = c.of(source, backpack);
    ([When::Off, video].into_iter().chain(armed).collect(), if now == When::Video { video } else { now })
}

/// On its own page: as all receivers, then each value of its own
pub fn turn_own(c: Choice, source: Source, key: Key, backpack: Backpack) -> Choice {
    let (can, now) = can(c, source, backpack);
    let all: Vec<Option<When>> = std::iter::once(None).chain(can.into_iter().map(Some)).collect();
    c.with(source, turn(&all, c.own[source as usize].map(|_| now), key))
}

/// Over its picture: only what it does. The value of all receivers is not one of its own
pub fn turn_flying(c: Choice, source: Source, key: Key, backpack: Backpack) -> Choice {
    let (all, now) = can(c, source, backpack);
    let own = c.with(source, Some(turn(&all, now, key)));
    let common = c.with(source, None);
    if own.of(source, backpack) == common.of(source, backpack) {
        common
    } else {
        own
    }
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
    /// What is surely said (armed.rs). `None`: not known
    pub armed: Option<bool>,
    /// The text over the picture may say it, and can only do so once there is one
    pub has_text: bool,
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
    /// The stop was asked for. It may record for a moment more, and the next one begins after that, however long it takes
    Stops,
    /// The user has it, or it ended: not before the next picture or flight
    Out,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Auto {
    state: State,
    /// Since when there is a picture, or none
    there: Option<i64>,
    gone: Option<i64>,
    /// Since when that is "no", without a break
    down: Option<i64>,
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
        self.down = (s.when == When::Armed && s.armed == Some(false)).then(|| self.down.unwrap_or(s.now));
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
        match (s.when, s.armed) {
            (When::Off, _) | (When::Armed, Some(false)) => false,
            (When::Armed, None) if s.has_text => there(TEXT_MS),
            _ => there(0),
        }
    }

    fn is_over(&self, s: &Seen) -> bool {
        let is_down = self.down.is_some_and(|since| s.now - since >= DISARMED_MS);
        self.gone_for(s.now, GONE_MS) || (s.when == When::Armed && is_down)
    }

    /// What is asked of the recorder: `Some(true)`: begin. `room`: whether there is any on the card, looked at before a start
    pub fn step(&mut self, s: &Seen, room: impl Fn() -> bool) -> Option<bool> {
        self.look(s);
        let Some(records) = s.records else {
            // the receiver ended, and the recording with it: once it is back that is a new start
            if matches!(self.state, State::Asked(..) | State::Own | State::Stops) {
                self.state = State::Ready;
            }
            return None;
        };
        if s.when == When::Off {
            self.state = State::Ready; // what runs goes on
            return None;
        }
        if self.state == State::Stops {
            if records {
                return None;
            }
            self.state = State::Ready;
        }
        match self.state {
            State::Asked(..) | State::Own if self.is_over(s) => {
                self.state = State::Stops;
                return Some(false);
            }
            State::Asked(..) if records => self.state = State::Own,
            State::Asked(at, _) if s.now - at < ANSWER_MS => {}
            State::Asked(_, tries) if tries < TRIES && room() => return self.ask(s.now, tries + 1),
            State::Asked(..) => self.state = State::Out,
            State::Own if !records => self.state = State::Out,
            State::Own => {}
            State::Out if self.is_over(s) => self.state = State::Ready,
            State::Out | State::Stops => {}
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
        /// It obeys a stop so many seconds later
        slow: i64,
        ends: Option<i64>,
        /// Of what was recorded so far
        seconds: i64,
        /// Analog's word comes from there
        backpack: Backpack,
        /// It has no text over the picture
        analog: bool,
    }

    impl Run {
        fn new(when: When) -> Run {
            Run { when, ..Run::default() }
        }

        fn go(&mut self, seconds: i64, picture: bool, armed: Option<bool>) -> &mut Self {
            for _ in 0..seconds {
                self.now += 1000;
                if self.ends.is_some_and(|at| self.now >= at) {
                    (self.records, self.ends) = (false, None);
                }
                let armed = match self.backpack {
                    Backpack::On(word) => word,
                    Backpack::Off => armed,
                };
                let has_text = !self.analog;
                let seen = Seen { now: self.now, when: self.when, picture: Some(picture), armed, has_text, records: Some(self.records) };
                self.seconds += i64::from(self.records);
                let full = self.full;
                if let Some(on) = self.auto.step(&seen, || !full) {
                    self.asked.push(on);
                    match on {
                        _ if self.deaf => {}
                        false if self.slow > 0 => self.ends = Some(self.now + self.slow * 1000),
                        _ => self.records = on,
                    }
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

    /// HDZero and fpvOS: their text says DISARMED, or nothing
    #[test]
    fn while_armed() {
        let mut r = Run::new(When::Armed);
        assert_eq!(r.go(3, true, None).go(20, true, Some(false)).asked(), [], "on the table, also before the first text");
        assert_eq!(r.go(1, true, None).asked(), [true], "it takes off: not known any more, so at once with video");
        assert_eq!(r.go(300, true, None).asked(), []);
        assert_eq!(r.go(5, true, Some(false)).asked(), [], "a crash and a new start are one recording");
        assert_eq!(r.go(1, true, Some(false)).asked(), [false]);
        // lost in flight
        assert_eq!(r.go(3, true, None).go(8, false, None).asked(), [true, false]);
        assert_eq!(r.go(4, true, None).asked(), []);
        assert_eq!(r.go(1, true, None).asked(), [true], "it is back, and says nothing");
        // no such element in its text
        let mut r = Run::new(When::Armed);
        assert_eq!(r.go(4, true, None).asked(), []);
        assert_eq!(r.go(600, true, None).asked(), [true], "no flight is lost");
    }

    /// Analog without the Backpack: nobody can say it
    #[test]
    fn nobody_says_it() {
        let mut r = Run { analog: true, ..Run::new(When::Armed) };
        assert_eq!(r.go(1, true, None).asked(), [true]);
        assert_eq!(r.go(600, true, None).go(4, false, None).go(60, true, None).asked(), []);
        assert_eq!(r.go(6, false, None).go(1, true, None).asked(), [false, true]);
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
        let gone = Seen { now: r.now, when: r.when, ..Seen::default() };
        assert_eq!(r.auto.step(&gone, || true), None);
        r.records = false;
        assert_eq!(r.go(3, true, None).asked(), [true], "it came back");
    }

    #[test]
    fn nothing_is_known() {
        let mut auto = Auto::default();
        let seen = |now, picture, records| Seen { now, when: When::Video, picture, records, ..Seen::default() };
        assert_eq!(auto.step(&seen(1, Some(true), None), || true), None, "no recorder");
        assert_eq!(auto.step(&seen(2, None, Some(false)), || true), None, "an old word is none");
        assert_eq!(auto.step(&seen(3, Some(true), Some(false)), || true), Some(true));
        assert_eq!(auto.step(&seen(4, None, Some(true)), || true), None);
        assert_eq!(auto.step(&seen(60_000, None, Some(true)), || true), None, "a receiver that hangs");
    }

    #[test]
    fn for_all_or_for_one() {
        let c = Choice { all: When::Armed, ..Choice::default() };
        assert_eq!(Source::ALL.map(|s| c.of(s, Backpack::Off)), [When::Off, When::Armed, When::Armed, When::Armed], "DJI and the others");
        let own = c.with(HDZERO, Some(When::Off));
        assert_eq!((own.of(HDZERO, Backpack::Off), own.with(HDZERO, None)), (When::Off, c));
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
                    c = turn_own(c, source, Key::Right, Backpack::Off);
                    c.own[source as usize].map_or("all", When::said)
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(steps(HDZERO, 4), ["Off", "With video", "While armed", "all"]);
        assert_eq!(steps(ANALOG, 4), ["Off", "With video", "While armed", "all"]);
        assert_eq!(turn_own(Choice::default(), ANALOG, Key::Left, Backpack::Off).own[ANALOG as usize], Some(When::Armed));
        assert_eq!(turn_all(Choice::default(), Key::Left, Backpack::Off).all, When::Armed);
        // over the picture: back at the value of all receivers it has none of its own
        let on = turn_flying(Choice::default(), ANALOG, Key::Right, Backpack::Off);
        assert_eq!((on.of(ANALOG, Backpack::Off), turn_flying(on, ANALOG, Key::Left, Backpack::Off)), (When::Video, Choice::default()));
        assert_eq!(turn_flying(on, ANALOG, Key::Right, Backpack::Off).of(ANALOG, Backpack::Off), When::Armed);
    }

    // ---- with ELRS Backpack ----

    #[test]
    fn two_ways_to_hear_it() {
        use Word::*;
        let heard = |t, c| Backpack::heard(Some(t), Some(c));
        assert_eq!([Backpack::heard(None, None), Backpack::heard(Some(Nothing), None), Backpack::heard(None, Some(Nothing))], [Backpack::Off, SILENT, SILENT]);
        assert_eq!([heard(Disarmed, Nothing), heard(Nothing, Disarmed), heard(Disarmed, Disarmed)], [DISARMED; 3]);
        // one radio lies on the table, the other one flies
        assert_eq!([heard(Disarmed, Armed), heard(Armed, Disarmed), heard(Doubt, Armed)], [ARMED; 3]);
        assert_eq!([heard(Disarmed, Doubt), heard(Doubt, Disarmed), heard(Doubt, Nothing), heard(Nothing, Nothing)], [SILENT; 4]);
    }

    /// The recorder says "on" for some time after the stop, and the next flight begins
    #[test]
    fn armed_again_while_the_recorder_stops() {
        for (slow, again) in [(1, 1), (2, 1), (3, 1), (3, 2), (5, 1), (7, 1), (7, 4), (30, 1)] {
            for word in [ARMED, SILENT] {
                let mut r = Run { slow, ..by_radio(ARMED) };
                r.go(60, true, None).says(DISARMED);
                assert_eq!(r.go(5 + again, true, None).asked(), [true, false], "{slow} {again}");
                assert_eq!(r.says(word).go(slow, true, None).asked(), [true], "{slow} {again} {word:?}");
                assert_eq!(r.go(60, true, None).asked(), []);
                assert!(r.records);
            }
        }
        // the picture comes back just after the stop
        let mut r = Run { slow: 2, ..Run::new(When::Video) };
        r.go(60, true, None).go(6, false, None);
        assert_eq!(r.go(60, true, None).asked(), [true, false, true]);
        // it never stops: the next flight is in the same recording
        let mut r = Run { slow: 100_000, ..by_radio(ARMED) };
        r.go(60, true, None).says(DISARMED).go(6, true, None).says(ARMED);
        assert_eq!(r.go(1200, true, None).asked(), [true, false]);
        assert_eq!((r.records, r.seconds), (true, 1265));
    }

    /// 40 minutes on the table with a short gap every 30 s: what counts is what lies on the card
    #[test]
    fn gaps_on_the_table_record_little() {
        let mut r = by_radio(DISARMED);
        for _ in 0..80 {
            r.go(29, true, None).says(SILENT).go(1, true, None).says(DISARMED);
        }
        assert!(r.seconds <= 80 * 6, "{} of 2400 s", r.seconds);
        assert_eq!(r.go(6, true, None).asked().last(), Some(&false));
        // whether or not one of them was a flight
        let mut r = by_radio(ARMED);
        r.go(60, true, None).says(DISARMED).go(6, true, None).asked();
        let was = r.seconds;
        for _ in 0..80 {
            r.says(SILENT).go(1, true, None).says(DISARMED).go(29, true, None);
        }
        assert!(r.seconds - was <= 80 * 6, "{} of 2400 s", r.seconds - was);
    }

    #[test]
    fn the_time_without_a_word_does_not_count_as_disarmed() {
        let mut r = by_radio(ARMED);
        r.go(60, true, None).says(DISARMED).go(2, true, None).says(SILENT).go(60, true, None).asked();
        assert_eq!(r.says(DISARMED).go(5, true, None).asked(), []);
        assert_eq!(r.go(1, true, None).asked(), [false]);
    }

    /// Our part in the bay: three calls, then silence
    #[test]
    fn silence_after_armed_goes_on() {
        let mut arm = crate::call_arm::CallArm::default();
        let mut r = by_radio(SILENT);
        let mut at = |r: &mut Run, armed: Option<bool>, picture: bool| {
            if let Some(armed) = armed {
                arm.hear(&crate::call::Call { armed, ..crate::call::tests::linked(1, 1, "whoop") }, r.now);
            }
            r.backpack = Backpack::heard(None, Some(arm.word(r.now, DOWN_MS)));
            r.go(1, picture, None).asked()
        };
        at(&mut r, Some(true), false);
        (0..8).for_each(|_| assert_eq!(at(&mut r, Some(false), true), []));
        assert_eq!(at(&mut r, Some(true), true), [true]);
        (0..1200).for_each(|_| assert_eq!((at(&mut r, None, true), r.backpack), (vec![], ARMED)));
        let told: Vec<bool> = (0..8).flat_map(|_| at(&mut r, Some(false), true)).collect();
        assert_eq!(told, [false], "told");
        // and without the word: until the video is gone
        assert_eq!(at(&mut r, Some(true), true), [true]);
        let gone: Vec<bool> = (0..9).flat_map(|_| at(&mut r, None, false)).collect();
        assert_eq!(gone, [false]);
    }

    const SILENT: Backpack = Backpack::On(None);
    const ARMED: Backpack = Backpack::On(Some(true));
    const DISARMED: Backpack = Backpack::On(Some(false));

    fn by_radio(backpack: Backpack) -> Run {
        Run { backpack, analog: true, ..Run::new(When::Armed) }
    }

    impl Run {
        fn says(&mut self, backpack: Backpack) -> &mut Self {
            self.backpack = backpack;
            self
        }
    }

    #[test]
    fn a_disarmed_drone_on_the_table_is_not_recorded() {
        let mut r = by_radio(DISARMED);
        assert_eq!(r.go(1700, true, None).asked(), []);
        assert_eq!(r.says(ARMED).go(1, true, None).asked(), [true], "at once");
        assert_eq!(r.go(300, true, None).says(DISARMED).go(5, true, None).asked(), []);
        assert_eq!(r.go(1, true, None).asked(), [false], "5 s after");
        assert_eq!(r.go(600, true, None).asked(), []);
        assert_eq!(r.says(ARMED).go(1, true, None).asked(), [true], "the next flight");
    }

    #[test]
    fn a_crash_and_a_new_start_are_one_recording() {
        let mut r = by_radio(ARMED);
        r.go(60, true, None).asked();
        for _ in 0..3 {
            r.says(DISARMED).go(4, true, None).says(ARMED).go(4, true, None);
        }
        assert_eq!(r.asked(), []);
    }

    #[test]
    fn no_word_is_with_video() {
        let mut r = by_radio(SILENT);
        assert_eq!(r.go(1, true, None).asked(), [true], "nothing said yet");
        assert_eq!(r.go(60, true, None).go(4, false, None).go(9, true, None).asked(), []);
        assert_eq!(r.go(5, false, None).go(1, false, None).asked(), [false]);
        // the telemetry ends as it is armed: the word gets old
        let mut r = by_radio(DISARMED);
        assert_eq!(r.go(60, true, None).asked(), []);
        assert_eq!(r.says(SILENT).go(1, true, None).asked(), [true]);
        // and begun without a word, it ends with one
        assert_eq!(r.go(60, true, None).asked(), []);
        assert!(r.says(DISARMED).go(9, true, None).asked() == [false]);
    }

    #[test]
    fn the_radio_is_lost_in_flight() {
        let mut r = by_radio(ARMED);
        r.go(60, true, None).asked();
        assert_eq!(r.says(SILENT).go(600, true, None).asked(), [], "it goes on");
        assert_eq!(r.go(4, false, None).go(60, true, None).asked(), []);
        assert_eq!(r.go(6, false, None).asked(), [false], "until the picture is gone");
        // or the Backpack is switched off
        let mut r = by_radio(ARMED);
        r.go(60, true, None).asked();
        r.when = When::Video;
        assert_eq!(r.says(Backpack::Off).go(600, true, None).asked(), []);
    }

    #[test]
    fn a_short_loss_of_the_picture_cuts_no_more_than_with_video() {
        let cuts = |mut r: Run| {
            r.go(60, true, None);
            for lost in [1, 3, 5, 6, 20] {
                r.go(lost, false, None).go(30, true, None);
            }
            r.asked()
        };
        assert_eq!(cuts(by_radio(ARMED)), cuts(Run::new(When::Video)));
    }

    #[test]
    fn by_hand_comes_first_with_the_radio_too() {
        let mut r = by_radio(ARMED);
        r.go(3, true, None).asked();
        r.records = false;
        assert_eq!(r.go(60, true, None).asked(), [], "ended by hand");
        assert_eq!(r.says(DISARMED).go(9, true, None).says(ARMED).go(1, true, None).asked(), [true], "the next flight");
        let mut r = Run { records: true, ..by_radio(DISARMED) };
        assert_eq!(r.go(60, true, None).says(ARMED).go(60, true, None).says(DISARMED).go(60, true, None).asked(), [], "begun by hand");
    }

    /// The choice of a receiver with a text of its own stays as it is
    #[test]
    fn with_video_stays_with_video() {
        let c = Choice { all: When::Video, ..Choice::default() };
        assert_eq!([HDZERO, Source::Fpvos].map(|s| c.of(s, ARMED)), [When::Video; 2]);
    }

    #[test]
    fn with_video_is_while_armed_as_long_as_the_backpack_is_on() {
        for c in [Choice { all: When::Video, ..Choice::default() }, Choice::default().with(ANALOG, Some(When::Video))] {
            assert_eq!([Backpack::Off, SILENT, DISARMED, Backpack::Off].map(|b| c.of(ANALOG, b)), [When::Video, When::Armed, When::Armed, When::Video]);
            assert_eq!(c.of(Source::Dji, ARMED), When::Off);
        }
        assert_eq!(Choice::default().of(ANALOG, ARMED), When::Off);
    }

    #[test]
    fn with_video_by_hand_stays() {
        // on its page: all, Off, With video, While armed
        let mut c = Choice::default();
        let mut seen = vec![];
        for _ in 0..4 {
            c = turn_own(c, ANALOG, Key::Right, DISARMED);
            seen.push((c.own[ANALOG as usize], c.of(ANALOG, DISARMED)));
        }
        assert_eq!(seen[..2], [(Some(When::Off), When::Off), (Some(When::Hand), When::Video)]);
        assert_eq!(seen[2..], [(Some(When::Armed), When::Armed), (None, When::Off)]);
        // from the stored "With video", which acts as armed
        let stored = Choice::default().with(ANALOG, Some(When::Video));
        assert_eq!(turn_own(stored, ANALOG, Key::Left, DISARMED).own[ANALOG as usize], Some(When::Hand));
        // for all, and over the picture
        let all = turn_all(Choice::default(), Key::Right, SILENT);
        assert_eq!((all.all, all.of(ANALOG, ARMED), all.of(HDZERO, ARMED)), (When::Hand, When::Video, When::Video));
        let all = Choice { all: When::Video, ..Choice::default() };
        assert_eq!((turn_all(all, Key::Left, ARMED).all, turn_all(all, Key::Right, ARMED).all), (When::Off, When::Armed));
        let hand = turn_flying(all, ANALOG, Key::Left, ARMED);
        assert_eq!((hand.own[ANALOG as usize], turn_flying(hand, ANALOG, Key::Right, ARMED)), (Some(When::Hand), all));
        // it stays over a start, and a Home from before reads "video"
        let c = hand.with(HDZERO, Some(When::Off));
        let c = Choice { all: When::Hand, ..c };
        assert_eq!(c.text(), "record=video\nrecord.hand=1\nrecord.analog=video\nrecord.analog.hand=1\nrecord.open_ofdm=off\n");
        assert_eq!(c.text().lines().filter_map(|l| l.split_once('=')).fold(Choice::default(), |c, (k, v)| c.read(k, v)), c);
        let odd = Choice::default().read("record.hand", "1").read("record.analog.hand", "1").read("record.x.hand", "1");
        assert_eq!(odd, Choice::default());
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
