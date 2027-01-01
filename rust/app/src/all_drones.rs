//! The program that listens for all drones at once (mods/listener, not in this source), while nothing is connected: it is started, watched and ended here.
//! When, and what is shown of it: home-pages, all_drones.rs. Without the setting nothing of it runs.
//!
//! The radio is not Home's meanwhile: the switch has asked for nothing, and the front camera and the services go on. tg-listen gives
//! way by itself within some hundredths of a second when anything else is asked for; Home only tells it when the user goes away.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode};

use home_pages::all_drones::{band, is_free, may_begin, may_go_on, parse, AllDrones, End, Found, SETTING};
use home_pages::first;
use home_pages::fleet::Fleet;
use home_pages::home::Place;
use home_pages::notes;
use home_pages::parts::Parts;
use home_pages::receive::engine_for;
use home_ui::{child, tg};

use crate::App;

/// tg-listen starts us with it, for the sums
const EAR_ARG: &str = "--ear";
/// Also when all of the band is full
const HEARD: u64 = 4095;

#[derive(Default)]
pub(crate) struct Runs {
    pub(crate) rounds: AllDrones,
    child: Option<Child>,
}

/// `home --ear <file> <boot> <run>`: only the sums, on what comes in through the pipe. None: we are Home
pub(crate) fn is_ear() -> Option<ExitCode> {
    let args: Vec<_> = std::env::args_os().skip(1).take(4).collect();
    if args.first()? != EAR_ARG {
        return None;
    }
    let [_, file, boot, run] = &args[..] else { return Some(ExitCode::from(2)) };
    let done = home_ear::hear::run(std::io::stdin().lock(), Path::new(file), &boot.to_string_lossy(), &run.to_string_lossy());
    Some(done.map_or_else(
        |why| {
            eprintln!("home {EAR_ARG}: {why}");
            ExitCode::FAILURE
        },
        |()| ExitCode::SUCCESS,
    ))
}

/// None: not in what is loaded. It gives the radio back only where fpvOS is, too, and says so itself
fn program() -> Option<PathBuf> {
    Some(tg::installed("mods/listener/bin/tg_listen")).filter(|p| child::can_run(p))
}

fn command(program: &Path, fleet: &Fleet) -> Command {
    let (from, to) = band(fleet);
    let mut command = Command::new(program);
    command.arg(format!("--files={}", tg::installed("mods/listener/assets").display()));
    command.arg(format!("--ear={}", tg::installed("mods/home/bin/home").display()));
    command.args([format!("--from={from}"), format!("--to={to}")]);
    command
}

impl Runs {
    pub(crate) fn found(&self, fleet: &Fleet, parts: &Parts) -> Found {
        let has = |source| engine_for(&|engine| parts.installed(engine), source).is_some();
        Found::of(self.rounds.signals(), fleet, &has, self.child.is_some())
    }

    /// It gives the radio back by itself, also after we have ended
    pub(crate) fn end(&self) {
        if let Some(child) = &self.child {
            child::end(child);
        }
    }

    /// The last round has ended, if it has just now. Its process number, and its code: None when it was killed
    fn ended(&mut self) -> Option<(u32, Option<i32>)> {
        let child = self.child.as_mut()?;
        let id = child.id();
        let code = match child.try_wait() {
            Ok(None) => return None,
            Ok(Some(status)) => status.code(),
            Err(why) => {
                tg::log('E', &format!("the search for drones: {why}"));
                None
            }
        };
        self.child = None;
        Some((id, code))
    }
}

impl App {
    pub(crate) fn all_drones_tick(&mut self) {
        if self.all_drones.child.is_none() && self.all_drones.rounds.signals().is_empty() && self.own_setting(SETTING) != "on" {
            return;
        }
        let was = self.all_drones.found(&self.fleet, &self.parts);
        self.all_drones_step();
        let now = self.all_drones.found(&self.fleet, &self.parts);
        if was != now {
            if self.place == Place::Home {
                let own = self.with_home(|h| h.drones().len());
                self.focus = first::stays(self.focus, own, &was.tiles, &now.tiles);
            }
            self.dirty = true;
        }
    }

    fn all_drones_step(&mut self) {
        let wanted = self.own_setting(SETTING) == "on" && self.screen.is_some() && !self.search.is_open();
        if self.all_drones.child.is_some() {
            self.receive.listened = Some(self.now);
        }
        if let Some((run, code)) = self.all_drones.ended() {
            let text = notes::read(&self.places.root.join("run/radio/heard"), HEARD).unwrap_or_default();
            let boot = self.radio.as_ref().map_or("", |r| r.boot());
            let end = End::of(code, parse(&text, boot, run));
            if !End::is_back(code) {
                // nobody knows who has the radio now: the user is asked, as ever
                self.receive.listened = None;
            }
            tg::log('I', &format!("search for drones: {end:?}"));
            if let Some(told) = self.all_drones.rounds.ended(self.now, end) {
                self.say(told);
            }
        }
        let runs = self.all_drones.child.is_some();
        let due = wanted && !runs && self.all_drones.rounds.is_due(self.now) && !self.search.due;
        let said = self.turn(|r, _, t, busy| (is_free(r, t), if runs { may_go_on(r, t, busy) } else { due && may_begin(r, t, busy) }));
        let (free, may) = said.map_or((false, false), |(said, _)| said);
        self.all_drones.rounds.tick(self.now, free && self.own_setting(SETTING) == "on");
        match (runs, wanted && may) {
            (true, false) => self.all_drones.end(),
            (false, true) => self.all_drones_begin(),
            _ => {}
        }
    }

    fn all_drones_begin(&mut self) {
        let Some(program) = program() else { return };
        self.all_drones.rounds.begins();
        match child::start_with_us(&mut command(&program, &self.fleet)) {
            Ok(child) => {
                self.all_drones.child = Some(child);
                self.receive.listened = Some(self.now);
            }
            Err(why) => {
                tg::log('E', &format!("{}: {why}", program.display()));
                if let Some(told) = self.all_drones.rounds.ended(self.now, End::Failed) {
                    self.say(told);
                }
            }
        }
    }
}
