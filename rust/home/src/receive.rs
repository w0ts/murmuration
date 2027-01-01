//! Starting, stopping and watching the one receiver that may have the radio. What Home does with it is one of the states of
//! [`Doing`]; who has the radio is the switch's (home-radio), and every request goes through it.

mod crash;
mod dji_ask;
mod dji_off;
mod flight;
mod full;
mod ground;
mod guard;
mod scan;
mod stop;

use std::fs;
use std::path::PathBuf;

use home_disk::{Radio, PLACES};
use home_radio::{Because, Channel, Failure, Look, Next, Phase, Rx, Stop, StopAnyway, StopArmed, Target};

use crate::armed::Armed;
use crate::channels::Source;
use crate::drone_file::{self, Run};
use crate::fault::Fault;
use crate::fleet::{Craft, Fleet};
use crate::fpvos::Asks;
use crate::home::{Ground, Place, Wish};
use crate::levels::{Levels, Pulse};
use crate::link::{DjiLink, Said, Stands};
use crate::notes::{read, store};

/// A receiver that says nothing about its picture is taken as started then
const WORD_MS: i64 = 30_000;
/// It says that it is up, and does not take the screen: so long the page that says "Starting" stays over DJI's
pub(crate) const SCREEN_MS: i64 = 8_000;
/// After a choice here, what the receiver says may still be about the channel before
const OWN_CHOICE_MS: i64 = 3_000;
const SAID_EVERY_MS: i64 = 1_000;
const OWES_EVERY_MS: i64 = 5_000;
/// A change of the channel takes less, with the radio loaded anew for it
const STAYS_MS: i64 = 10_000;

const NOT_WRITTEN: &str = "Storage error";
const NOT_SAVED: &str = "Not saved: storage error";

/// What the page that starts, or the one that did not start, is about
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Crash {
    /// A start of the user's
    #[default]
    No,
    /// It is being brought back
    Back,
    /// It ended again soon after
    Again,
}

/// One at a time
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Doing {
    #[default]
    Idle,
    /// `quiet`: behind the page that the user is on, or behind the picture
    Starting { quiet: bool },
    /// Also DJI's own link, once it was chosen
    Running,
    /// It listens on all channels, for the page of the channels
    Scanning,
    /// It listens for a paired aircraft
    Looking,
    /// The user stopped it; it is not off yet
    Stopping,
}

/// What the question on the screen is about
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum About {
    /// The radio is taken from DJI's link for `wanted`
    #[default]
    Start,
    /// Or for a scan of this one
    Scan(Source),
    /// Or for a look for a paired aircraft
    Look,
    /// DJI's link ends, and nothing takes its place
    EndLink,
    /// Nothing is taken: the front camera waits for the answer
    Camera,
    /// Or Settings over DJI's picture, or this section of it
    Settings(Option<(Place, usize)>),
    /// It cannot be read whether an aircraft is armed
    Stop(StopAnyway),
}

/// The question before the radio is taken or given back
#[derive(Clone, Copy, Debug, Default)]
pub struct Asking {
    pub asked: Stands,
    pub about: About,
    from: Place,
    /// The loss that they answered for, or that followed from it; 0: none
    answered: i32,
    /// Or an old word of DJI's user interface, by its time
    unsure: Option<i64>,
    /// What runs now was answered for: up to this loss. 0: not
    good_for: i32,
}

/// What Home knows besides the receiver
pub struct Around<'a> {
    pub now: i64,
    /// A picture of ours has the screen, and DJI's own is not seen any more
    pub screen: &'a dyn Fn() -> bool,
    pub place: Place,
    pub fleet: &'a Fleet,
    /// The program that receives it; None: not installed
    pub engine: &'a dyn Fn(Source) -> Option<&'static str>,
    pub installed: &'a dyn Fn(&str) -> bool,
    /// Why this one cannot be started on this channel
    pub refusal: &'a dyn Fn(&str, Source, &str) -> Option<String>,
    /// That process lives
    pub lives: &'a dyn Fn(i32) -> bool,
    /// ms since power-on, also those asleep; None: it cannot be read. For how old a word is
    pub up: &'a dyn Fn() -> Option<i64>,
    /// What the drone that is on then keeps for itself, for a start of this one. `None`: nothing
    pub keeps: &'a dyn Fn(&Craft) -> Option<drone_file::Said>,
}

