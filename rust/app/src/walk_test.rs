//! With a DJI aircraft in the air its picture is never more than a few presses of Back away, whatever Home shows, and nothing on the
//! way touches the radio. Home itself is in here, with its real keys and ticks, without a screen. All in one test: TG_ROOT counts for
//! the whole process. WALK_SEED, WALK_STEPS: other or more presses.

mod all_drones;
mod auto_record;
mod back;
mod calls;
mod card;
mod confirmed;
mod cover;
mod deletes;
mod dji;
mod dji_off;
mod draws;
mod drone_values;
mod drones;
mod held_web;
mod hold;
mod home_hold;
mod lost;
mod missing;
mod outside;
mod over;
mod photo;
mod pressed;
mod radio_wish;
pub(crate) mod redraw;
mod remote;
mod remote_dji;
mod ring;
mod see_through;
mod settings;
mod slow_storage;
mod start_on;
mod still;
mod top;
mod unreadable;
mod volts;
mod web;
mod web_beside;
mod web_buttons;
mod web_password;

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use home_pages::channels::Source;
use home_pages::field::{Field, Kind};
use home_pages::first::{Focus, Line};
use home_pages::fleet::Craft;
use home_pages::home::{Place, Typed, Wish};
use home_pages::life::Life;
use home_pages::movie;
use home_pages::parts::Part;
use home_pages::power::Do;
use home_pages::receive::Doing;
use home_pages::services::{Phase, Service, Tone};
use home_pages::{gallery, slot};
use home_ui::{tg, Key, Screen};

use crate::receiver::CLOSES_WHEN_ARMED;
use crate::{App, Places};

/// More presses than this: it never gets there
const MOST: usize = 12;
const STEP_MS: i64 = 100;
const BOOT: &str = "11111111-2222-3333-4444-555555555555";
const FLEET: &str = "craft=none||mini\npaired=0|0|DJI123\ncraft=analog|R5|Swift 75\ncraft=fpvos|CH 15|Martin\ncraft=none||maxi\n";
const PAGES: [Place; 46] = [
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
    Place::Picture,
    Place::Crop,
    Place::Shoot,
    Place::Osd,
    Place::Dji,
    Place::DjiPair,
    Place::DjiSettings,
    Place::Drone,
    Place::Radio,
    Place::RadioDelete,
    Place::RadioKey,
    Place::Background,
    Place::VtxAsk,
    Place::Region,
    Place::RegionAsk,
    Place::Advanced,
    Place::Plugins,
    Place::Afresh,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Air {
    Armed,
    /// And nobody tells of the link
    ArmedUnknown,
    /// Linked, and nobody tells whether armed
    StateUnknown,
    NobodyKnows,
    /// Armed when it was lost
    Lost,
    /// Lost, and nobody knows whether it was armed
    Gone,
    /// Linked, motors not reported, and then no answer
    Silent,
    Nothing,
}

const FLIES: [Air; 5] = [Air::Armed, Air::ArmedUnknown, Air::StateUnknown, Air::Silent, Air::Lost];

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
            "run/menu",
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
        let linked = !matches!(a, Air::Lost | Air::Gone | Air::Silent | Air::Nothing);
        let (armed, lost, pid) = (if a == Air::Armed { 1 } else { -1 }, i32::from(matches!(a, Air::Lost | Air::Gone | Air::Silent)), std::process::id());
        let (link, aloft) = (if a == Air::Silent { -1 } else { i32::from(linked) }, i32::from(a == Air::Lost));
        let was = if a == Air::Silent { "was=1\n" } else { "" };
        self.put(
            "run/radio/dji",
            &format!(
                "boot={BOOT}\npid={pid}\nlinked={link}\narmed={armed}\nlost={lost}\naloft={aloft}\ntype=152\naircraft=Avata 2\nsignal=3\n{was}at={}\n",
                tg::since_power_on()
            ),
        );
        if linked {
            let seen = "seen id=DJI123 channel=- mhz=0 dbm=- age_ms=0 state=busy name=\nend=ok listened_ms=0\n";
            self.put("run/radio/seen.dji", &format!("boot={BOOT} seq=0 source=none\n{seen}"));
        }
    }

    /// Long after power-on
    fn fresh(&self, a: Air) -> App {
        ["run/radio/want", "run/radio/status"].iter().for_each(|f| self.away(f));
        self.put("data/home/aircraft", FLEET);
        self.air(a);
        let places = Places {
            root: self.0.clone(),
            boot: self.0.join("boot_id"),
            card: self.0.join("DCIM"),
            core: self.0.join("run/no-core"),
            player: self.0.join("no-player"),
            hides: false,
            camera: None,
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
        self.receives(self.fresh(Air::Nothing), r5(), "analog", "data/analog/service.lock")
    }

    /// `engine`: the receiver's name in the files, `lock`: what a made-up one has locked while it has the radio
    fn receives(&self, mut app: App, craft: Craft, engine: &str, lock: &str) -> (App, File) {
        let (source, channel) = (craft.source, craft.channel.clone());
        later(&mut app, 1000);
        app.start(craft);
        later(&mut app, 6000);
        let lock = File::options().read(true).write(true).create(true).truncate(false).open(self.0.join(lock)).unwrap();
        lock.try_lock().unwrap();
        later(&mut app, 500);
        self.put("run/radio/status", &format!("source={engine}\nchannel={channel}\nvideo=1\nsignal=3\n"));
        later(&mut app, 1500);
        assert!(app.is_running() && app.receive.running.source == source && app.place == Place::Live, "{:?} {}", app.place, app.notice);
        (app, lock)
    }
}

