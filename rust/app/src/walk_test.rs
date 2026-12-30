//! With a DJI aircraft in the air its picture is never more than a few presses of Back away, whatever Home shows, and nothing on the
//! way touches the radio. Home itself is in here, with its real keys and ticks, without a screen. All in one test: TG_ROOT counts for
//! the whole process. WALK_SEED, WALK_STEPS: other or more presses.

mod all_drones;
mod auto_record;
mod back;
mod calls;
mod card;
mod dji;
mod drones;
mod hold;
mod over;
mod radio_wish;
mod remote;
mod settings;
mod web;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use home_pages::channels::Source;
use home_pages::first::{Focus, Line};
use home_pages::fleet::Craft;
use home_pages::home::{Place, Typed, Wish};
use home_pages::life::Life;
use home_pages::movie;
use home_pages::power::Do;
use home_pages::services::{Phase, Service, Tone};
use home_pages::slot;
use home_ui::{tg, Key, Screen};

use crate::receiver::CLOSES_WHEN_ARMED;
use crate::{App, Places};

/// More presses than this: it never gets there
const MOST: usize = 12;
const STEP_MS: i64 = 100;
const BOOT: &str = "11111111-2222-3333-4444-555555555555";
const FLEET: &str = "craft=none||mini\npaired=0|0|DJI123\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\ncraft=none||maxi\n";
const PAGES: [Place; 39] = [
    Place::Home,
    Place::Failed,
    Place::Add,
    Place::New,
    Place::Current,
    Place::Craft,
    Place::Delete,
    Place::Tile,
    Place::Channel,
    Place::Name,
    Place::Clips,
    Place::Clip,
    Place::ClipDelete,
    Place::Play,
    Place::PlayAsk,
    Place::Receivers,
    Place::Sharing,
    Place::System,
    Place::Group,
    Place::Part,
    Place::Service,
    Place::Status,
    Place::About,
    Place::Logs,
    Place::Log,
    Place::Power,
    Place::Sure,
    Place::Ground,
    Place::Osd,
    Place::Dji,
    Place::DjiPair,
    Place::DjiSettings,
    Place::Drone,
    Place::Controls,
    Place::Radio,
    Place::RadioDelete,
    Place::RadioKey,
    Place::Background,
    Place::VtxAsk,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Air {
    Armed,
    /// And nobody tells of the link
    ArmedUnknown,
    /// Linked, and nobody tells whether armed
    StateUnknown,
    NobodyKnows,
    Lost,
    Nothing,
}

const FLIES: [Air; 5] = [Air::Armed, Air::ArmedUnknown, Air::StateUnknown, Air::NobodyKnows, Air::Lost];

/// Made-up goggles, gone when it is dropped
struct World(PathBuf);

impl Drop for World {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn r5() -> Craft {
    Craft { source: Source::Analog, channel: "R5".into(), ..Craft::default() }
}

impl World {
    fn new() -> Self {
        let sim = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../home/sim");
        let w = Self(std::env::temp_dir().join(format!("home-test-{}-walk", std::process::id())));
        for dir in [
            "run/home",
            "run/radio",
            "data/home",
            "data/analog",
            "data/tinkerglass/run",
            "run/twotoz_analog",
            "run/fpvos",
            "run/open_ofdm",
            "vendor/tinkerglass/current",
        ] {
            fs::create_dir_all(w.0.join(dir)).unwrap();
        }
        for file in fs::read_dir(sim.join("installed")).unwrap().map(Result::unwrap) {
            fs::copy(file.path(), w.0.join("vendor/tinkerglass/current").join(file.file_name())).unwrap();
        }
        w.put("boot_id", &format!("{BOOT}\n"));
        assert!(Command::new("python3").arg(sim.join("card.py")).arg(w.0.join("DCIM")).status().unwrap().success());
        w
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.join(name), text).unwrap();
    }

    fn away(&self, name: &str) {
        let _ = fs::remove_file(self.0.join(name));
    }

    fn air(&self, a: Air) {
        ["run/radio/flying", "run/radio/dji", "run/radio/seen.dji"].iter().for_each(|f| self.away(f));
        if matches!(a, Air::Armed | Air::ArmedUnknown) {
            self.put("run/radio/flying", "1\n");
        }
        if matches!(a, Air::ArmedUnknown | Air::NobodyKnows) {
            return;
        }
        let linked = !matches!(a, Air::Lost | Air::Nothing);
        let (armed, lost, pid) = (if a == Air::Armed { 1 } else { -1 }, i32::from(a == Air::Lost), std::process::id());
        let link = i32::from(linked);
        self.put(
            "run/radio/dji",
            &format!("boot={BOOT}\npid={pid}\nlinked={link}\narmed={armed}\nlost={lost}\ntype=152\naircraft=Avata 2\nsignal=3\nat={}\n", tg::since_power_on()),
        );
        if linked {
            let seen = "seen id=DJI123 channel=- mhz=0 dbm=- age_ms=0 state=busy name=\nend=ok listened_ms=0\n";
            self.put("run/radio/seen.dji", &format!("boot={BOOT} seq=0 source=none\n{seen}"));
        }
    }

    /// Long after power-on
    fn fresh(&self, a: Air) -> App {
        ["run/radio/want", "run/radio/status"].iter().for_each(|f| self.away(f));
        self.put("run/radio/picture", &format!("boot={BOOT}\n")); // none so far
        self.put("data/home/aircraft", FLEET);
        self.air(a);
        let places = Places {
            root: self.0.clone(),
            boot: self.0.join("boot_id"),
            card: self.0.join("DCIM"),
            core: self.0.join("run/no-core"),
            player: self.0.join("no-player"),
            hides: false,
        };
        let mut app = App::new(places, Life::begin(), tg::now() + 100_000);
        app.begin();
        assert!(app.radio.is_some() && app.fleet.crafts.len() == 4 && !app.parts.list.is_empty());
        app
    }

    /// The same, one second on, and its question is answered
    fn calm(&self, a: Air) -> App {
        let mut app = self.fresh(a);
        later(&mut app, 1000);
        app.search.put_away();
        app
    }

    /// The request to the receivers, byte for byte
    fn want(&self) -> String {
        fs::read_to_string(self.0.join("run/radio/want")).unwrap_or_default()
    }

    /// A made-up Analog: it has the radio as long as this file is locked
    fn hold(&self) -> File {
        let lock = File::options().read(true).write(true).create(true).truncate(false).open(self.0.join("data/analog/service.lock")).unwrap();
        lock.try_lock().unwrap();
        lock
    }

    /// It was started from Home with nothing in the air, and its picture is there
    fn analog(&self) -> (App, File) {
        let mut app = self.fresh(Air::Nothing);
        later(&mut app, 1000);
        app.start(r5());
        later(&mut app, 6000);
        let lock = self.hold();
        later(&mut app, 500);
        self.put("run/radio/status", "source=analog\nchannel=R5\nmhz=5806\nvideo=1\nsignal=3\n");
        later(&mut app, 1500);
        assert!(app.is_running() && app.receive.running.source == Source::Analog && app.place == Place::Live, "{:?} {}", app.place, app.notice);
        (app, lock)
    }
}

fn later(app: &mut App, ms: i64) {
    for _ in 0..(ms + STEP_MS - 1) / STEP_MS {
        app.now += STEP_MS;
        app.press_tick(false);
        app.pressed_tick(false);
        app.tick();
    }
}

fn press(app: &mut App, key: Key) {
    app.key(key);
    later(app, STEP_MS);
}

/// The joystick is held on what it is on, and let go
fn hold_ok(app: &mut App) {
    app.key_down(Key::Ok);
    for _ in 0..8 {
        app.now += STEP_MS;
        app.pressed_tick(true);
    }
    app.key_held(None);
    later(app, STEP_MS);
}

fn picture(app: &App) -> bool {
    app.quit || (app.place == Place::Live && !app.search.is_open())
}

/// Back, and nothing else, until DJI's picture is there: how many
fn backs(app: &mut App, how: &str) -> usize {
    let from = app.place;
    for n in 0..MOST {
        if picture(app) {
            return n;
        }
        press(app, Key::Back);
        later(app, 600);
    }
    panic!("{how}: Back never leads to the picture from {from:?}, it ends on {:?}", app.place);
}

/// As if it had been opened over the deepest page that leads to it; what it is about is made up
fn put_on(app: &mut App, place: Place, at: usize) {
    app.receive.wanted = r5();
    app.receiver = Source::Analog;
    match place {
        Place::Name => {
            app.open_settings();
            app.enter(Place::Part, 0);
            app.grant(Wish::Type { title: "Name".into(), text: "x".into(), key: "key".into(), most: 10, typed: Typed::Part });
        }
        Place::Channel | Place::Ground | Place::Play | Place::PlayAsk | Place::Failed | Place::Home => app.go(place, 0),
        Place::Status => app.open_settings(),
        Place::Drone => {
            app.open_settings();
            app.section(place, at);
        }
        place if (Place::Receivers as i32..Place::Ground as i32).contains(&(place as i32)) => {
            app.open_settings();
            app.enter(place, at);
        }
        place => app.enter(place, at),
    }
}

/// The most presses it took, and from where
fn every_page(w: &World, a: Air) -> (usize, Place) {
    let mut most = (0, Place::Home);
    for place in PAGES {
        for question in [None, Some(false), Some(true)] {
            let mut app = w.calm(a);
            put_on(&mut app, place, usize::from(place == Place::Sure));
            if let Some(who) = question {
                app.search.opened(who, app.now - 2000);
            }
            let (was, how) = (w.want(), format!("{a:?}, question {question:?}"));
            let n = backs(&mut app, &how);
            most = if n > most.0 { (n, place) } else { most };
            assert_eq!(was, w.want(), "{how}: {place:?}: the radio was asked for");
        }
    }
    most
}

/// DJI is chosen while it has the radio: gone at once, and nothing is asked of the switch. By its tile and by its aircraft
fn chosen(w: &World, a: Air) {
    for way in 0..3 {
        let mut app = w.calm(a);
        let was = w.want();
        app.focus = Focus { line: if way == 0 { Line::Receiver } else { Line::Craft }, ..Focus::default() };
        if way == 2 {
            app.start(Craft { name: "maxi".into(), ..Craft::default() });
        } else {
            app.key(Key::Ok);
            app.tile_let_go();
        }
        assert!(picture(&app) && app.receive.running.source == Source::Dji, "{a:?}, {way}: {:?} {}", app.place, app.notice);
        later(&mut app, 3000);
        assert!(picture(&app), "{a:?}, {way}: it came back over the picture: {:?}", app.place);
        assert_eq!(was, w.want(), "{a:?}, {way}: the radio was asked for");
    }
}

/// The same numbers each time (Lehmer)
struct Dice(u64);

impl Dice {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0 * 48_271 % 0x7fff_ffff;
        self.0 as usize % n
    }
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |n| n.parse().unwrap())
}