/// One turn: what there is, the switch, and what is wanted of the rest of Home
pub struct Turn<'a> {
    pub a: Around<'a>,
    pub radio: &'a mut Radio,
    pub wishes: Vec<Wish>,
    /// With what `Wish::Keep` has changed already
    pub fleet: Fleet,
}

impl<'a> Turn<'a> {
    pub fn new(a: Around<'a>, radio: &'a mut Radio) -> Self {
        let fleet = a.fleet.clone();
        Self { a, radio, wishes: Vec::new(), fleet }
    }

    pub fn go(&mut self, place: Place, sel: i32) {
        self.a.place = place;
        self.wishes.push(Wish::Go(place, sel));
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.wishes.push(Wish::Say(text.into()));
    }

    /// Of the list, what is not saved
    pub fn remember(&mut self, fleet: Fleet) {
        if self.fleet != fleet {
            self.fleet = fleet.clone();
            self.wishes.push(Wish::Remember(Box::new(fleet)));
        }
    }

    pub fn dirty(&mut self) {
        self.wishes.push(Wish::Redraw);
    }

    pub fn keep(&mut self, fleet: Fleet) {
        self.fleet = fleet.clone();
        self.wishes.push(Wish::Keep(Box::new(fleet)));
    }

    /// The receiver's picture is what the user looks at, with our bar or without
    fn on_picture(&self) -> bool {
        matches!(self.a.place, Place::Live | Place::Bar | Place::Hold)
    }

    pub fn phase(&self) -> Phase {
        self.radio.switch().phase()
    }

    /// Nothing of ours has the radio, nor gets it
    pub(crate) fn is_djis(&self) -> bool {
        matches!(self.phase(), Phase::Off | Phase::Failed)
    }
}

const FULL: &str = "Storage is full";

/// Why nothing was asked for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum No {
    Armed,
    /// Nobody can tell
    ArmedUnknown,
    /// A receiver that Home does not know
    Unknown,
    NotWritten,
    /// It could not be ended again
    Full,
}

#[derive(Default)]
pub struct Receive {
    root: PathBuf,
    pub doing: Doing,
    /// How often a receiver was asked for
    pub starts: u32,
    /// What the user stopped has not let go of the radio yet, also when DJI's picture was chosen meanwhile
    ends: bool,
    /// What starts, or did not
    pub wanted: Craft,
    /// What has the radio, or had it last
    pub running: Craft,
    /// Its program
    pub engine: String,
    /// What it says about its picture
    pub said: Said,
    said_at: i64,
    /// When it last had a picture or a signal. None: not since it was started
    picture_at: Option<i64>,
    /// Whether the drone on it is armed
    pub armed: Armed,
    pub dji: DjiLink,
    /// When tg-listen last had the radio (all_drones.rs). It asked DJI's radio before it took it
    pub listened: Option<i64>,
    /// "Ignore" ends DJI's link
    pub link_end: dji_off::LinkEnd,
    pub asking: Asking,
    dji_asks: dji_ask::DjiAsks,
    /// The next stop is one that the user wants although an aircraft is armed
    told: Option<StopArmed>,
    /// Who holds Back is a browser that is logged in: "Stop Analog?" is asked, and the Yes counts, also with a drone armed (stop.rs)
    pub page_asks: bool,
    /// When "Stop Analog?" came, or the last press on it
    pub stop_asked_at: i64,
    /// Chosen on Home while "Stop Analog?" is open about it: the Yes goes on with that
    stop_then: Option<Wish>,
    resume: Option<crash::Resume>,
    /// A receiver ended by itself (crash.rs, goes_on)
    fell: bool,
    guard: guard::Guard,
    pub crash: Crash,
    /// When it was last brought back. None: not since the user started it
    revived_at: Option<i64>,
    /// The page "did not start" waits until the user has left the one they are on
    ask: bool,
    began: i64,
    /// It is up, and does not have the screen yet, since then
    up_at: Option<i64>,
    /// One was on DJI's link when it began, and still is: the user was asked about that one
    asked_link: bool,
    /// The seconds on the screen
    pub shown_s: i64,
    chosen_at: i64,
    fault: Fault,
    pub levels: Levels,
    /// Whose channels are on the page
    scans_for: Source,
    pulse: Pulse,
    /// Why there is no scan
    pub note: String,
    /// The picture that was left for a scan: Back brings it again
    pub back: Option<Craft>,
    was_armed: flight::Was,
    /// flight_quiet()
    quiet_until: i64,
    fpvos: Asks,
    /// When the user was told last that the stop is not written yet
    owed_at: Option<i64>,
    refusal_said: bool,
}

