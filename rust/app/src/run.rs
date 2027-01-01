//! The start, and the loop.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::ExitCode;

use home_disk::{Radio, PLACES};
use home_pages::channels::{self, Source};
use home_pages::home::Place;
use home_pages::life::{self, Life};
use home_pages::search::Search;
use home_pages::{fpvos, keeper, lease, notes, receivers};
use home_radio::{Link, Phase, Sure};
use home_ui::{child, pad, tg, Key};

use crate::receiver::NO_SWITCH;
use crate::screen::SHOW_SETTINGS;
use crate::{all_drones, rest, strip, web, App, Over, Places, SHOW_MS};

const TICK_MS: i32 = 100;
/// While Back is held: its bar should not jump, and only what was seen counts
const FILLS_MS: i32 = 40;
/// Between two looks for "show", while a picture has the screen
const HIDDEN_MS: i32 = 50;
/// core.display and the receivers start us with it: Left, over DJI's screen or a picture
const SETTINGS_ARG: &str = "--settings";
/// core.display, after it has ended a hung one
const HIDDEN_ARG: &str = "--hidden";
/// core.display, once after the goggles were switched on
const START_ARG: &str = "--start";
/// The receiver looks at DJI's link by itself
const LINK: Link = Link { connected: Sure::No, losses: Some(0) };

/// In memory
const SPARE_LOCK: &str = "/tmp/home.lock";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Start {
    Usual,
    /// By itself, not by the user
    ByItself,
    Settings,
    Hidden,
}

fn complain(what: &Path, why: &io::Error) {
    eprintln!("home: {}: {why}", what.display());
}

/// Appears whole: the first one looks all the time
fn ask_to_show(places: &Places, settings: bool) {
    let file = places.show();
    let new = file.with_file_name(format!("show.{}", std::process::id()));
    let text = if settings { format!("{SHOW_SETTINGS}\n") } else { String::new() };
    if let Err(why) = fs::write(&new, text).and_then(|()| fs::rename(&new, &file)) {
        complain(&file, &why);
    }
}

/// One home screen at a time. A second one, started by Back or Left, only asks the first to show itself, or its Settings; if that
/// one is hung, it takes its place. None: another runs. The lock's file is for as long as we run; with a storage that takes no
/// new file it is the spare one in memory, and without either Home comes up all the same: the User needs it then to make room
fn only_one(places: &Places, spare: &Path, start: Start) -> Option<Option<File>> {
    let path = places.root.join("run/home/lock");
    let open = |path: &Path, create| {
        let mut how = OpenOptions::new();
        how.read(true).write(true).create(create).truncate(false).mode(0o644).open(path)
    };
    let lock = match open(&path, true) {
        Ok(lock) => lock,
        Err(why) => {
            complain(&path, &why);
            return match open(spare, true) {
                Ok(lock) => tg::lock(&lock).then_some(Some(lock)),
                Err(why) => {
                    complain(spare, &why);
                    Some(None)
                }
            };
        }
    };
    if tg::lock(&lock) {
        // one that began while there was no room has only the spare one
        if open(spare, false).is_ok_and(|spare| !tg::lock(&spare)) {
            if start != Start::Hidden {
                ask_to_show(places, start == Start::Settings);
            }
            return None;
        }
        return Some(Some(lock));
    }
    if start == Start::Hidden {
        return None;
    }
    ask_to_show(places, start == Start::Settings);
    life::replaces(&lock).then_some(Some(lock))
}

/// Once per power-on, and only when that can be noted: a home screen that crashes must not start the receiver again and again
fn first_of_boot(root: &Path, boot: &str) -> bool {
    let path = root.join("run/home/boot");
    let was = notes::beginning(&path, 63).unwrap_or_default();
    !boot.is_empty() && was.lines().next() != Some(boot) && fs::write(path, format!("{boot}\n")).is_ok()
}

