//! Which program of the goggles calls what on the internet, and rules that block it. The kernel holds each packet to or from
//! the outside until this has decided; what goes on inside (radio, aircraft, phone, PC) never comes here.
//!
//! It fails open: without this service, or when it cannot do its work, everything is as before. Our chains are only added
//! and removed while no aircraft can be flying. See ../FIREWALL.md.

mod chain;
mod dns;
mod filter;
mod frame;
mod gate;
mod hello;
mod judge;
mod keep;
mod nets;
mod packet;
mod page;
mod ports;
mod queue;
mod rules;
mod safety;
mod seen;
#[cfg(test)]
mod slow;
mod tap;
#[cfg(test)]
mod testing;
mod tool;
mod who;
#[cfg(any(target_os = "linux", target_os = "android", test))]
mod wire;
mod xfrm;
#[cfg(any(target_os = "linux", target_os = "android", test))]
mod xfrm_wire;

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tg_plugin::{Core, Info, Page, Plugin, Result, Setting, Status, Tone};
use tg_sys::local_time;

use chain::Chains;
use filter::{lock, now, Event, Filter, Shared};
use judge::{Choice, Judge, Other};
use keep::Keep;
use nets::Inner;
use packet::Proto;
use page::Press;
use ports::{Doors, Ports};
use rules::Rule;
use seen::Seen;
use who::{sockets, Processes};

const BLOCK_DJI: &str = "block_dji";
const OTHER: &str = "other";
const ADD: &str = "add";
const PORTS: &str = "ports";
const OPEN: &str = "DJI ports open";
/// The list is on flash.
const SAVE: Duration = Duration::from_secs(300);

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// For the system's own programs.
    pub root: PathBuf,
    pub proc: PathBuf,
    /// tinkerglass' folder.
    pub home: PathBuf,
    /// Programs from here are ours.
    pub ours: Vec<PathBuf>,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(_: &Path) -> Places {
        Places {
            root: "/".into(),
            proc: "/proc".into(),
            home: "/data/tinkerglass".into(),
            ours: vec!["/data/tinkerglass".into(), "/vendor/tinkerglass".into()],
        }
    }
}

enum State {
    /// The chains cannot be added now: why.
    Waiting(&'static str),
    Running(Filter, Event),
    /// This system cannot hold packets: only looking is left.
    Cannot(String),
}

pub struct Firewall<P = Goggles> {
    places: Places,
    keep: Keep,
    judge: Shared,
    ports: Ports,
    state: State,
    /// What the user wants; the judge gets it when it is safe.
    choice: Choice,
    note: String,
    saved: Instant,
    /// The day `tries` is about.
    day: i64,
    shown: (Status, Page),
    place: PhantomData<P>,
}

impl<P: Place> Plugin for Firewall<P> {
    fn info() -> Info {
        let help = "Internet connections per program";
        Info::new("Network filter", help)
            .clears()
            .setting(
                Setting::switch(BLOCK_DJI, "Block DJI internet access", false)
                    .help("Video, remote, phone unaffected. Rules have priority"),
            )
            .setting(
                Setting::choice(OTHER, "Default action", &["allow", "block", "ask"])
                    .help("Ask: blocked until answered"),
            )
            .setting(
                Setting::switch(PORTS, "Block DJI ports", false).help("Wi-Fi only, USB unaffected"),
            )
            .setting(
                Setting::text(ADD, "Add a rule", "").help("Example: block dji example.com:443"),
            )
    }