fn starting(quiet: bool) -> Doing {
    Doing::Starting { quiet }
}

/// fpvOS cannot scan: Analog listens for it, on the same frequencies
fn scans_by(source: Source) -> Source {
    if source == Source::Fpvos {
        Source::Analog
    } else {
        source
    }
}

pub fn can_scan(a: &Around, source: Source) -> bool {
    (a.installed)(scans_by(source).about().id)
}

fn rx(engine: &str) -> Option<Rx> {
    PLACES.iter().position(|p| p.source == engine).map(Rx)
}

fn armed_or_unknown(look: &Look) -> No {
    if look.armed().is_some() {
        No::Armed
    } else {
        No::ArmedUnknown
    }
}

/// Behind a colon
pub(crate) fn lower(text: &str) -> String {
    let (first, rest) = text.split_at(1);
    first.to_ascii_lowercase() + rest
}

impl Receive {
    pub fn new(root: PathBuf) -> Self {
        Self { fpvos: Asks::new(root.clone()), root, ..Self::default() }
    }

    /// A receiver of ours has the radio, or is being brought back
    pub fn receives(&self) -> bool {
        match self.doing {
            Doing::Starting { quiet } => quiet,
            Doing::Running => self.running.source != Source::Dji,
            _ => false,
        }
    }

    pub fn runs(&self, craft: &Craft) -> bool {
        self.doing == Doing::Running && self.running.is_same(craft)
    }

    pub fn still_ends(&self) -> bool {
        self.ends
    }

    pub fn waits_to_ask(&self) -> bool {
        self.ask
    }

    pub fn is_quiet(&self) -> bool {
        self.doing == starting(true)
    }

    /// For the screen; empty when a crash left no word
    pub fn failed_why(&self, radio: &Radio) -> String {
        let switch = radio.switch();
        let said = switch.failure().map(Failure::text).or(switch.ended().and_then(|e| e.reason.as_deref()));
        match said {
            _ if !self.fault.text.is_empty() => self.fault.text.clone(),
            Some(why) => why.into(),
            None if self.crash != Crash::No => String::new(),
            None => "Stopped during start".into(),
        }
    }

    // ---- what goes to the switch ----

    pub fn ask_for(&self, t: &mut Turn, engine: &str, channel: &str, mhz: i32, because: Because) -> Result<(), No> {
        if !full::can_be_ended(&self.root) {
            return Err(No::Full);
        }
        let link = self.link(t);
        let look = t.radio.look(link, t.a.now);
        if look.not_armed().is_none() {
            return Err(armed_or_unknown(&look));
        }
        let (Some(rx), Some(channel)) = (rx(engine), Channel::new(channel, mhz)) else { return Err(No::Unknown) };
        let was = self.tell_of_drone(t, engine, &channel);
        let next = Next::new(Target { rx, channel }, because, link);
        let chosen = t.radio.choose(next, &look).ok_or_else(|| armed_or_unknown(&look)).and_then(|done| done.map_err(|_| No::NotWritten));
        if chosen.is_err() {
            // what runs still reads it
            let again = was.map_or_else(|| drone_file::clear(&self.root), |text| store(&drone_file::path(&self.root), &text));
            again.unwrap_or_else(|why| t.wishes.push(Wish::Warn(format!("run/radio/drone: {why}"))));
        }
        chosen
    }

    /// Before each request: what the drone that is on keeps for itself, or no file at all. Answers with the file as it was
    fn tell_of_drone(&self, t: &mut Turn, engine: &str, channel: &Channel) -> Option<String> {
        let was = read(&drone_file::path(&self.root), drone_file::FILE);
        let is_for_drone = !channel.is_probe() && !channel.is_scan();
        let said = is_for_drone.then_some(&self.wanted).and_then(|craft| (t.a.keeps)(craft));
        let run = Run { boot: t.radio.boot(), engine, channel: channel.name() };
        let done = said.map(|said| drone_file::store(&self.root, self.wanted.source, run, &said)).transpose();
        // not written: the common values, and not those of the drone before
        let gone = if matches!(done, Ok(Some(()))) { Ok(()) } else { drone_file::clear(&self.root) };
        if let Err(why) = done.and(gone) {
            t.wishes.push(Wish::Warn(format!("run/radio/drone: {why}")));
        }
        was
    }