impl App {
    pub(crate) fn begin(&mut self) {
        self.web = web::Web::open(&self.places);
        self.forget_asked();
        self.adopt();
        // a list that cannot be read is empty, too: then nobody knows whose they are
        if !self.fleet.crafts.is_empty() {
            self.tidy_photos();
        }
        // until now each has its value as delivered, not the User's
        self.parts.list.iter_mut().for_each(|p| p.look_at_settings());
        self.adopt_auto_record();
        let (brought, log) = receivers::look(&tg::installed("mods"), &tg::modules());
        channels::take(&brought);
        self.brought = brought;
        log.iter().for_each(|line| tg::log('W', line));
        self.look_at_card();
        self.play.program = self.places.player.clone();
        self.play.lossless = tg::installed("mods/open_ofdm/bin/open_ofdm_view");
        // only an fpvOS that can look brings this file
        self.search = Search::new(tg::installed("mods/fpvos/assets/probe.txt").exists());
        self.radio = Radio::open(&self.places.root, &self.places.boot, &PLACES, LINK, self.now).ok();
        // failed: it ended while no Home was there, and that could not be written
        if self.radio.is_none() || self.phase() == Phase::Failed {
            self.say(NO_SWITCH);
        }
        self.bar.recorder.root = self.places.root.clone();
        self.bar.recorder.boot = self.radio.as_ref().map_or("", |r| r.boot()).to_owned();
        self.auto_record.recorder = self.bar.recorder.clone();
        self.begin_display();
        self.djis_own_begin();
        self.act(|r, _, t, _| {
            r.load_answer(t);
            r.load_guard(t);
            r.take_over(t);
        });
    }

    /// The last receiver at power-on, or a look for an aircraft
    pub(crate) fn begin_by_itself(&mut self, start: Start) {
        let boot = self.radio.as_ref().map_or("", |r| r.boot()).to_owned();
        let first = matches!(start, Start::Usual | Start::ByItself) && first_of_boot(&self.places.root, &boot);
        let resumes = first && self.act(|r, _, t, _| r.at_power_on(t)) == Some(true);
        self.search.due = self.phase() == Phase::Off && !resumes && start != Start::Hidden;
    }

    /// Left is refused when a drone has come since core.display looked: then as if Home was started hidden
    pub(crate) fn allowed(&mut self, start: Start) -> Start {
        self.cover.over = lease::is_held().then_some(Over::Asked); // opened over it
        if start == Start::Settings && self.cover.over.is_none() && self.no_settings() {
            Start::Hidden
        } else {
            start
        }
    }

    /// Whether Home could open
    pub(crate) fn first_look(&mut self, start: Start) -> bool {
        if start == Start::Settings {
            self.settings_over(if self.is_running() { Place::Live } else { Place::Out }, None);
        }
        if start != Start::ByItself {
            // the user, who opens it over a DJI aircraft's picture, knows of that one
            self.act(|r, s, t, _| s.knows(r, t));
        }
        let armed = start == Start::ByItself && self.act(|r, _, t, _| r.opened_by_itself(t)) == Some(true);
        if armed {
            tg::log('I', "an aircraft is armed: opened out of its way");
        }
        if armed || start == Start::Hidden {
            self.act(|r, s, t, _| {
                s.due = false;
                r.show_hidden(t);
            });
            if self.radio.is_none() {
                self.go(Place::Live, 0);
            }
            return true;
        }
        self.screen_step()
    }

    fn round(&mut self) {
        // before the sign of life: after a standstill DJI's turn is renewed first, and no press is lost
        self.djis_own_step(tg::now());
        self.life.goes_on();
        if self.dji_panel_round() {
            // it was the whole round
        } else if self.screen_step() {
            self.background_step();
            self.ring_step();
            if self.dirty {
                self.draw();
            }
            if self.place == Place::Bar && self.pushed_at.is_some() {
                self.now = tg::now();
                self.bar_is_shown();
            }
            let wait = self.repeat.wait(
                self.now,
                if self.backs.hold.counts() || self.pressed.is_some() || self.recordings.shown.pressed_at.is_some() { FILLS_MS } else { TICK_MS },
            );
            let wait = self.remote.wait(self.now, self.ring_wait(wait));
            let key = self.wait_for_key(wait);
            self.times_key(key);
            self.now = tg::now();
            let held = self.screen.as_mut().and_then(|s| s.held());
            let is_button = key.is_some();
            let (key, held) = self.with_remote(key, held);
            match key {
                Some(key) if is_button => self.button_down(key),
                Some(key) => self.key_down(key),
                None => self.key_held(held),
            }
            self.press_tick(held == Some(Key::Ok));
            self.pressed_tick(held == Some(Key::Ok));
            self.hold_tick();
        } else if self.place == Place::Live && self.program.is_none() && self.receive.running.source != Source::Dji {
            let wait = self.remote.wait(self.now, HIDDEN_MS);
            let (wait, bell) = self.web.bell(self.now, wait);
            let key = self.arrows.wait(wait, self.now, &lease::claims, bell);
            self.now = tg::now();
            if key.is_some() {
                self.wearer_presses();
            }
            if let Some(key) = key.or_else(|| self.remote_asks.take()) {
                self.here_key();
                self.open_bar(key);
                self.next.screen = 0;
            }
        } else {
            self.web.wait(self.now, HIDDEN_MS);
            self.now = tg::now();
        }
        if self.screen.is_none() {
            self.background_step();
        }
        self.hold_rest();
        self.blur_step(false);
        self.beside_step();
        self.tick();
        self.room_step();
        self.shoot_step();
        self.here_step();
        self.open_page_step();
        self.secret_step();
        self.spots_step(None);
        self.web_step();
    }
}