fn later(app: &mut App, ms: i64) {
    for _ in 0..(ms + STEP_MS - 1) / STEP_MS {
        app.now += STEP_MS;
        app.press_tick(false);
        app.pressed_tick(false);
        app.tick();
        looked(app);
    }
}

/// The time here is made up: the look at the card has ended before the next step
fn looked(app: &App) {
    while app.recordings.looking.as_ref().is_some_and(|l| !l.has_ended()) {
        std::thread::sleep(std::time::Duration::from_micros(100));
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
            app.grant(Wish::Type { title: "Name".into(), text: "x".into(), key: "key".into(), most: 10, typed: Typed::Part(0) });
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
    // where any dice lead. How many more it finds is chance: that each page has its way is in home-pages (list/reach_test.rs)
    let sure = [Place::Tile, Place::Live, Place::Clips, Place::New, Place::Channel, Place::Status, Place::Receivers, Place::Osd, Place::Sharing, Place::Group];
    // Drone Setup is no section while Betaflight setup is left out
    let drone = app.with_home(home_pages::sections::of).into_iter().map(|(_, place, _)| place).filter(|p| *p == Place::Drone);
    let missed: Vec<_> = sure.into_iter().chain([Place::General, Place::Power]).chain(drone).filter(|p| !seen.contains(p)).collect();
    assert!(missed.is_empty(), "it never came to {missed:?}: {seen:?}");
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

/// "Restart screen": nothing of ours may have the radio, and nothing records. DJI's own link is no receiver to stop. Nobody is here who could do it
fn plugins_restart(w: &World) {
    const TRIED: &str = "Restart failed";
    let said = |app: &mut App| {
        app.ask_power(Do::Plugins);
        app.power(Do::Plugins);
        app.notice.clone()
    };
    let mut app = w.fresh(Air::Nothing);
    assert_eq!(said(&mut app), TRIED);
    (app.receive.doing, app.receive.running.source) = (Doing::Running, Source::Dji);
    assert!(app.is_running());
    assert_eq!(said(&mut app), TRIED, "DJI's own link");
    for doing in [Doing::Scanning, Doing::Looking] {
        let mut app = w.fresh(Air::Nothing);
        app.receive.doing = doing;
        assert_eq!(said(&mut app), "Stop the receiver first", "{doing:?}");
    }
    let mut app = w.fresh(Air::Nothing);
    w.put("run/radio/recording", &format!("boot={BOOT}\nsource=dji\non=1\nsince=1\n"));
    assert_eq!(said(&mut app), "Stop recording first");
    w.away("run/radio/recording");
    drop(app);
    let (mut app, _lock) = w.analog();
    assert_eq!(said(&mut app), "Stop the receiver first");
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
    assert_eq!((app.place, app.at), (Place::Service, 0), "all that was in it");
    app.core.now.list.clear();
    app.parts.list.retain(|p| p.id != "bfconfig");
    app.read_ahead();
    assert_eq!(app.place, Place::Sharing, "it says whether the core has stopped");
    app.section(Place::Drone, 0);
    app.read_ahead();
    assert_eq!(app.place, Place::Receivers);
    app.rail = true;
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home);
}

/// A link to a page whose only row has moved up: the page above, with the joystick on that row. It is saved where it was, and Back
/// goes to the link
fn a_page_that_moved_up(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let of = |key: &str| Field { kind: Kind::Text, key: key.into(), label: key.into(), live: true, ..Field::default() };
    app.parts.list.push(Part { id: "lamp".into(), name: "Lamp".into(), fields: vec![of("Callsign")], ..Part::default() });
    let lamp = app.parts.list.len() - 1;
    app.open_settings();
    app.grant(Wish::OpenPart(lamp));
    app.draw();
    let nav = app.nav();
    let (title, label, ..) = app.with_home(|h| home_pages::list::tells(h, &nav));
    assert_eq!((&*title, &*label), ("General", "Lamp: Callsign"));
    press(&mut app, Key::Ok);
    assert!(matches!(&app.typed, Some((Typed::Part(part), key)) if *part == lamp && key == "Callsign"));
    press(&mut app, Key::Back);
    app.draw();
    let nav = app.nav();
    assert_eq!((app.place, app.with_home(|h| home_pages::list::tells(h, &nav)).1), (Place::General, "Lamp: Callsign".into()));
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Status);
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
    the_setting_above_the_recordings(w);
}