    pub fn ask_for_dji(&self, t: &mut Turn) -> Result<(), No> {
        let look = t.radio.look(self.link(t), t.a.now);
        let stop = match self.told {
            Some(told) => Stop::armed(told, &look),
            None => Stop::of(&look),
        };
        let written = match stop {
            Some(stop) => t.radio.stop(stop, t.a.now),
            None => t.radio.stop_listening(t.a.now).ok_or_else(|| armed_or_unknown(&look))?,
        };
        written.map_err(|_| No::NotWritten)
    }

    // ---- a start ----

    fn begin(&mut self, t: &mut Turn, craft: Craft, engine: &str, quiet: bool, because: Because) -> Result<(), No> {
        t.wishes.push(Wish::Quiet);
        (self.ask, self.resume, self.back) = (false, None, None);
        // back after a crash: the same flight
        self.picture_at = self.picture_at.filter(|_| because == Because::BackAfterCrash);
        self.wanted = craft.clone();
        self.begins_now(t);
        self.fault = Fault::begin(&self.root, engine);
        if craft.source == Source::Dji {
            self.ask_for_dji(t)?;
        } else {
            self.ask_for(t, engine, &craft.channel, craft.source.mhz(&craft.channel).unwrap_or(0), because)?;
        }
        self.guard_leaves(craft.source == Source::Dji);
        self.ends = false;
        self.starts = self.starts.wrapping_add(u32::from(craft.source != Source::Dji));
        self.engine = engine.into();
        self.begun(t, quiet);
        Ok(())
    }

    fn begins_now(&mut self, t: &mut Turn) {
        (self.began, self.shown_s, self.up_at) = (t.a.now, 0, None);
        self.dji_tick(t); // of this moment: without a start it is read once a second
        self.asked_link = self.dji.linked == Some(true);
    }

    /// `wanted` was asked for
    fn begun(&mut self, t: &mut Turn, quiet: bool) {
        if self.wanted.source != Source::Dji {
            // what it says from now on is about this start
            let _ = fs::remove_file(self.file("status"));
        }
        self.said = Said::default();
        self.doing = starting(quiet);
        if !quiet {
            t.go(Place::Starting, 0);
        }
    }

    /// Its package has a fault, or has lost the channel
    fn refused(&self, t: &Turn, craft: &Craft) -> Option<String> {
        let engine = (t.a.engine)(craft.source).filter(|_| craft.source != Source::Dji)?;
        (t.a.refusal)(engine, craft.source, &craft.channel)
    }

    /// What stands against taking the radio now is known, or was asked
    fn because(&self, t: &Turn) -> Because {
        if t.is_djis() {
            Because::DjiFree
        } else {
            Because::ReceiverHadIt
        }
    }

    pub fn start(&mut self, t: &mut Turn, craft: Craft) {
        if let Some(why) = self.refused(t, &craft) {
            t.go(Place::Home, 0);
            t.say(why);
            return;
        }
        t.wishes.push(Wish::Quiet);
        if self.runs(&craft) {
            t.go(Place::Live, 0);
            return;
        }
        self.resume = None;
        self.wanted = craft.clone();
        if craft.source == Source::Dji && self.flight_chosen(t) {
            // it has the radio: nothing is switched
            self.is_running(t, craft);
            return;
        }
        let takes = craft.source != Source::Dji && (t.a.engine)(craft.source).is_some();
        if !takes || !self.asks_first(t, About::Start) {
            let because = self.because(t);
            self.start_now(t, craft, because);
        }
    }

    /// Whether it began
    fn start_now(&mut self, t: &mut Turn, craft: Craft, because: Because) -> bool {
        self.revived_at = None;
        self.crash = Crash::No;
        let Some(engine) = (t.a.engine)(craft.source) else {
            self.resume = None;
            t.go(Place::Home, 0);
            t.say(format!("{} not supported", craft.receiver()));
            return false;
        };
        let dji = craft.source == Source::Dji;
        let Err(no) = self.begin(t, craft, engine, false, because) else { return true };
        t.say(match no {
            No::Armed => "Drone armed. Disarm before switching",
            No::ArmedUnknown => Failure::ArmedUnknown.text(),
            No::NotWritten => NOT_WRITTEN,
            No::Full => FULL,
            No::Unknown => "Unknown receiver",
        });
        // refused or not: DJI's picture is what was asked for
        if !dji || !self.flight_back(t) {
            t.go(Place::Home, 0);
        }
        false
    }

