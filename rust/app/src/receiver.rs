//! The receiver: every turn of it goes through here, and what it wants of the rest of Home is done after it.

use std::time::{SystemTime, UNIX_EPOCH};

use home_disk::Radio;
use home_pages::channels::{part_of, Source};
use home_pages::fleet::Craft;
use home_pages::home::{Ground, Place, Wish};
use home_pages::link::Stands;
use home_pages::parts::{Entry, Part, Press};
use home_pages::receive::{engine_for, Around, Doing, Receive, Turn};
use home_pages::receivers::refusal;
use home_pages::search::{Busy, Search};
use home_radio::Phase;
use home_ui::{child, tg};

use crate::{App, NOT_SAVED};

pub(crate) const NO_SWITCH: &str = "Receiver switch failed: storage error";
/// fpvOS pairs on this one only
const PAIR_CHANNEL: &str = "CH 15";
/// Home goes away by itself when the aircraft is armed. Opened again in flight it stays until Back
pub(crate) const CLOSES_WHEN_ARMED: bool = true;

/// Seconds of the clock
pub(crate) fn wall() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl App {
    /// What `then` answers, and what is wanted. None: there is no switch
    pub(crate) fn turn<T>(&mut self, then: impl FnOnce(&mut Receive, &mut Search, &mut Turn, Busy) -> T) -> Option<(T, Vec<Wish>)> {
        let busy = Busy { screen: self.program.is_some() || self.cover.away, wall: wall() };
        let Self { radio, receive, search, fleet, parts, brought, .. } = self;
        let radio = radio.as_mut()?;
        let installed = |engine: &str| parts.installed(engine);
        let engine = |source: Source| engine_for(fleet, &installed, source);
        let refusal = |engine: &str, source: Source, label: &str| refusal(brought, engine, source, label);
        let around = Around {
            now: self.now,
            place: self.place,
            fleet,
            engine: &engine,
            installed: &installed,
            refusal: &refusal,
            lives: &child::is_there,
            up: &|| Some(tg::since_power_on()),
        };
        let mut t = Turn::new(around, radio);
        let said = then(receive, search, &mut t, busy);
        let wishes = t.wishes;
        if wishes.iter().any(|wish| matches!(wish, Wish::ShowPicture)) {
            search.put_away();
        }
        // what ran last stays: Home brings that one back
        if let Some(target) = radio.switch().target() {
            radio.source(target.rx).clone_into(&mut self.engine);
        }
        Some((said, wishes))
    }

    pub(crate) fn act<T>(&mut self, then: impl FnOnce(&mut Receive, &mut Search, &mut Turn, Busy) -> T) -> Option<T> {
        let (said, wishes) = self.turn(then)?;
        self.grant_all(wishes);
        Some(said)
    }

    // ---- what there is ----

    pub(crate) fn is_running(&self) -> bool {
        self.receive.doing == Doing::Running
    }

    fn listens(&self) -> bool {
        matches!(self.receive.doing, Doing::Scanning | Doing::Looking)
    }

    /// Something of ours has the radio, gets it or gives it back: somebody has to watch over it
    pub(crate) fn is_busy(&self) -> bool {
        self.receive.receives() || self.receive.still_ends() || self.receive.stops_for_dji() || self.listens()
    }

    pub(crate) fn phase(&self) -> Phase {
        self.radio.as_ref().map_or(Phase::Off, |r| r.switch().phase())
    }

    /// The switch is on its way somewhere, or a receiver is up
    pub(crate) fn has_radio(&self) -> bool {
        self.is_busy() || !matches!(self.phase(), Phase::Off | Phase::Failed)
    }

    /// Something says so
    pub(crate) fn says_armed(&self) -> bool {
        self.radio.as_ref().is_some_and(Radio::says_armed)
    }

    /// What stands against taking the radio from DJI, read this moment
    pub(crate) fn stands(&mut self) -> Stands {
        let nobody_knows = Stands { why: Ground::Unknown, losses: None };
        self.turn(|r, _, t, _| r.stands(t)).map_or(nobody_knows, |(stands, _)| stands)
    }

    pub(crate) fn ground_now(&mut self) -> Ground {
        self.stands().why
    }

    /// The part that is the receiver
    pub(crate) fn receivers_part(&mut self) -> Option<&mut Part> {
        let i = self.parts.place(part_of(&self.engine))?;
        self.parts.list.get_mut(i)
    }

    /// Of its package: whatever the channel, it cannot be used
    pub(crate) fn fault(&self, source: Source) -> Option<String> {
        let engine = engine_for(&self.fleet, &|engine| self.parts.installed(engine), source)?;
        refusal(&self.brought, engine, source, source.about().usual)
    }

    // ---- what is done ----

    pub(crate) fn start(&mut self, craft: Craft) {
        if self.act(|r, _, t, _| r.start(t, craft)).is_none() {
            self.say(NO_SWITCH);
        }
        self.pair &= matches!(self.place, Place::Starting | Place::Ground | Place::Live);
    }

    /// Whether it is on its way
    pub(crate) fn stop(&mut self) -> bool {
        self.act(|r, _, t, _| r.stop(t)).unwrap_or(false)
    }

    pub(crate) fn flight_back(&mut self) -> bool {
        self.act(|r, _, t, _| r.flight_back(t)).unwrap_or(false)
    }

    pub(crate) fn receiver_tick(&mut self) {
        self.act(|r, s, t, busy| {
            r.tick(t);
            s.tick(r, t, busy);
        });
        self.pair &= matches!(self.place, Place::Live | Place::Bar | Place::Hold | Place::Starting | Place::Failed | Place::Ground);
        if self.act(|r, _, t, _| r.flight_tick(t, CLOSES_WHEN_ARMED)) == Some(true) {
            tg::log('I', "an aircraft is armed: out of its way");
        }
        self.act(|r, _, t, _| {
            r.stop_ask_tick(t);
            r.dji_ask_tick(t);
        });
    }

    // ---- pairing: an air unit answers only to its button, so it ends with a line on the picture that says to press it ----

    /// Starts fpvOS and lets it pair
    pub(crate) fn pair(&mut self) {
        if self.says_armed() {
            self.say("Not available: drone armed");
            return self.go(Place::Home, 0);
        }
        self.pair = true;
        self.start(Craft { source: Source::Fpvos, channel: PAIR_CHANNEL.into(), ..Craft::default() });
    }

    /// The screen is free for its page now
    pub(crate) fn pair_step(&mut self) {
        let on = &self.receive.running;
        let runs = self.is_running() && on.source == Source::Fpvos && on.channel == PAIR_CHANNEL;
        if !std::mem::take(&mut self.pair) || !runs || self.says_armed() {
            return;
        }
        let mut ask = Entry { id: "fpvos --pair".into(), kind: Press::App, ..Entry::default() };
        if let Err(why) = ask.press(self.now) {
            tg::log('E', &format!("cannot ask for {}: {why}", ask.id));
            self.say(NOT_SAVED);
            self.go(Place::Home, 0);
        }
    }
}