/// Auto-record: Up from the first line, not while Up is held; without a card, too
fn the_setting_above_the_recordings(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.enter(Place::Clips, 0);
    app.look_at_card();
    app.sel = 1;
    let was = app.fleet.record;
    assert!(!app.goes_on(Key::Up));
    press(&mut app, Key::Up);
    assert_eq!((app.place, app.sel), (Place::Clips, gallery::SETTING));
    press(&mut app, Key::Up);
    app.look_at_card();
    assert_eq!((app.sel, app.fleet.record), (gallery::SETTING, was));
    assert!(app.here_text().contains("label=Auto-record, all receivers"));
    press(&mut app, Key::Right);
    assert_ne!(app.fleet.record.all, was.all);
    press(&mut app, Key::Left);
    assert_eq!(app.fleet.record.all, was.all);
    press(&mut app, Key::Ok);
    app.press_tick(false);
    assert_eq!((app.place, app.sel, app.fleet.record.all == was.all), (Place::Clips, gallery::SETTING, false), "it plays nothing");
    press(&mut app, Key::Left);
    press(&mut app, Key::Down);
    assert_eq!(app.sel, 0);
    // no card: nothing else can be in focus
    app.recordings.clips.list.clear();
    press(&mut app, Key::Up);
    press(&mut app, Key::Right);
    assert_eq!((app.sel, app.fleet.record.all == was.all), (gallery::SETTING, false));
    press(&mut app, Key::Left);
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home);
}