    /// Another channel for the receiver that runs, with the picture left on the screen
    pub fn change(&mut self, t: &mut Turn, craft: Craft) {
        if let Some(why) = self.refused(t, &craft) {
            t.wishes.push(Wish::BarSay(why));
            return;
        }
        if self.runs(&craft) {
            return;
        }
        self.revived_at = None;
        self.crash = Crash::No;
        let engine = self.engine.clone();
        if let Err(no) = self.begin(t, craft, &engine, true, Because::ReceiverHadIt) {
            let why = match no {
                No::Armed => "Not available: drone armed",
                No::ArmedUnknown => Failure::ArmedUnknown.text(),
                No::Unknown | No::NotWritten => NOT_SAVED,
                No::Full => FULL,
            };
            t.wishes.push(Wish::BarSay(why.into()));
        }
    }

    /// It runs: the last one used, also when its channel was changed in its own menu
    fn is_running(&mut self, t: &mut Turn, craft: Craft) {
        let mut fleet = t.fleet.clone();
        fleet.last = Some(craft.clone());
        if craft.source != Source::Dji {
            fleet.receivers[craft.source as usize].clone_from(&craft.channel);
            fleet.used[craft.source as usize] = true;
        }
        self.running = craft;
        self.doing = Doing::Running;
        self.fell_over(t);
        t.keep(fleet);
    }

    fn started(&mut self, t: &mut Turn, quiet: bool) {
        self.is_running(t, self.wanted.clone());
        self.chosen_at = t.a.now;
        let crash = std::mem::take(&mut self.crash);
        if !quiet {
            t.go(Place::Live, 0);
        } else if t.a.place == Place::Bar {
            // the bar says how it is
            t.dirty();
        } else {
            t.say(format!("{} {}", self.running.said(), if crash == Crash::No { "runs" } else { "restarted" }));
        }
    }

    fn ended(&mut self, t: &mut Turn) {
        self.doing = Doing::Idle;
        self.fell_over(t);
        self.ended_in_order();
        if t.on_picture() || t.a.place == Place::Starting {
            t.go(Place::Home, 0);
        }
        t.say(format!("{} has stopped", self.running.said()));
    }

    fn log_why(&self, t: &mut Turn) {
        let (why, name) = (self.failed_why(t.radio), self.wanted.receiver());
        let what = if self.crash == Crash::No { "did not start" } else { "stopped" };
        t.wishes.push(Wish::Warn(format!("{name} {what}{}{why}", if why.is_empty() { "" } else { ": " })));
    }

    /// It did not start, or crashed again: "Try again" or "Cancel". Not over a page that is being used, but as soon as that is left
    fn question(&mut self, t: &mut Turn) {
        let was_quiet = self.is_quiet();
        self.doing = Doing::Idle;
        self.fault.look();
        self.log_why(t);
        let came = matches!(t.radio.switch().failure(), Some(Failure::AircraftCame));
        if !came {
            self.fell_now(t);
        }
        let stands = self.stands(t);
        // nothing opens over the picture of a DJI drone: the user has just been brought to it
        let is_seen = self.dji.linked == Some(true) || self.dji.armed == Some(true);
        if is_seen && self.crash == Crash::No && (t.a.place == Place::Live || was_quiet && t.a.place == Place::Starting) {
            self.show_picture(t);
            t.say(format!("{} not started: DJI drone connected", self.wanted.said()));
            return;
        }
        if came && t.a.place == Place::Starting && self.crash == Crash::No && stands.why != Ground::Free {
            self.ask_user(t, stands, About::Start);
        } else if t.on_picture() || matches!(t.a.place, Place::Starting | Place::Home) {
            t.go(Place::Failed, 0);
        } else {
            self.ask = true;
            t.say(format!("{} has stopped", self.wanted.said()));
        }
    }

    /// What a stop is about
    pub fn stoppable(&self) -> &Craft {
        if self.is_quiet() {
            &self.wanted
        } else {
            &self.running
        }
    }