/// Whatever is pressed: Back leads out, and the radio is never asked for. Every so often from where it has got to
fn anything(w: &World, a: Air) {
    const KEYS: [Key; 11] = [Key::Up, Key::Down, Key::Down, Key::Left, Key::Right, Key::Right, Key::Ok, Key::Ok, Key::Ok, Key::Ok, Key::Back];
    let mut app = w.fresh(a);
    let mut dice = Dice(number("WALK_SEED", 1));
    let (mut key, mut n, mut seen) = (Key::Ok, 0, Vec::new());
    for _ in 0..number("WALK_STEPS", 20_000) {
        if picture(&app) {
            app.quit = false;
            app.go(Place::Home, 0);
        }
        if dice.below(5) < 2 {
            key = KEYS[dice.below(KEYS.len())]; // else the same again: down a long list
        }
        if key == Key::Ok && app.place == Place::Home && dice.below(2) == 0 {
            hold_ok(&mut app); // the way to a drone's own pages
        } else {
            press(&mut app, key);
        }
        app.program = None; // a program with a page of its own has its own Back
        if !seen.contains(&app.place) {
            seen.push(app.place);
        }
        n += 1;
        if n < 5 + dice.below(200) {
            continue;
        }
        n = 0;
        let from = app.place;
        backs(&mut app, &format!("{a:?}"));
        assert_eq!(w.want(), "", "{a:?}: the radio was asked for, from {from:?}");
    }
    println!("{a:?}: went through {seen:?}");
    assert!(seen.len() > 18, "it hardly went anywhere: {seen:?}");
}

