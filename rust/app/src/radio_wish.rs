//! What a drone's radio wants through the service ELRS Backpack: another channel, a recording. The rules
//! (os/plugins/BACKPACK.md): DJI's radio is never taken; at once only for the receiver that runs, when the service says so; armed never;
//! everything else is a question over the picture, with No first.

use std::path::PathBuf;

use home_pages::ask_bar;
use home_pages::auto_record::Word;
use home_pages::bar_recorder::trouble;
use home_pages::channels::Source;
use home_pages::fleet::Craft;
use home_pages::home::{Place, Wish};
use home_pages::kit::TEXT;
use home_pages::radio_wish::{self, channel_at, Want, What, Wishes};
use home_pages::receive::Doing;
use home_pages::recorder::card_free;
use home_pages::start_on;
use home_radio::Phase;
use home_ui::{child, tg, Canvas, Key};

use crate::{App, Places};

const EVERY_MS: i64 = 200;
const ANSWER_MS: i64 = 20_000;
/// A press in the first moment was meant for what was there before
const KEYS_MS: i64 = 800;
/// While the user is on another page
const WAITS_MS: i64 = 10_000;
/// HDZero's own setting, as in auto_record.rs
const FORMAT: (&str, &str) = ("recording", "Off");

#[derive(Clone, Debug)]
struct Question {
    since: i64,
    from: Place,
    to: Craft,
    mhz: i32,
    /// None runs: Analog is started for it, or the one that scans
    starts: bool,
}

pub(crate) struct RadioWishes {
    next: i64,
    folder: PathBuf,
    boot: String,
    channel: Wishes,
    record: Wishes,
    /// It waits until the user is back on the picture or the first page
    waiting: Option<(Question, i64)>,
    question: Option<Question>,
}

impl RadioWishes {
    pub(crate) fn new(places: &Places) -> Self {
        let boot = std::fs::read_to_string(&places.boot).unwrap_or_default();
        let (folder, boot) = (places.root.join("run/radio"), boot.trim().to_owned());
        let new = |what| Wishes::new(what, folder.clone(), &boot);
        let (channel, record) = (new(What::Channel), new(What::Record));
        Self { next: 0, folder, boot, channel, record, waiting: None, question: None }
    }

    /// Armed or not, by the flight controller
    pub(crate) fn telemetry(&self, now: i64, down: i64) -> Option<Word> {
        radio_wish::telemetry(&self.folder, &self.boot, now, &child::is_there, down)
    }
}

/// What to do with a channel
enum Then {
    No(String),
    Tune(Craft),
    /// Out of a scan
    Start(Craft),
    Ask(Question),
}

impl App {
    pub(crate) fn radio_wish_tick(&mut self) {
        if self.now < self.radio_wishes.next {
            return;
        }
        self.radio_wishes.next = self.now + EVERY_MS;
        if let Some(Want::Channel { mhz, name, receiver, ask }) = self.radio_wishes.channel.next(&child::is_there) {
            // a newer one takes the place of an open question
            self.close_question();
            self.radio_wishes.waiting = None;
            match self.channel_wanted(mhz, &name, &receiver, ask) {
                Then::No(why) => self.channel_said(&why),
                Then::Tune(to) => self.tune_for_radio(to),
                Then::Start(to) => self.start_for_radio(to),
                Then::Ask(question) => self.radio_wishes.waiting = Some((question, self.now + WAITS_MS)),
            }
        }
        if let Some(Want::Record(on)) = self.radio_wishes.record.next(&child::is_there) {
            let said = self.record_wanted(on);
            if let Err(why) = self.radio_wishes.record.say(&said) {
                tg::log('W', &format!("no answer to the radio: {why}"));
            }
        }
        self.question_tick();
    }

    fn channel_said(&mut self, what: &str) {
        tg::log('I', &format!("channel from the radio: {what}"));
        if let Err(why) = self.radio_wishes.channel.say(what) {
            tg::log('W', &format!("no answer to the radio: {why}"));
        }
    }

    /// Read this moment: the word may have come together with the wish. Not known is no "armed" (armed.rs)
    fn is_surely_armed(&mut self) -> bool {
        self.look_at_backpack();
        self.is_any_armed()
    }