    /// The one receiver that runs is stopped, and DJI's link comes back. Whether it is on its way
    pub fn stop(&mut self, t: &mut Turn) -> bool {
        // the question before it was about whatever flies
        if std::mem::take(&mut self.page_asks) && self.in_flight(t) {
            self.told = self.holds(t).map(|rx| StopArmed { rx });
        }
        let done = self.ask_for_dji(t);
        self.told = None;
        if done == Err(No::ArmedUnknown) {
            if let Some(rx) = rx(&self.engine) {
                self.ask_user(t, Stands { why: Ground::Unknown, losses: None }, About::Stop(StopAnyway { rx }));
                return false;
            }
        }
        self.stops(t, done)
    }

    /// The user's Yes. Not when something says armed by now, nor when it does not run any more
    fn stop_anyway(&mut self, t: &mut Turn, said: StopAnyway) {
        let look = t.radio.look(self.link(t), t.a.now);
        let starts = matches!(self.doing, Doing::Starting { .. });
        if look.armed().is_none() && look.lets(said.rx).is_some() && !starts {
            // by itself, since the question
            t.say(format!("{} has stopped", self.stoppable().said()));
            return;
        }
        let stop = Stop::anyway(said, &look).ok_or_else(|| armed_or_unknown(&look));
        let done = stop.and_then(|stop| t.radio.stop(stop, t.a.now).map_err(|_| No::NotWritten));
        self.stops(t, done);
    }

    fn stops(&mut self, t: &mut Turn, done: Result<(), No>) -> bool {
        t.say(match done {
            Ok(()) => {
                self.running = self.stoppable().clone();
                self.doing = Doing::Stopping;
                self.ends = true;
                self.guard_leaves(true);
                self.ask = false;
                self.crash = Crash::No;
                format!("Stopping {}", self.running.said())
            }
            Err(No::Armed) => "Drone armed. Disarm before stopping".into(),
            Err(No::ArmedUnknown) => format!("Not stopped: {}", lower(Failure::ArmedUnknown.text())),
            Err(No::Unknown | No::NotWritten | No::Full) => "Not stopped: storage error".into(),
        });
        done.is_ok()
    }

    /// A start. One that cannot be taken back goes on behind the first page, so that Home still knows of it
    pub fn cancel(&mut self, t: &mut Turn) {
        self.ask = false;
        self.crash = Crash::No;
        t.go(Place::Home, 0);
        if self.ask_for_dji(t).is_ok() {
            self.doing = Doing::Idle;
            self.guard_leaves(true);
        } else {
            self.doing = starting(true);
            t.say("Cancel failed");
        }
    }

    // ---- each round ----

    /// DJI's own link is there whenever no receiver runs, whatever the user has chosen last
    fn dji_tick(&mut self, t: &mut Turn) {
        let now = self.dji_now(t);
        let shown = |d: &DjiLink| (d.linked, d.lost, d.aloft, d.armed, d.signal, d.aircraft.clone(), (d.last, d.is_fresh, d.is_silent));
        if shown(&now) != shown(&self.dji) {
            t.dirty();
        }
        self.dji = now;
    }

    /// What the receiver says about its picture: once a second, and all the time while it starts. Also while Home is hidden: one
    /// that crashes comes back on the channel it was on, also when that was chosen in the picture's own menu
    fn said_tick(&mut self, t: &mut Turn) {
        if matches!(self.doing, Doing::Starting { .. }) || t.a.now - self.said_at >= SAID_EVERY_MS {
            self.said_look(t);
        }
    }

    /// What it says now
    fn said_look(&mut self, t: &mut Turn) {
        let starts = matches!(self.doing, Doing::Starting { .. });
        self.said_at = t.a.now;
        self.dji_tick(t);
        let text = (starts || self.receives()).then(|| read(&self.file("status"), 255)).flatten();
        let mut said = Said::parse(&text.unwrap_or_default());
        if self.doing == Doing::Running
            && said.source == self.engine
            && said.channel != self.running.channel
            && self.running.source.mhz(&said.channel).is_some()
            && t.a.now - self.chosen_at >= OWN_CHOICE_MS
        {
            self.is_running(t, Craft { channel: said.channel.clone(), ..self.running.clone() });
            if let Some(channel) = self.running.source.mhz(&said.channel).and_then(|mhz| Channel::new(&said.channel, mhz)) {
                t.radio.moved(channel);
            }
        }
        // still on the channel from before the change, and without a word why
        if starts && said.source == self.engine && said.channel != self.wanted.channel && t.a.now - self.began >= STAYS_MS {
            if let Some(channel) = self.wanted.source.mhz(&said.channel).and_then(|mhz| Channel::new(&said.channel, mhz)) {
                t.radio.stayed(&channel);
            }
        }
        let about = if starts { &self.wanted } else { &self.running };
        if !said.is_about(&self.engine, &about.channel) {
            said = Said::default();
        }
        if said.picture == Some(true) || said.signal.is_some_and(|n| n > 0) {
            self.picture_at = Some(t.a.now);
        }
        self.armed.hears(about.source, &about.channel, &said, t.a.now);
        // when it said so is not seen
        self.said.at = said.at;
        if said != self.said {
            t.dirty();
        }
        self.said = said;
    }