fn gone_or_home(app: &App) -> bool {
    app.place == Place::Home || (CLOSES_WHEN_ARMED && picture(app))
}

/// It is armed while a receiver starts, or while a question about a receiver is open: neither stays over the picture
fn starts(w: &World) {
    let mut app = w.fresh(Air::Nothing);
    later(&mut app, 1000);
    app.start(r5());
    assert_eq!(app.place, Place::Starting);
    w.air(Air::Armed);
    later(&mut app, 1500);
    assert!(gone_or_home(&app), "armed while it starts: {:?} is in the way", app.place);
    backs(&mut app, "armed while it starts");
    for place in [Place::Ground, Place::Failed, Place::PlayAsk, Place::Play, Place::Sure] {
        let mut app = w.fresh(Air::Armed);
        put_on(&mut app, place, 1);
        later(&mut app, 300);
        assert_ne!(app.place, place, "armed: it stays");
    }
}

fn out(app: &mut App, how: &str) {
    assert!(!app.receive.receives(), "{how}: a receiver still runs");
    backs(app, how);
    later(app, 5000);
    assert!(picture(app), "{how}: it came back over the picture: {:?}", app.place);
}

/// A receiver has ended, and an aircraft is armed: stopped by the user, crashed, never started. And the storage is full
fn after_a_receiver(w: &World) {
    let (mut app, lock) = w.analog();
    app.go(Place::Home, 0);
    app.stop(); // as Back held there
    later(&mut app, 300);
    assert!(app.receive.still_ends(), "it is not being stopped: {}", app.notice);
    w.air(Air::Armed);
    press(&mut app, Key::Back); // before it has let go
    assert!(picture(&app), "stopping: {:?}", app.place);
    drop(lock);
    later(&mut app, 6000);
    out(&mut app, "stopped");

    let (mut app, lock) = w.analog();
    w.air(Air::Armed);
    drop(lock); // not brought back over an armed aircraft
    later(&mut app, 1000);
    out(&mut app, "crashed");

    let mut app = w.fresh(Air::Nothing);
    later(&mut app, 1000);
    app.start(r5());
    later(&mut app, 60_000);
    assert_eq!(app.place, Place::Failed);
    w.air(Air::Armed);
    later(&mut app, 300);
    assert!(gone_or_home(&app), "never started: {:?} is in the way", app.place);
    out(&mut app, "never started");

    let mut app = w.calm(Air::StateUnknown);
    let lock = w.hold(); // one that nobody knows of has the radio: it has to go first
    let (here, there) = (w.0.join("run/radio"), w.0.join("run/radio.away"));
    fs::rename(&here, &there).unwrap();
    app.start(Craft::default());
    assert!(picture(&app), "nothing can be written: DJI chosen: {:?} {}", app.place, app.notice);
    fs::rename(&there, &here).unwrap();
    drop(lock);
}