    fn channel_wanted(&mut self, mhz: i32, name: &str, receiver: &str, ask: bool) -> Then {
        if self.is_surely_armed() {
            return Then::No("Drone armed".into());
        }
        let shown = if name.is_empty() { format!("{mhz} MHz") } else { name.into() };
        let question = |to, starts| Then::Ask(Question { since: 0, from: Place::Home, to, mhz, starts });
        if let Some(source) = self.scanned() {
            if self.receive.lost_one() {
                return Then::No("DJI drone lost".into());
            }
            let name_of = source.about();
            let Some(label) = channel_at(source, mhz, name) else { return Then::No(format!("{}: no channel {shown}", name_of.name)) };
            let to = Craft { source, channel: label.into(), ..Craft::default() };
            return if !ask && receiver == name_of.id { Then::Start(to) } else { question(to, true) };
        }
        if !self.receive.receives() {
            if let Some(why) = self.why_none_starts() {
                return Then::No(why.into());
            }
            let analog = Craft { source: Source::Analog, ..Craft::default() };
            let Some(label) = channel_at(Source::Analog, mhz, name) else { return Then::No(format!("{}: no channel {shown}", analog.receiver())) };
            return question(Craft { channel: label.into(), ..analog }, true);
        }
        if !self.runs_in_order() {
            return Then::No("Receiver busy".into());
        }
        if self.receive.lost_one() {
            return Then::No("DJI drone lost".into());
        }
        let running = self.receive.running.clone();
        let Some(label) = channel_at(running.source, mhz, name) else {
            return Then::No(format!("{}: no channel {shown}", running.receiver()));
        };
        if running.source.mhz(&running.channel) == Some(mhz) {
            return Then::No(format!("{} already set", running.channel));
        }
        let at_once = !ask && receiver == self.engine;
        let to = Craft { channel: label.into(), ..running };
        if at_once {
            Then::Tune(to)
        } else {
            question(to, false)
        }
    }

    /// The receiver whose channels are open with a scan: the radio's channel is as good as a choice there
    fn scanned(&self) -> Option<Source> {
        let scans = self.receive.doing == Doing::Scanning && matches!(self.place, Place::Channel | Place::VtxAsk) && self.craft.is_none();
        Some(self.receiver).filter(|source| scans && start_on::is_for(*source))
    }

    fn start_for_radio(&mut self, to: Craft) {
        self.channel_said(&format!("{} {} starting", to.receiver(), to.channel));
        self.grant(Wish::Start(to));
    }