pub fn run() -> ExitCode {
    if let Some(code) = all_drones::is_ear().or_else(rest::is_rest) {
        return code;
    }
    let args: Vec<_> = std::env::args_os().take(4).collect();
    if let [_, what, folder, mark] = &args[..] {
        if what == pad::TAP_ARG {
            return pad::serve(Path::new(folder), Path::new(mark));
        }
    }
    let start = match args.get(1).and_then(|a| a.to_str()) {
        Some(SETTINGS_ARG) => Start::Settings,
        Some(HIDDEN_ARG) => Start::Hidden,
        Some(START_ARG) => Start::ByItself,
        _ => Start::Usual,
    };
    if let Err(why) = child::raise(if start == Start::Settings { child::PAGE } else { child::HOME }) {
        eprintln!("home: out of memory, order: {why}");
    }
    let own = args.first().map(Path::new).unwrap_or(Path::new(""));
    let Some(places) = Places::find(own) else {
        eprintln!("home: use sim/run.sh");
        return ExitCode::from(2);
    };
    for name in ["data/home", "run/home"] {
        let folder = places.root.join(name);
        if let Err(why) = fs::create_dir_all(&folder) {
            complain(&folder, &why);
        }
    }
    // as long as we run
    let Some(_lock) = only_one(&places, Path::new(SPARE_LOCK), start) else { return ExitCode::SUCCESS };
    keeper::begin();
    let mut app = App::new(places, Life::begin(), tg::now());
    app.takes(SHOW_MS);
    app.begin();
    let start = app.allowed(start);
    if !app.first_look(start) {
        return ExitCode::FAILURE;
    }
    app.takes(0);
    app.begin_by_itself(start);
    strip::begin(&app.places, app.djis_own.told.clone(), app.drone.for_strip.clone());
    fpvos::begin(&app.places.root, &app.places.boot);
    app.bring_plugins_back();
    while !app.quit {
        app.round();
    }
    app.ends();
    ExitCode::SUCCESS
}

impl App {
    /// Whoever is still there 3 s after it was told to end is killed (tgd, session.c), and a storage may take longer: the wait for it
    /// comes last. Cut off, a file is the old one or the new one
    pub(crate) fn ends(&mut self) {
        self.web_rests();
        self.screen = None;
        self.all_drones.end();
        self.dji_off_ends();
        self.calls.close(&self.places, self.now);
        self.djis_own_end();
        self.life.done();
        // a save that is not done yet still has Analog's file
        keeper::settle();
        self.last_tones();
        keeper::settle();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::{Mutex, PoisonError};

    use super::*;

    /// For a test that starts programs, and for one that gives locks back by closing their files: a program has a copy of every
    /// open file for the moment before it runs, and with it the lock
    pub(crate) static STARTS: Mutex<()> = Mutex::new(());

    #[test]
    fn one_home_also_without_room() {
        let _alone = STARTS.lock().unwrap_or_else(PoisonError::into_inner);
        let root = std::env::temp_dir().join(format!("home-lock-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("run")).unwrap();
        let places = Places {
            root: root.clone(),
            boot: root.join("boot_id"),
            card: root.join("DCIM"),
            core: root.join("no-core"),
            player: root.join("no-player"),
            hides: false,
            camera: None,
        };
        let (spare, nowhere) = (root.join("spare"), root.join("none/spare"));
        // run/home cannot be made: nothing in it can be opened
        assert!(matches!(only_one(&places, &nowhere, Start::Usual), Some(None)));
        let first = only_one(&places, &spare, Start::Usual);
        assert!(matches!(first, Some(Some(_))));
        assert!(only_one(&places, &spare, Start::Usual).is_none());
        // there is room again, and the first still runs
        fs::create_dir(root.join("run/home")).unwrap();
        assert!(only_one(&places, &spare, Start::Hidden).is_none() && !places.show().exists());
        assert!(only_one(&places, &spare, Start::Usual).is_none() && places.show().exists());
        drop(first);
        let next = only_one(&places, &spare, Start::Usual);
        assert!(matches!(next, Some(Some(_))));
        assert!(only_one(&places, &spare, Start::Hidden).is_none());
        fs::remove_dir_all(&root).unwrap();
    }
}