/// Held Back does the same; told to stop, which looks like two of them at once, Home still ends
fn held(w: &World) {
    let mut app = w.fresh(Air::Armed);
    later(&mut app, 1000);
    app.go(Place::Home, 0);
    app.key(Key::Exit);
    later(&mut app, 1000);
    assert!(picture(&app) && !app.quit, "Back held: {:?}", app.place);
    for (a, held) in [(Air::Nothing, true), (Air::Armed, true), (Air::Nothing, false), (Air::Armed, false)] {
        let mut app = w.fresh(a);
        later(&mut app, 1000);
        app.go(Place::Home, 0);
        app.screen = Screen::unseen(c"home"); // says EXIT for ever, as the toolkit does that was told to stop
        assert!(app.screen.is_some());
        if held {
            app.key(Key::Exit); // once is enough: however long the next picture takes
        } else {
            app.hide(); // told just before it goes out of the way
        }
        assert!(app.quit, "told to stop, it goes on: {a:?}, {held}");
    }
}

/// A page stays when the aircraft is armed, or Home goes, once: opened again it stays
fn by_itself(w: &World) {
    for settings in [false, true] {
        let mut app = w.calm(Air::StateUnknown);
        if settings {
            app.open_settings();
        }
        w.air(Air::Armed);
        later(&mut app, 1000);
        assert_eq!(picture(&app), CLOSES_WHEN_ARMED, "armed now, on {:?}", app.place);
        app.go(Place::Home, 0);
        later(&mut app, 1000);
        assert_eq!(app.place, Place::Home, "opened in flight, it went away again");
    }
}

