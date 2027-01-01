//! "Auto-record" while a receiver runs (home_pages::auto_record): what it says is looked at, and the recorder is asked.

use home_pages::auto_record::{self, Auto, Backpack, Seen, When, DOWN_MS, SURE_MS};
use home_pages::bar_recorder::trouble;
use home_pages::channels::Source;
use home_pages::fleet::{Fleet, Saved};
use home_pages::receive::Doing;
use home_pages::recorder::{card_free, Recorder};
use home_pages::services::BACKPACK;
use home_radio::Phase;
use home_ui::tg;

use crate::App;

const EVERY_MS: i64 = 500;
/// Every receiver says it again every 2 s: an older word is of one that hangs
const OLD_MS: i64 = 5_000;
/// HDZero's own setting: with it there is nothing to begin
const FORMAT: (&str, &str) = ("recording", "Off");

#[derive(Default)]
pub(crate) struct Runs {
    next: i64,
    /// Which receiver, and on which channel. `None`: none runs
    of: Option<(Source, String)>,
    auto: Auto,
    /// Beside the panel's: what is asked here is no press of the user's
    pub(crate) recorder: Recorder,
}

fn said(backpack: Backpack) -> &'static str {
    match backpack {
        Backpack::Off => "off",
        Backpack::On(None) => "without arm state",
        Backpack::On(Some(true)) => "armed",
        Backpack::On(Some(false)) => "disarmed",
    }
}

impl App {
    /// What was switched on in a receiver before Home had it. A choice that is not saved is tried again next time
    pub(crate) fn adopt_auto_record(&mut self) {
        let value = |part: &str, key: &str| Some(self.parts.find(part)?.field(key)?.value.clone());
        let Some((fleet, off)) = auto_record::adopt(&self.fleet, value) else { return };
        match fleet.store(&self.places.fleet()) {
            Ok(saved) => (self.fleet, self.files.own_waits) = (Fleet { is_damaged: false, ..fleet }, saved == Saved::ListOnly),
            Err(why) => return tg::log('W', &format!("Auto-record was not taken over: {why}")),
        }
        for (part, key, off) in off {
            let saved = self.parts.place(part).is_some_and(|i| self.set(i, key, off));
            tg::log('I', &format!("Auto-record of {part} is Home's now{}", if saved { "" } else { ", and still on there" }));
        }
    }

    /// Only a receiver of ours: never DJI's link, no scan and no look for an aircraft
    fn recorded_now(&self) -> Option<(Source, String)> {
        let craft = self.tuned();
        (self.receive.receives() && craft.source != Source::Dji).then(|| (craft.source, craft.channel.clone()))
    }

    /// `down`: a "disarmed" counts for so long
    fn backpack_says(&self, now: i64, down: i64) -> Backpack {
        if !self.core.now.runs(BACKPACK) {
            return Backpack::Off;
        }
        Backpack::heard(self.radio_wishes.telemetry(now, down), self.calls.arm(now, down))
    }

    /// Asked anew, and no word that it goes by is older than a second
    pub(crate) fn is_surely_disarmed(&self, now: i64) -> bool {
        self.backpack_says(now, SURE_MS) == Backpack::On(Some(false))
    }

    /// Whether or not a receiver runs: Settings shows it
    pub(crate) fn look_at_backpack(&mut self) {
        let backpack = self.backpack_says(self.now, DOWN_MS);
        let was = std::mem::replace(&mut self.receive.armed.backpack, backpack);
        if was != backpack {
            tg::log('I', &format!("Auto-record: Backpack {}", said(backpack)));
            self.dirty = true;
        }
        if let Err(why) = self.beside_armed.say(&self.places.root, backpack == Backpack::On(Some(true)), self.now) {
            tg::log('W', &format!("run/radio/beside.armed: {why}"));
        }
    }

    /// Backpack says "armed" now, and did not when it was looked at last. Then all of Home knows it
    pub(crate) fn is_newly_armed(&mut self, now: i64) -> bool {
        const ARMED: Backpack = Backpack::On(Some(true));
        if self.receive.armed.backpack == ARMED || self.backpack_says(now, DOWN_MS) != ARMED {
            return false;
        }
        self.look_at_backpack();
        true
    }

    pub(crate) fn auto_record_tick(&mut self) {
        if self.now < self.auto_record.next {
            return;
        }
        self.auto_record.next = self.now + EVERY_MS;
        self.look_at_backpack();
        let of = self.recorded_now();
        if of != self.auto_record.of {
            let source = |of: &Option<(Source, String)>| of.as_ref().map(|(source, _)| *source);
            let begins = source(&of) != source(&self.auto_record.of);
            if begins {
                self.auto_record.auto = Auto::default();
            } else {
                self.auto_record.auto.moved();
            }
            if begins && of.is_some() {
                // it may have been switched on in the receiver's own menu since
                if let Some(part) = self.receivers_part() {
                    part.look_at_settings();
                }
                self.adopt_auto_record();
            }
            self.auto_record.of = of;
        }
        let Some((source, _)) = &self.auto_record.of else { return };
        let runs = self.receive.doing == Doing::Running && self.phase() == Phase::Up;
        // not while a press of the user's is on its way
        if runs && !self.bar.recorder.waits(self.now) {
            self.auto_record_step(*source);
        }
    }

    fn auto_record_step(&mut self, source: Source) {
        let said = &self.receive.said;
        let fresh = said.at.is_none_or(|at| self.now - at < OLD_MS);
        let none = self.parts.find(&self.engine).and_then(|p| p.field(FORMAT.0)).is_some_and(|f| f.value == FORMAT.1);
        let seen = Seen {
            now: self.now,
            when: if none { When::Off } else { self.fleet.record.of(source, self.receive.armed.backpack) },
            picture: said.picture.filter(|_| fresh),
            armed: self.receive.says_of_drone(self.now).known(),
            has_text: source != Source::Analog,
            records: self.auto_record.recorder.records(&self.engine),
        };
        // the card may be another one by now
        let slot = if seen.records == Some(false) && seen.when != When::Off { self.slot_now() } else { self.recordings.slot };
        let card = &self.places.card;
        let room = || trouble(&slot, card_free(card)).is_empty();
        let Some(on) = self.auto_record.auto.step(&seen, room) else { return };
        tg::log('I', &format!("Auto-record: {} ({})", if on { "start" } else { "stop" }, seen.when.said()));
        if let Err(why) = self.auto_record.recorder.ask(&self.engine, on, self.now) {
            tg::log('W', &format!("Auto-record: the recorder cannot be asked: {why}"));
        }
    }
}