    fn start(core: &mut Core) -> Result<Self> {
        let places = P::find(core.folder());
        let keep = Keep::open(&places.home.join("data/firewall"))?;
        let (rules, bad) = rules::read(&keep.rules()?);
        if bad > 0 {
            core.log(&format!("{bad} lines of the rules are not understood"));
        }
        let choice = Choice {
            rules,
            ..choice(core, &Choice::default())
        };
        let who = Processes::new(places.proc.clone(), places.ours.clone());
        let seen = Seen::open(seen::read(&keep.places()?));
        let inner = Inner::now(&places.proc);
        let judge = Judge::new(Box::new(who), inner, choice.clone(), seen);
        let mut this = Firewall {
            ports: Ports::new(&places.proc),
            places,
            keep,
            judge: Arc::new(Mutex::new(judge)),
            state: State::Waiting(""),
            choice,
            note: String::new(),
            saved: Instant::now(),
            day: today(),
            shown: Default::default(),
            place: PhantomData,
        };
        this.tick(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        let safe = self.is_safe();
        self.follow(core, safe);
        let network = core.network().filter(|_| core.is_on(PORTS));
        self.ports.keep(network.map(|n| n.interface.as_str()), safe);
        self.apply(safe);
        if !matches!(self.state, State::Running(_, Event::On)) {
            self.look();
        }
        self.new_day();
        if self.saved.elapsed() >= SAVE {
            self.save();
        }
        self.show(core);
    }

    fn setting(&mut self, core: &mut Core, key: &str) {
        let text = core.setting(ADD).trim().to_string();
        if key != ADD {
            self.choice = choice(core, &self.choice);
        } else if !text.is_empty() {
            match Rule::parse(&text) {
                Some(rule) => self.add(rule),
                None => self.note = format!("Invalid rule: {text}"),
            }
        }
        self.tick(core);
    }

    fn network(&mut self, core: &mut Core) {
        self.tick(core);
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        match page::pressed(row) {
            Some(Press::Clear) => {
                lock(&self.judge).seen.clear();
                self.save();
            }
            Some(Press::Remove(text)) => {
                self.choice.rules.retain(|r| r.to_string() != text);
                self.keep_rules();
            }
            Some(Press::Turn(id)) => self.turn(id),
            Some(Press::Answer {
                question,
                allow,
                once,
            }) => self.answer(question, allow, once),
            None => core.log(&format!("no such row: {row}")),
        }
        self.tick(core);
    }

    fn clear(folder: &Path) -> Result<()> {
        clear(&P::find(folder))
    }

    fn stop(mut self) {
        let safe = self.is_safe().is_ok();
        self.save();
        // both take their time at once: 4 s for all is the most (tool.rs)
        if let State::Running(filter, _) = &self.state {
            if !safe {
                eprintln!("an aircraft may be flying: chains in the kernel stay until the next start and let everything pass");
            }
            filter.stop(safe);
        }
        if safe {
            self.ports.open();
        }
        if let State::Running(filter, _) = self.state {
            filter.end();
        }
    }
}

/// The chains of a run that was ended by force. Its routes have a guard of their own (gate.rs), and the closed ports open by
/// themselves (ports.rs).
fn clear(places: &Places) -> Result<()> {
    let may = || {
        safety::is_safe(&places.home, &places.proc).map_err(|why| {
            format!("{why}: the chains stay and let everything pass, until the filter is switched on again or the core starts again")
        })
    };
    may()?;
    // without the programs there never were any
    if let Ok(chains) = Chains::find(&places.root, &places.proc) {
        chains.clear_while(may)?;
    }
    Ok(())
}

impl<P: Place> Firewall<P> {
    fn is_safe(&self) -> std::result::Result<(), &'static str> {
        safety::is_safe(&self.places.home, &self.places.proc)
    }

    fn follow(&mut self, core: &mut Core, safe: std::result::Result<(), &'static str>) {
        lock(&self.judge).inner = Inner::now(&self.places.proc);
        let state = std::mem::replace(&mut self.state, State::Waiting(""));
        self.state = match state {
            State::Waiting(_) => match safe {
                Err(why) => State::Waiting(why),
                Ok(()) => Filter::start(&self.places, self.judge.clone()).map_or_else(
                    |e| State::Cannot(e.to_string()),
                    |f| State::Running(f, Event::Starting),
                ),
            },
            State::Running(filter, was) => match filter.events.try_iter().last().unwrap_or(was) {
                Event::Off(why) => cannot(core, why),
                now => State::Running(filter, now),
            },
            State::Cannot(why) => State::Cannot(why),
        };
    }

    fn apply(&mut self, safe: std::result::Result<(), &'static str>) {
        let mut judge = lock(&self.judge);
        if safe.is_ok() && judge.choice != self.choice {
            judge.choice = self.choice.clone();
        }
    }

    /// Without the queue: a call that comes and goes between two looks is missed.
    fn look(&self) {
        for proto in [Proto::Tcp, Proto::Udp] {
            for socket in sockets(&self.places.proc, proto) {
                if !socket.ends.there.ip().is_unspecified() {
                    lock(&self.judge).saw(socket.ends, now());
                }
            }
        }
    }

    fn turn(&mut self, id: u32) {
        let mut judge = lock(&self.judge);
        let Some(place) = judge.seen.get(id).cloned() else {
            return;
        };
        let rule = page::rule(page::is_blocked(&judge, &place), &place.program, &place.to);
        drop(judge);
        if let Some(rule) = rule {
            self.add(rule);
        }
    }

    fn answer(&mut self, id: u32, allow: bool, once: bool) {
        let mut judge = lock(&self.judge);
        let Some(at) = judge.questions.iter().position(|q| q.id == id) else {
            return;
        };
        let question = judge.questions.remove(at);
        drop(judge);
        let Some(rule) = question.and_then(|q| page::rule(allow, &q.program, &q.to)) else {
            return;
        };
        if once {
            self.choice.once = rules::with(&self.choice.once, rule);
        } else {
            self.add(rule);
        }
    }

    fn add(&mut self, rule: Rule) {
        if self.choice.rules.len() >= rules::MOST {
            self.note = "Rule limit reached".into();
            return;
        }
        self.note.clear();
        self.choice.once.retain(|r| !r.is_about(&rule));
        self.choice.rules = rules::with(&self.choice.rules, rule);
        self.keep_rules();
    }