/// Back or Left over the picture, at that time; core.display starts another Home, which asks this one. Whether it opens
fn asked_at(app: &mut App, ms: i64, what: &str) -> bool {
    fs::write(app.places.show(), what).unwrap();
    app.now = ms;
    app.screen_step();
    assert!(!app.places.show().exists(), "a press waits for later");
    app.place != Place::Live
}

/// Home over DJI's picture, and it goes. When
fn closes(app: &mut App) -> i64 {
    later(app, 1000);
    app.search.put_away();
    app.act(|r, _, t, _| r.show_hidden(t));
    app.places.hides = true;
    app.screen = Screen::unseen(c"home");
    app.next.screen = i64::MAX; // without a window here
    app.screen_step();
    assert!(app.screen.is_none(), "it is still there");
    app.now
}

/// Closed in flight: Back is quiet for a second, and only then
fn quiet_second(w: &World) {
    for a in [Air::Armed, Air::Nothing] {
        for step in (7..400).step_by(31) {
            let mut app = w.fresh(a);
            let closed = closes(&mut app);
            let opened = (step..1000).step_by(step as usize).any(|ms| asked_at(&mut app, closed + ms, ""));
            assert_eq!(opened, a != Air::Armed, "a press each {step} ms");
            assert!(opened || asked_at(&mut app, closed + 1000, ""), "after a second Back is still dead");
        }
    }
    let mut app = w.fresh(Air::Armed);
    let closed = closes(&mut app);
    w.air(Air::Nothing);
    assert!(asked_at(&mut app, closed + 300, ""), "landed and disarmed: Back is dead");
}

/// Nothing in the air for sure: as ever, Back stays on the first page
fn nothing_there(w: &World) {
    let mut app = w.fresh(Air::Nothing);
    later(&mut app, 1000);
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home);
}

/// A receiver of ours runs: Back never leaves for DJI's picture, which is not there, and nothing stops the receiver while armed
fn receiver_runs(w: &World) {
    let (mut app, _lock) = w.analog();
    app.key(Key::Back);
    later(&mut app, 1000);
    w.air(Air::Armed);
    later(&mut app, 1000);
    let was = w.want();
    app.key(Key::Back);
    assert_eq!(app.place, Place::Live);
    app.key(Key::Back);
    assert!(app.is_running() && was == w.want(), "a receiver was stopped while armed");
    assert_eq!(app.place, Place::Home, "armed: a second press is only a second press");
    app.focus = Focus { line: Line::Receiver, at: 0, ..app.focus };
    app.key(Key::Ok); // DJI's tile: refused, it says why
    app.tile_let_go();
    assert!(app.receive.running.source == Source::Analog && was == w.want() && !app.notice.is_empty(), "switched away from a receiver that runs");
    app.focus.at = 1;
    app.key(Key::Ok); // its own tile: its picture
    app.tile_let_go();
    assert!(app.place == Place::Live && app.receive.running.source == Source::Analog, "the way to the receiver's picture");
}