    /// For what takes the radio from DJI. The start asks again by its own rules
    fn why_none_starts(&mut self) -> Option<&'static str> {
        if self.has_radio() {
            return Some("Receiver busy");
        }
        let is_free = self.turn(|r, _, t, _| r.surely_nobody(t)).is_some_and(|(is_free, _)| is_free);
        (!is_free).then_some("DJI drone connected or unknown")
    }

    fn runs_in_order(&self) -> bool {
        self.receive.doing == Doing::Running && self.phase() == Phase::Up
    }

    fn tune_for_radio(&mut self, to: Craft) {
        let (label, was) = (to.channel.clone(), self.receive.running.channel.clone());
        self.grant(Wish::Tune(to));
        if matches!(self.receive.doing, Doing::Starting { .. }) {
            self.bar.say(format!("{label} from radio, was {was}"));
            self.dirty = true;
            self.channel_said(&format!("{label} set, was {was}"));
        } else {
            self.channel_said(&format!("{label} not set"));
        }
    }

    fn record_wanted(&mut self, on: bool) -> String {
        if !self.receive.receives() || !self.runs_in_order() {
            return "No receiver for recording".into();
        }
        let none = self.parts.find(&self.engine).and_then(|p| p.field(FORMAT.0)).is_some_and(|f| f.value == FORMAT.1);
        match self.auto_record.recorder.records(&self.engine) {
            _ if none => return "Recording format: Off".into(),
            None => return "Recorder not available".into(),
            Some(is) if is == on => return if on { "Recording" } else { "Recording stopped" }.into(),
            Some(_) => {}
        }
        let slot = self.slot_now();
        let why = if on { trouble(&slot, card_free(&self.places.card)) } else { String::new() };
        if !why.is_empty() {
            return why;
        }
        // as a press in the panel: Auto-record leaves it alone
        match self.bar.recorder.ask(&self.engine, on, self.now) {
            Ok(()) => if on { "Recording started" } else { "Recording stopped" }.into(),
            Err(why) => {
                tg::log('W', &format!("recording from the radio: {why}"));
                "Storage error".into()
            }
        }
    }

    // ---- the question ----

    /// It lies over the picture or the first page, never over a page that is being used
    fn may_ask(&self) -> bool {
        let is_seen = self.program.is_none() && !self.cover.away && self.cover.over.is_none();
        let fits = matches!(self.place, Place::Live | Place::Bar | Place::Home) || self.place == Place::Channel && self.scanned().is_some();
        is_seen && fits && !self.is_covered_page() && !self.press_waits()
    }

    fn question_tick(&mut self) {
        if let Some((question, until)) = self.radio_wishes.waiting.take() {
            if self.may_ask() && self.still_fits(&question) {
                let from = if matches!(self.place, Place::Home | Place::Channel) { self.place } else { Place::Live };
                self.channel_said(&format!("{}: question on goggles", question.to.channel));
                self.radio_wishes.question = Some(Question { since: self.now, from, ..question });
                self.go(Place::VtxAsk, 0);
            } else if self.now < until && self.still_fits(&question) {
                self.radio_wishes.waiting = Some((question, until));
            } else {
                self.channel_said(&format!("{} not set", question.to.channel));
            }
            return;
        }
        let fits = self.radio_wishes.question.clone().is_some_and(|q| self.now - q.since < ANSWER_MS && self.still_fits(&q));
        if self.place == Place::VtxAsk && !fits || self.place != Place::VtxAsk && self.radio_wishes.question.is_some() {
            self.answer_no();
        }
    }

    /// Looked at again until the press
    fn still_fits(&mut self, q: &Question) -> bool {
        if self.is_surely_armed() {
            false
        } else if let Some(source) = self.scanned() {
            q.starts && source == q.to.source && !self.receive.lost_one()
        } else if q.starts {
            !self.receive.receives() && self.why_none_starts().is_none()
        } else {
            self.receive.receives() && self.runs_in_order() && self.receive.running.source == q.to.source && !self.receive.lost_one()
        }
    }

    /// Back to where the user was
    fn close_question(&mut self) -> Option<Question> {
        let question = self.radio_wishes.question.take();
        if self.place == Place::VtxAsk {
            let from = question.as_ref().map_or(Place::Home, |q| q.from);
            let gone = from == Place::Live && !self.receive.receives();
            self.go(if gone { Place::Home } else { from }, if from == Place::Channel { -1 } else { 0 });
        }
        question
    }

    fn answer_no(&mut self) {
        if let Some(question) = self.close_question() {
            self.channel_said(&format!("{} not set", question.to.channel));
        }
    }

    fn answer_yes(&mut self) {
        let Some(question) = self.radio_wishes.question.clone() else { return self.answer_no() };
        if !self.still_fits(&question) {
            return self.answer_no();
        }
        self.close_question();
        if question.starts {
            self.start_for_radio(question.to);
        } else {
            self.tune_for_radio(question.to);
        }
    }

    pub(crate) fn vtx_ask_key(&mut self, key: Key) {
        if self.radio_wishes.question.as_ref().is_some_and(|q| self.now - q.since < KEYS_MS) {
            return;
        }
        match key {
            Key::Left => self.sel = 0,
            Key::Right => self.sel = 1,
            Key::Ok if self.sel == 1 => self.answer_yes(),
            Key::Ok | Key::Back => self.answer_no(),
            _ => {}
        }
    }

    pub(crate) fn vtx_ask_draw(&self, c: &mut impl Canvas) {
        let Some(q) = &self.radio_wishes.question else { return };
        let title = format!("{} ({} MHz) from radio?", q.to.channel, q.mhz);
        let name = q.to.receiver();
        let (sub, yes) = if q.starts {
            (format!("{name} start. Drone on the ground only"), "Start")
        } else {
            (format!("{name}, now {}. Drone on the ground only", self.receive.running.channel), "Change")
        };
        ask_bar::draw(c, &title, TEXT, &sub, ["Cancel", yes], self.sel);
    }
}