/// A service that was switched off on its page keeps its row in Status until Settings goes to Status anew
fn status_stands_still(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let service = |id: &str, phase| Service { id: id.into(), name: id.into(), phase, ..Service::default() };
    app.core.now.list = vec![service("a", Phase::On), service("b", Phase::On)];
    app.open_settings();
    app.read_ahead();
    let names = |app: &App| app.on_status.iter().map(|(_, name)| name.clone()).take(2).collect::<Vec<_>>();
    assert_eq!(names(&app), ["a", "b"]);
    app.grant(Wish::Enter(Place::Service, 0));
    app.core.now.list[0].phase = Phase::Off;
    press(&mut app, Key::Back);
    app.read_ahead();
    assert_eq!((app.place, names(&app)), (Place::Status, vec!["a".to_string(), "b".into()]));
    app.section(Place::Receivers, 0);
    app.section(Place::Status, 0);
    app.read_ahead();
    assert_eq!(names(&app)[0], "b");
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

/// By itself, too: what is deleted is gone
#[test]
fn a_recording_goes_only_by_a_press() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    deletes::only_by_a_press(&w);
    home_hold::all(&w);
    draws::a_recording_goes_by_a_press(&w);
    confirmed::all(&w);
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
    draws::change_nothing(&w);
    draws::a_recording_goes_by_a_press(&w);
    still::a_recording_that_is_being_made(&w);
    still::on_its_own_page(&w);
    still::two_at_once(&w);
    still::the_clock_jumps(&w);
    outside::files_come_and_go(&w);
    confirmed::all(&w);
    settings::are_there_from_the_start(&w);
    starts(&w);
    after_a_receiver(&w);
    held(&w);
    by_itself(&w);
    nothing_there(&w);
    quiet_second(&w);
    crate::backdrop::tests::it_is_let_go(w.calm(Air::Nothing));
    receiver_runs(&w);
    auto_record::all(&w);
    volts::all(&w);
    over::all(&w);
    top::all(&w);
    over::waits_for_the_front_camera(&w);
    hold::all(&w);
    drones::all(&w);
    drone_values::all(&w);
    unreadable::all(&w);
    missing::all(&w);
    photo::all(&w);
    held_web::all(&w);
    all_drones::all(&w);
    dji_off::all(&w);
    tiles(&w);
    dji::screen(&w);
    web::from_the_browser(&w);
    web_buttons::as_the_buttons(&w);
    web_buttons::a_draft_each(&w);
    web_buttons::added_by_its_own_name(&w);
    web_buttons::on_the_goggles(&w);
    web_buttons::a_password_is_typed_hidden(&w);
    web::sharing_beside_a_receiver(&w);
    web::the_region(&w);
    web_beside::all(&w);
    web_password::all(&w);
    remote::all(&w);
    remote_dji::all(&w);
    calls::all(&w);
    radio_wish::all(&w);
    start_on::all(&w);
    back::pressed(&w);
    back::held(&w);
    back::held_and_nobody_asks(&w);
    back::held_somewhere_else(&w);
    back::held_in_a_panel(&w);
    back::held_while_starved(&w);
    back::the_question_while_starved(&w);
    back::an_old_press(&w);
    back::held_across_a_start(&w);
    back::held_across_djis_panel(&w);
    back::held_across_homes_restart(&w);
    back::hurries_only_then(&w);
    back::armed_meanwhile(&w);
    back::the_question(&w);
    back::chosen::all(&w);
    back::armed_until_the_picture_went(&w);
    back::the_channels(&w);
    back::the_channels_of_fpvos(&w);
    back::beside_the_picture(&w);
    cover::gives_way(&w);
    back::not_while_armed(&w);
    back::home_as_soon_as_it_is_armed(&w);
    back::home_stood_still(&w);
    power_in_the_air(&w);
    plugins_restart(&w);
    who_recorded_what(&w);
    nothing_for_a_drone(&w);
    a_page_that_moved_up(&w);
    status_stands_still(&w);
    news_that_are_over(&w);
    the_gallery(&w);
    the_card_goes(&w);
    card::taken(&w);
    card::over_usb(&w);
    card::positions(&w);
    anything(&w, Air::Armed);
    anything(&w, Air::ArmedUnknown);
}