/// Never switched off while armed; and a loss while the question stands is asked about, too. Nobody is here who could do it
fn power_in_the_air(w: &World) {
    const ARMED: &str = "Drone armed. Disarm first";
    const TRIED: &str = "Power-off failed";
    let cases =
        [(Air::Nothing, Air::Armed, ARMED), (Air::ArmedUnknown, Air::ArmedUnknown, ARMED), (Air::Nothing, Air::Lost, ""), (Air::Lost, Air::Lost, TRIED)];
    for (before, after, said) in cases {
        let mut app = w.fresh(before);
        app.ask_power(Do::Off);
        w.air(after);
        app.power(Do::Off);
        assert_eq!((app.notice.as_str(), app.place == Place::Sure), (said, said.is_empty()), "{before:?}, then {after:?}");
    }
}

/// The recorder writes the same names whatever has the radio
fn who_recorded_what(w: &World) {
    let record = |n: i32| {
        let file = w.0.join(format!("DCIM/100MEDIA/DJI_{n:04}.MOV"));
        fs::copy(w.0.join("DCIM/100MEDIA/DJI_0101.MOV"), &file).unwrap();
        // its time is when it ends: it begins a moment after this turn
        let ends = SystemTime::now() + Duration::from_secs(6) + Duration::from_millis(movie::read(&file).ms as u64);
        File::options().write(true).open(file).unwrap().set_modified(ends).unwrap();
    };
    let mut app = w.fresh(Air::StateUnknown);
    later(&mut app, 1000);
    record(111);
    app.look_at_card();
    drop(app);
    let (mut app, lock) = w.analog();
    record(112);
    app.look_at_card();
    let said = |name: &str| {
        let r = &app.recordings;
        let i = r.clips.list.iter().position(|c| c.name.ends_with(name)).unwrap();
        r.by.said(&r.clips.list[i], &r.movie(&app.places.card, i))
    };
    let all = ["DJI_0107.MOV", "DJI_0111.MOV", "DJI_0112.MOV", "OFDM_0001.cells"].map(said);
    assert_eq!(all.each_ref().map(Option::as_deref), [None, Some("Avata 2"), Some("Analog"), Some("HDZero")]);
    later(&mut app, 2000);
    assert_eq!(called(w), ["DJI_0111.MOV", "DJI_0112.MOV"], "while the receiver runs");
    drop((app, lock));
    named(w);
}

fn called(w: &World) -> Vec<String> {
    let names = fs::read_dir(w.0.join("DCIM/100MEDIA")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
    let mut all: Vec<_> = names.filter(|n| n.contains("Analog") || n.starts_with("DJI_011")).collect();
    all.sort();
    all
}

/// Home starts again, and nothing has the radio: that one gets a name and subtitles, the drone's and all from before keep theirs
fn named(w: &World) {
    let mut app = w.calm(Air::Nothing);
    later(&mut app, 2000);
    assert_eq!(called(w), ["DJI_0111.MOV", "DJI_0112.MOV"], "the goggles do not have the card");
    fs::create_dir_all(w.0.join("proc")).unwrap();
    w.put("proc/mounts", &format!("x {} exfat rw 0 0\n", slot::CARD));
    for _ in 0..300 {
        later(&mut app, 200);
        if called(w).len() == 3 {
            break;
        }
    }
    let all = called(w);
    let is_right = all.len() == 3 && all[0].ends_with(" Analog R5.MOV") && all[1].ends_with(" Analog R5.srt") && all[2] == "DJI_0111.MOV";
    assert!(is_right, "{all:?} {:?}", app.receive.doing);
    let text = fs::read_to_string(w.0.join("DCIM/100MEDIA").join(&all[1])).unwrap();
    assert!(text.contains("  Analog R5\n") && text.starts_with("1\n00:00:00,000 --> 00:00:01,000\n"));
    later(&mut app, 1000);
    w.away("proc/mounts");
    assert!(!w.0.join("data/home/naming").exists() && !w.0.join("data/home/flight").exists());
}

/// What was in Drone Setup goes while the page is open: Settings goes on, and Back leaves it as always
fn nothing_for_a_drone(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.open_settings();
    app.core.now.list = vec![Service { id: "betaflight".into(), ..Service::default() }];
    app.section(Place::Drone, 0);
    app.read_ahead();
    assert_eq!(app.place, Place::Drone);
    app.core.now.list.clear();
    app.parts.list.retain(|p| p.id != "bfconfig");
    app.read_ahead();
    assert_eq!(app.place, Place::Receivers);
    app.rail = true;
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home);
}