    fn keep_rules(&mut self) {
        let text: String = self.choice.rules.iter().map(|r| format!("{r}\n")).collect();
        if let Err(e) = self.keep.keep_rules(&text) {
            eprintln!("the rules: {e}");
            self.note = "Rules not saved".into();
        }
    }

    fn save(&mut self) {
        self.saved = Instant::now();
        let mut judge = lock(&self.judge);
        if std::mem::take(&mut judge.seen.changed) {
            let text = seen::write(&judge.seen.places);
            drop(judge);
            if let Err(e) = self.keep.keep_places(&text) {
                eprintln!("the list of places: {e}");
            }
        }
    }

    fn new_day(&mut self) {
        if self.day != today() {
            self.day = today();
            lock(&self.judge).tries = 0;
        }
    }

    fn show(&mut self, core: &mut Core) {
        let judge = lock(&self.judge);
        let held = judge.choice != self.choice;
        let note = if held {
            "Applied after landing"
        } else {
            match &self.ports.doors {
                _ if !self.note.is_empty() => &self.note,
                Doors::Closed => "DJI ports blocked on this Wi-Fi",
                Doors::Not(why) => &format!("{OPEN}. {why}"),
                Doors::Open => "",
            }
        };
        let new = (self.status(&judge), page::page(&judge, note));
        drop(judge);
        if new.0 != self.shown.0 {
            core.status(new.0.tone, &new.0.text, &new.0.detail);
        }
        if new.1 != self.shown.1 {
            core.page(new.1.clone());
        }
        self.shown = new;
    }

    fn status(&self, judge: &Judge) -> Status {
        let of = |tone, text: &str, detail: String| Status {
            tone,
            text: text.into(),
            detail,
        };
        if let Doors::Not(why) = &self.ports.doors {
            return of(Tone::Warning, OPEN, why.clone());
        }
        let c = &self.choice;
        let blocks = c.block_dji || c.other != Other::Allow || c.rules.iter().any(|r| !r.allow);
        let called = judge
            .seen
            .places
            .iter()
            .filter(|p| day(p.last) == self.day)
            .count();
        let called = counted(called as u64, "connection today", "connections today");
        let tries = counted(judge.tries, "try", "tries");
        let (event, why) = match &self.state {
            State::Cannot(why) if blocks => {
                return of(Tone::Bad, "Nothing is blocked", why.clone())
            }
            State::Cannot(why) => (&Event::Starting, why.as_str()),
            State::Waiting(why) => (&Event::Starting, *why),
            State::Running(_, Event::NotYet(why)) => (&Event::Starting, why.as_str()),
            State::Running(_, Event::Starting | Event::Off(_)) => (&Event::Starting, "Starting"),
            State::Running(_, now) => (now, ""),
        };
        match event {
            Event::NoWay => {
                let text = if judge.choice.block_dji {
                    "DJI internet access blocked"
                } else {
                    "Monitoring"
                };
                of(Tone::Good, text, format!("{called}. No internet"))
            }
            Event::Starting | Event::NotYet(_) | Event::Off(_) if blocks => {
                of(Tone::Warning, "Nothing is blocked yet", why.into())
            }
            Event::Starting | Event::NotYet(_) | Event::Off(_) => {
                let text = format!("{called}. Incomplete: {why}");
                of(Tone::Good, "Monitoring", text)
            }
            Event::On if !judge.questions.is_empty() => {
                let asks = counted(judge.questions.len() as u64, "question", "questions");
                of(Tone::Warning, &asks, "Blocked until answered".into())
            }
            Event::On if judge.choice.block_dji => of(
                Tone::Good,
                "DJI internet access blocked",
                format!("{tries} today"),
            ),
            Event::On if judge.tries > 0 => of(
                Tone::Good,
                "Monitoring",
                format!("{called}, {tries} blocked"),
            ),
            Event::On => of(Tone::Good, "Monitoring", called),
        }
    }
}

fn cannot(core: &mut Core, why: String) -> State {
    core.log(&format!("nothing is held or blocked: {why}"));
    State::Cannot(why)
}

/// The settings, with the rules as they are.
fn choice(core: &Core, now: &Choice) -> Choice {
    Choice {
        block_dji: core.is_on(BLOCK_DJI),
        other: match core.setting(OTHER) {
            "block" => Other::Block,
            "ask" => Other::Ask,
            _ => Other::Allow,
        },
        ..now.clone()
    }
}

fn counted(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn today() -> i64 {
    day(now())
}

/// A number that is another one on another day.
fn day(seconds: u64) -> i64 {
    let time = i64::try_from(seconds).ok().and_then(local_time);
    time.map_or(0, |t| {
        i64::from(t.year) * 10_000 + i64::from(t.month) * 100 + i64::from(t.day)
    })
}