    /// Whether Home may go out of its way. Before it has the screen DJI's would be seen, with the camera view's small picture perhaps:
    /// a receiver says that it is up while it still waits for that view to close. Nothing lies over the picture of a DJI drone
    fn has_the_screen(&mut self, t: &Turn, quiet: bool) -> bool {
        let dji = self.dji.linked == Some(true) || self.lost_armed() || self.dji.armed == Some(true);
        let since = *self.up_at.get_or_insert(t.a.now);
        quiet || dji || (t.a.screen)() || t.a.now - since >= SCREEN_MS
    }

    /// A drone has linked since it began, or is armed: its picture is free at once, before the receiver says anything. The start goes on
    /// behind it, or ends without a page
    fn frees_picture(&mut self, t: &mut Turn) -> bool {
        let linked = self.dji.linked == Some(true);
        self.asked_link &= linked;
        let goes = t.a.place == Place::Starting && (linked && !self.asked_link || self.dji.armed == Some(true));
        if goes {
            self.running = self.wanted.clone();
            self.doing = starting(true);
            t.go(Place::Live, 0);
        }
        goes
    }

    fn starting_tick(&mut self, t: &mut Turn, quiet: bool) {
        let quiet = quiet || self.wanted.source != Source::Dji && self.frees_picture(t);
        let seconds = (t.a.now - self.began) / 1000;
        let dji = self.wanted.source == Source::Dji;
        let switch = t.radio.switch();
        match switch.phase() {
            Phase::Failed => self.question(t),
            Phase::Off if dji => self.started(t, quiet),
            Phase::Off if switch.ended().is_some_and(|e| e.by_user) => {
                self.running = self.wanted.clone();
                self.ended(t);
            }
            Phase::Off => self.question(t),
            Phase::Up
                if !dji
                    && (!self.said.source.is_empty() || switch.since().is_some_and(|since| t.a.now - since >= WORD_MS))
                    && self.has_the_screen(t, quiet) =>
            {
                self.started(t, quiet)
            }
            _ if seconds != self.shown_s && !quiet => {
                self.shown_s = seconds;
                t.dirty();
            }
            _ => {}
        }
    }

    pub fn tick(&mut self, t: &mut Turn) {
        // before the look at the radio: what it starts is not taken for ended
        self.resume_tick(t);
        let (was, again) = (t.phase(), self.comes_back(t));
        let mut fpvos = std::mem::take(&mut self.fpvos);
        fpvos.step(t.radio.boot(), || self.ground(t), t.a.now);
        let mut look = t.radio.look(self.link(t), t.a.now);
        // it may have ended between the two: why, belongs to this look
        if fpvos.settles(t.radio.boot()) {
            look = t.radio.look(self.link(t), t.a.now);
        }
        self.fpvos = fpvos;
        t.radio.round(&look, again);
        let phase = t.phase();
        self.refused_tick(t);
        self.owes_tick(t);
        if phase != was {
            t.dirty();
        }
        if was == Phase::Failed && phase == Phase::Up {
            self.came_late(t);
        }
        if was == Phase::Up && phase == Phase::Starting {
            self.coming_back(t);
        }
        self.ground_tick(t, was);
        self.link_end_tick(t);
        self.said_tick(t);
        self.guard_tick(t);
        if self.ends && t.is_djis() {
            self.stop_is_over(t);
            return;
        }
        match self.doing {
            Doing::Scanning => self.scan_tick(t),
            Doing::Starting { quiet } => self.starting_tick(t, quiet),
            Doing::Running if self.receives() && phase != Phase::Up => self.crashed(t),
            _ if t.a.place == Place::Failed && self.fault.look() => {
                self.log_why(t);
                t.dirty();
            }
            _ if self.ask && (t.a.place == Place::Home || t.on_picture()) => {
                self.ask = false;
                t.go(Place::Failed, 0);
            }
            _ => {}
        }
        if !self.is_on_channels(t.a.place) {
            self.back = None;
        }
    }