/// What a service says goes when it is over; what is said by something else stays
fn news_that_are_over(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let network = |tone, text: &str| Service { id: "network".into(), name: "Network".into(), phase: Phase::On, tone, text: text.into(), ..Service::default() };
    let lost = network(Tone::Warning, "Not connected");
    let back = network(Tone::Good, "Connected");
    app.core.now.list = vec![lost.clone()];
    app.tell_news();
    assert_eq!(app.notice, "Network: Not connected");
    app.core.now.list = vec![back.clone()];
    app.tell_news();
    assert_eq!(app.notice, "");
    app.core.now.list = vec![lost];
    app.tell_news();
    app.say("The video is ready");
    app.core.now.list = vec![back];
    app.tell_news();
    assert_eq!(app.notice, "The video is ready");
}

/// A short press plays when the joystick is let go; a long one opens the recording's page. Directions go on while they are held
fn the_gallery(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.enter(Place::Clips, 0);
    app.look_at_card();
    let n = app.recordings.clips.list.len();
    assert!(n > 3);
    let wait = |app: &mut App, ms: i64, held: Option<Key>| {
        for _ in 0..ms / 20 {
            app.now += 20;
            app.key_held(held);
            app.press_tick(held == Some(Key::Ok));
        }
    };
    // nobody has told yet that a press is let go: it plays by itself, and two are as a long one
    app.key_down(Key::Ok);
    wait(&mut app, 100, Some(Key::Ok));
    app.key_down(Key::Ok);
    assert_eq!((app.place, app.at), (Place::Clip, 0));
    press(&mut app, Key::Back);
    app.key_down(Key::Ok);
    wait(&mut app, 480, Some(Key::Ok));
    assert_eq!(app.place, Place::Clips);
    wait(&mut app, 60, Some(Key::Ok));
    assert!(app.place == Place::Play || !app.notice.is_empty(), "a press must play");
    if app.place == Place::Play {
        press(&mut app, Key::Back);
    }
    assert_eq!(app.place, Place::Clips);
    app.lets_go[1].look(None);
    app.key_down(Key::Ok);
    wait(&mut app, 480, Some(Key::Ok));
    assert_eq!(app.place, Place::Clips);
    wait(&mut app, 40, Some(Key::Ok));
    assert_eq!((app.place, app.at), (Place::Clip, 0));
    wait(&mut app, 2000, Some(Key::Ok));
    assert_eq!(app.place, Place::Clip, "what is still held presses nothing there");
    press(&mut app, Key::Back);
    app.key_down(Key::Right);
    wait(&mut app, 380, Some(Key::Right));
    assert_eq!((app.place, app.sel), (Place::Clips, 1));
    wait(&mut app, 60_000, Some(Key::Right));
    assert_eq!(app.sel as usize, n - 1);
    app.key_down(Key::Ok);
    app.key_down(Key::Left); // it slipped: neither plays nor opens
    wait(&mut app, 1000, None);
    assert_eq!((app.place, app.sel as usize), (Place::Clips, n - 2));
    app.key_down(Key::Ok);
    wait(&mut app, 100, Some(Key::Ok));
    wait(&mut app, 20, None);
    assert_ne!(app.place, Place::Clip);
    assert!(app.place == Place::Play || !app.notice.is_empty(), "{:?}", app.place);
}

/// The computer takes the card: what was on it is not told any more, and is read again when it is back
fn the_card_goes(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let folders = ["DCIM", "OpenOFDM"].map(|name| (w.0.join(name), w.0.join(format!("{name}.away"))));
    app.look_at_card();
    let n = app.recordings.clips.list.len();
    folders.iter().for_each(|(card, away)| fs::rename(card, away).unwrap());
    app.recordings.slot.is = slot::Is::Ready; // the next look finds no card
    later(&mut app, 3000);
    assert_eq!((n > 3, app.recordings.clips.list.len()), (true, 0));
    folders.iter().for_each(|(card, away)| fs::rename(away, card).unwrap());
    app.look_at_card();
    assert_eq!(app.recordings.clips.list.len(), n);
}