    /// Another channel was asked for, and the picture stays on the one before
    fn refused_tick(&mut self, t: &mut Turn) {
        let switch = t.radio.switch();
        let refused = switch.refused().zip(switch.target());
        let is_new = refused.is_some() && !self.refusal_said;
        self.refusal_said = refused.is_some();
        let Some((why, on)) = refused.filter(|_| is_new) else { return };
        let (text, channel) = (format!("Channel not changed: {}", lower(why)), on.channel.name().to_owned());
        self.wanted = Craft { channel, ..self.wanted.clone() };
        self.is_running(t, self.wanted.clone());
        t.say(text);
    }

    /// The stop is not in the file yet, and is written again in each round: said until it is
    fn owes_tick(&mut self, t: &mut Turn) {
        if !t.radio.switch().owes_none() {
            self.owed_at = None;
        } else if self.owed_at.is_none_or(|at| t.a.now - at >= OWES_EVERY_MS) {
            self.owed_at = Some(t.a.now);
            t.say("Storage error: still stopping");
        }
    }

    /// The page of the channels, or a question over it: whether to scan, and the radio's own channel
    pub(super) fn is_on_channels(&self, place: Place) -> bool {
        matches!(place, Place::Channel | Place::VtxAsk) || place == Place::Ground && matches!(self.asking.about, About::Scan(_))
    }

    /// That it did not work is said in any case: DJI's picture cannot come then
    fn stop_is_over(&mut self, t: &mut Turn) {
        self.ends = false;
        let stopping = self.doing == Doing::Stopping;
        if t.phase() == Phase::Failed {
            if stopping {
                self.doing = Doing::Idle;
            }
            t.say(t.radio.switch().failure().map_or("Receiver not stopped", Failure::text).to_owned());
        } else if stopping {
            self.ended(t);
            if let Some(why) = t.radio.switch().ended().and_then(|e| e.reason.clone()) {
                t.say(why);
            }
        }
    }

    /// It was given up, "none" could not be written, and now it runs: its picture is there, so Home goes on with it
    fn came_late(&mut self, t: &mut Turn) {
        self.ask = false;
        self.crash = Crash::No;
        self.doing = Doing::Idle;
        self.take_over(t);
        if self.doing == Doing::Running {
            self.fell_over(t);
            if t.a.place == Place::Failed {
                t.go(Place::Live, 0);
            }
        }
    }

    /// A receiver that runs or starts already, from a Home before this one
    pub fn take_over(&mut self, t: &mut Turn) {
        self.fell_load(t);
        let up = t.phase() == Phase::Up;
        let Some(target) = t.radio.switch().target().filter(|_| up || t.phase() == Phase::Starting) else { return };
        let engine = t.radio.source(target.rx);
        let Some(source) = Source::from_id(engine) else { return };
        self.engine = engine.into();
        if target.channel.is_probe() || target.channel.is_scan() {
            // a look ends by itself, and nobody looks at a scan any more: scan_tick ends it
            self.doing = if target.channel.is_scan() { Doing::Scanning } else { Doing::Looking };
            return;
        }
        let craft = Craft { source, channel: target.channel.name().into(), ..Craft::default() };
        let last = t.fleet.last.clone().filter(|l| (l.source, &l.channel) == (source, &craft.channel));
        let crashed = if up { self.crashed_with_home(t, source) } else { None };
        self.revived_at = self.revived_load(t);
        self.running = crashed.or(last).unwrap_or(craft);
        self.wanted = self.running.clone();
        self.doing = if up { Doing::Running } else { starting(true) };
        self.picture_at = Some(t.a.now); // not known: it may just have had one
        self.began = t.a.now;
    }
}

/// The program for a source, when it is installed. DJI is always there
pub fn engine_for(installed: &dyn Fn(&str) -> bool, source: Source) -> Option<&'static str> {
    let engine = source.about().id;
    (source == Source::Dji || installed(engine)).then_some(engine)
}