/// The joystick is held on a tile: never a start, whether letting go of it is told or not; and a tile that is moved does not stay so
fn tiles(w: &World) {
    let on = |line: Line, told: bool| {
        let mut app = w.fresh(Air::Nothing);
        later(&mut app, 1000);
        app.focus = Focus { line, at: 1, ..Focus::default() };
        if told {
            app.key_down(Key::Right);
            app.key_held(None);
            app.key_down(Key::Left);
            app.key_held(None);
        }
        app.key_down(Key::Ok);
        assert_eq!((app.place, w.want()), (Place::Home, String::new()), "it starts before it is let go");
        app
    };
    let hold = |app: &mut App, ms: i64| {
        for _ in 0..ms / STEP_MS {
            app.now += STEP_MS;
            app.pressed_tick(true);
        }
    };
    for line in [Line::Craft, Line::Receiver] {
        for told in [false, true] {
            let mut app = on(line, told);
            hold(&mut app, 400);
            assert_eq!(app.place, Place::Home, "{line:?}: too short");
            hold(&mut app, 200);
            assert_eq!((app.place, w.want()), (Place::Tile, String::new()), "{line:?}, {told}");
            app.key(Key::Ok); // "Move"
            assert!(app.place == Place::Home && app.focus.lifted.is_some_and(|l| l.from == 1));
            app.key(Key::Right);
            app.go(Place::Starting, 0);
            assert_eq!((app.focus.lifted, app.focus.at), (None, 1), "it stays lifted");
        }
    }
    // the tile before it goes in that moment: its neighbour is not what was pressed
    for held in [false, true] {
        for line in [Line::Craft, Line::Receiver] {
            let mut app = on(line, true);
            match line {
                Line::Craft => app.fleet.crafts.rotate_left(1),
                _ => app.fleet.order.rotate_left(1),
            }
            app.now += STEP_MS;
            app.pressed_tick(held);
            hold(&mut app, 600);
            assert_eq!((app.place, w.want(), app.pressed.is_some()), (Place::Home, String::new(), false), "{line:?}: another one than the one pressed");
        }
    }
    // it says nothing of letting go: twice in place of long, and once starts it a moment later
    let mut app = on(Line::Craft, false);
    app.key_down(Key::Ok);
    assert_eq!((app.place, w.want()), (Place::Tile, String::new()));
    let mut app = on(Line::Craft, true);
    app.key_held(None);
    app.now += STEP_MS;
    app.pressed_tick(false);
    assert_ne!(app.place, Place::Home, "let go, and it does not start");
}

#[test]
fn the_picture_is_never_far() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    for a in FLIES {
        let (n, from) = every_page(&w, a);
        println!("{a:?}: at most {n} presses of Back, from {from:?}");
        chosen(&w, a);
    }
    settings::are_there_from_the_start(&w);
    starts(&w);
    after_a_receiver(&w);
    held(&w);
    by_itself(&w);
    nothing_there(&w);
    quiet_second(&w);
    crate::backdrop::tests::it_steps_back(w.calm(Air::Nothing), &w.calm(Air::Lost));
    receiver_runs(&w);
    auto_record::all(&w);
    over::all(&w);
    hold::all(&w);
    drones::all(&w);
    all_drones::all(&w);
    tiles(&w);
    dji::screen(&w);
    web::from_the_browser(&w);
    remote::all(&w);
    calls::all(&w);
    radio_wish::all(&w);
    back::pressed(&w);
    back::held(&w);
    back::held_and_nobody_asks(&w);
    back::held_somewhere_else(&w);
    back::held_in_a_panel(&w);
    back::armed_meanwhile(&w);
    back::the_question(&w);
    back::the_channels(&w);
    power_in_the_air(&w);
    who_recorded_what(&w);
    nothing_for_a_drone(&w);
    news_that_are_over(&w);
    the_gallery(&w);
    the_card_goes(&w);
    card::taken(&w);
    card::over_usb(&w);
    anything(&w, Air::Armed);
    anything(&w, Air::ArmedUnknown);
}
