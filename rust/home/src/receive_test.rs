//! The receiver and the questions about aircraft, with real files and locks: a receiver here is somebody who holds its lock.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use home_disk::{Radio, PLACES};
use home_radio::{Link, Phase, Sure};
use home_ui::Key;

use crate::auto_record::Backpack;
use crate::channels::Source;
use crate::drone_file;
use crate::fleet::{self, Craft, Fleet};
use crate::home::{Ground, Place, Wish};
use crate::receive::{engine_for, Around, Doing, Receive, Turn};
use crate::run_page;
use crate::search::{Busy, Search};
use crate::testing::{Folder, Held};

const FREE: &str = "boot=b1\npid=1\nlinked=0\nlost=0\nheard=1\n";
const LINKED: &str = "boot=b1\npid=1\nlinked=1\nlost=0\naircraft=Avata 2\n";
const LOST: &str = "boot=b1\npid=1\nlinked=0\nlost=1\n";
const R5: &str = "craft=analog|R5|quad\ncraft=fpvos|CH 15|Merlin\ncraft=none||mini\n";

mod crash;
mod drone;
mod end_link;
mod guard;
mod software;
mod start_on;

const UP: i64 = 50_000;

struct World {
    d: Folder,
    radio: Radio,
    r: Receive,
    s: Search,
    now: i64,
    /// Since power-on, ms: as old as DJI's word while its user interface lives
    up: i64,
    /// The receiver has the screen
    screen: bool,
    place: Place,
    fleet: Fleet,
    said: String,
    sel: i32,
    lock: Option<Held>,
    closes: bool,
    /// Not in the load
    without: Option<Source>,
    /// What drones of this name keep for themselves
    keeps: Vec<(String, drone_file::Said)>,
}

impl World {
    fn new(name: &str) -> Self {
        let d = Folder::new(name);
        for dir in ["run/radio", "run/menu", "data/home", "data/analog", "run/fpvos", "run/open_ofdm"] {
            fs::create_dir_all(d.path(dir)).unwrap();
        }
        d.put("boot", "b1\n", 1);
        d.put("run/radio/dji", &format!("{FREE}at={UP}\n"), 1);
        let link = Link { connected: Sure::No, losses: Some(0) };
        let radio = Radio::open(d.as_ref(), &d.path("boot"), &PLACES, link, 0).unwrap();
        let r = Receive::new(d.path(""));
        Self {
            d,
            radio,
            r,
            s: Search::new(true),
            now: 0,
            up: UP,
            screen: true,
            place: Place::Home,
            fleet: fleet::parse(R5),
            said: String::new(),
            sel: 0,
            lock: None,
            closes: false,
            without: None,
            keeps: vec![],
        }
    }

    fn turn<T>(&mut self, act: impl FnOnce(&mut Receive, &mut Search, &mut Turn, &mut i32) -> T) -> T {
        let installed = |engine: &str| self.without.is_none_or(|s| s.about().id != engine);
        let engine = |s: Source| engine_for(&installed, s);
        let around = Around {
            now: self.now,
            screen: &|| self.screen,
            place: self.place,
            fleet: &self.fleet,
            engine: &engine,
            installed: &installed,
            refusal: &|_, _, label| (label == "R9").then(|| "no such channel".into()),
            lives: &|_| true,
            up: &|| Some(self.up),
            keeps: &|craft| self.keeps.iter().find(|(name, _)| *name == craft.name).map(|(_, said)| said.clone()),
        };
        let mut t = Turn::new(around, &mut self.radio);
        let out = act(&mut self.r, &mut self.s, &mut t, &mut self.sel);
        let (wishes, fleet) = (t.wishes, t.fleet);
        if wishes.iter().any(|wish| matches!(wish, Wish::ShowPicture)) {
            self.s.put_away();
        }
        self.fleet = fleet;
        let looks = wishes.contains(&Wish::Look);
        for wish in wishes {
            match wish {
                Wish::Go(place, sel) => (self.place, self.sel) = (place, sel),
                Wish::Say(text) | Wish::BarSay(text) => self.said = text,
                _ => {}
            }
        }
        if looks {
            self.look();
        }
        out
    }

    fn wait(&mut self, ms: i64) {
        let (end, closes) = (self.now + ms, self.closes);
        while self.now < end {
            self.now += 100;
            self.turn(|r, s, t, _| {
                r.tick(t);
                s.tick(r, t, Busy::default());
                r.flight_tick(t, closes);
            });
        }
    }

    fn look(&mut self) {
        self.turn(|r, s, t, _| s.look(r, t, Busy::default()));
    }

    fn yes(&mut self) {
        self.key(Key::Right);
        self.key(Key::Ok);
    }

    /// The loss that is answered for, as Home keeps it for others
    fn answered(&self) -> Option<String> {
        fs::read_to_string(self.d.path("run/radio/answered")).ok()
    }

    fn start(&mut self, i: usize) {
        let craft = self.fleet.crafts[i].clone();
        self.turn(|r, _, t, _| r.start(t, craft));
    }

    fn key(&mut self, key: Key) {
        self.turn(|r, _, t, sel| run_page::key(r, t, sel, key));
    }

    /// The receiver that is asked for comes, and says that it has a picture
    fn comes(&mut self, dir: &str, lock: &str, says: &str) {
        self.lock = Some(Held::new(&self.d.path(dir).join(lock)));
        self.d.put("run/radio/status", says, 1);
    }

    fn analog_runs(&mut self) {
        self.start(0);
        self.wait(200);
        self.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
        self.wait(300);
        assert_eq!((self.r.doing, self.place), (Doing::Running, Place::Live));
    }

    /// By a user interface that goes on saying so
    fn dji(&self, text: &str) {
        self.d.put("run/radio/dji", &format!("{text}at={UP}\n"), 1);
    }

    /// A press on an aircraft in DJI's menu
    fn dji_menu(&mut self, seq: u32) {
        self.d.put("run/radio/dji_ask", format!("boot=b1\npid=7\nseq={seq}\nwhat=aircraft\n"), 1);
        self.now += 200;
        self.turn(|r, _, t, _| r.dji_ask_tick(t));
    }

    fn wants(&self) -> String {
        let text = fs::read_to_string(self.d.path("run/radio/want")).unwrap_or_default();
        let of = |key: &str| crate::notes::field(&text, key).unwrap_or_default().to_owned();
        format!("{} {} {}", of("source"), of("channel"), of("up"))
    }

    fn phase(&self) -> Phase {
        self.radio.switch().phase()
    }
}

#[test]
fn a_start_and_the_end() {
    let mut w = World::new("rx-start");
    w.start(0);
    assert_eq!((w.r.doing, w.place), (Doing::Starting { quiet: false }, Place::Starting));
    w.wait(200);
    assert_eq!(w.wants(), "analog R5 0");
    w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
    w.wait(300);
    assert_eq!((w.wants(), w.place, w.r.said.picture), ("analog R5 1".into(), Place::Live, Some(true)));
    assert_eq!(w.fleet.last.as_ref().unwrap().name, "quad");
    assert!(w.turn(|r, _, t, _| r.stop(t)));
    assert_eq!((w.r.doing, &*w.said, w.wants()), (Doing::Stopping, "Stopping quad", "none  0".into()));
    w.wait(500);
    assert_eq!(w.phase(), Phase::Stopping);
    w.lock = None;
    w.wait(200);
    assert_eq!((w.r.doing, w.place, &*w.said), (Doing::Idle, Place::Home, "quad has stopped"));
}

/// It hung, and its part in DJI's user interface has ended it (radio_unhang.h)
#[test]
fn one_that_hung_is_named() {
    let mut w = World::new("rx-hung");
    w.analog_runs();
    assert!(w.turn(|r, _, t, _| r.stop(t)));
    let want = fs::read_to_string(w.d.path("run/radio/want")).unwrap();
    let seq = crate::notes::field(&want, "seq").unwrap().to_owned();
    w.d.put("run/radio/why", format!("seq={seq}\nsource=analog\nwhy=Analog hung and was ended\n"), 1);
    w.wait(500);
    assert_eq!(w.phase(), Phase::Stopping);
    w.lock = None;
    w.wait(200);
    assert_eq!((w.r.doing, w.place, &*w.said), (Doing::Idle, Place::Home, "Analog hung and was ended"));
}

#[test]
fn nobody_comes() {
    let mut w = World::new("rx-late");
    w.start(1);
    w.wait(41_000);
    assert_eq!((w.r.doing, w.place, w.wants()), (Doing::Idle, Place::Failed, "none  0".into()));
    assert_eq!(w.r.failed_why(&w.radio), "Receiver not started");
    w.key(Key::Right);
    w.key(Key::Ok);
    assert_eq!(w.place, Place::Home);
}

#[test]
fn cancelled() {
    let mut w = World::new("rx-cancel");
    w.start(0);
    w.wait(200);
    w.key(Key::Ok);
    assert_eq!((w.r.doing, w.place, w.wants()), (Doing::Idle, Place::Home, "none  0".into()));
}

#[test]
fn another_channel_over_the_picture() {
    let mut w = World::new("rx-change");
    w.analog_runs();
    w.place = Place::Bar;
    let to = |channel: &str| Craft { source: Source::Analog, channel: channel.into(), ..Craft::default() };
    w.turn(|r, _, t, _| r.change(t, to("R9")));
    assert_eq!((&*w.said, w.wants()), ("no such channel", "analog R5 1".into()));
    w.turn(|r, _, t, _| r.change(t, to("F4")));
    assert_eq!((w.wants(), w.place, w.r.receives()), ("analog F4 0".into(), Place::Bar, true));
    w.d.put("run/radio/status", "source=analog\nchannel=F4\nvideo=0\n", 1);
    w.wait(300);
    assert_eq!((w.r.doing, &*w.r.running.channel, &*w.fleet.receivers[1]), (Doing::Running, "F4", "F4"));
    // in its own menu
    w.d.put("run/radio/status", "source=analog\nchannel=R1\nvideo=1\n", 1);
    w.wait(5_000);
    assert_eq!((&*w.r.running.channel, &*w.fleet.last.as_ref().unwrap().channel), ("R1", "R1"));
}

/// DJI's user interface hangs, and its process is still there. A receiver in flight goes on, whatever becomes of that word; only
/// something new is asked about
#[test]
fn an_old_word_ends_no_flight_and_begins_none() {
    let mut w = World::new("rx-old-word");
    w.analog_runs();
    let wants = w.wants();
    w.up = UP + 7_300;
    w.wait(5_000);
    assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Free, "slow for 5 s");
    w.up = UP + 60_000;
    w.wait(20_000);
    assert_eq!((w.r.doing, w.r.receives(), w.wants()), (Doing::Running, true, wants), "it goes on");

    let mut w = World::new("rx-old-start");
    w.up = UP + 10_001;
    assert!(!w.turn(|r, _, t, _| r.surely_nobody(t)));
    w.start(0);
    assert_eq!((w.place, w.wants()), (Place::Ground, "  ".into()), "the user is asked");
    // it goes round again: a word of this moment
    w.up = UP;
    assert!(w.turn(|r, _, t, _| r.surely_nobody(t)));
}

#[test]
fn a_dji_aircraft_is_asked_about() {
    let mut w = World::new("rx-ground");
    w.dji(LINKED);
    w.start(0);
    assert_eq!((w.place, w.wants()), (Place::Ground, "  ".into()));
    w.key(Key::Ok);
    assert_eq!((w.place, w.r.doing), (Place::Home, Doing::Idle));
    w.start(0);
    w.key(Key::Right);
    // it is lost while the question stands: that is another question
    w.dji(LOST);
    w.key(Key::Ok);
    assert_eq!((w.place, w.sel, w.wants()), (Place::Ground, 0, "  ".into()));
    w.key(Key::Right);
    w.key(Key::Ok);
    w.wait(200);
    assert_eq!((w.place, w.wants()), (Place::Starting, "analog R5 0".into()));
}

fn lost(n: i32) -> String {
    format!("boot=b1\npid=1\nlinked=0\nlost={n}\nlosses={n}\n")
}

#[test]
fn an_answer_counts_for_one_loss() {
    let mut w = World::new("rx-answer");
    w.dji(&lost(1));
    w.start(0);
    w.dji(&lost(2)); // another one, while the question stands
    w.yes();
    assert_eq!((w.place, w.sel, w.wants(), w.answered()), (Place::Ground, 0, "  ".into(), None));
    w.yes();
    assert_eq!((w.place, w.answered().as_deref()), (Place::Starting, Some("boot=b1\nlost=2\n")));
    w.key(Key::Ok); // cancelled
    w.wait(200);
    w.start(1);
    assert_eq!(w.place, Place::Starting); // not asked again
    w.key(Key::Ok);
    w.wait(200);
    // Home was started again
    w.r = Receive::new(w.d.path(""));
    w.turn(|r, _, t, _| r.load_answer(t));
    assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Free);
    w.dji(&lost(3));
    assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Lost);
    for other in ["boot=b0\nlost=3\n", "boot=b1\nlost=\n", "boot=b1\nlost=3x\n", "boot=b1\nlost=-3\n", ""] {
        w.d.put("run/radio/answered", other, 1);
        w.turn(|r, _, t, _| r.load_answer(t));
        assert_eq!(w.turn(|r, _, t, _| r.ground(t)), Ground::Lost, "{other}");
    }
}

/// DJI's side ends the question after a while. A Yes goes on then, and nothing was answered
#[test]
fn its_time_is_over_while_the_question_stands() {
    let mut w = World::new("rx-over");
    w.dji(&lost(1));
    w.start(0);
    w.dji("boot=b1\npid=1\nlinked=0\nlost=0\nlosses=1\n");
    w.yes();
    assert_eq!((w.place, w.answered()), (Place::Starting, None));
}

/// Taking the radio from one that is connected makes its loss: answered with the same Yes, and none after it
#[test]
fn the_loss_that_follows_from_the_answer() {
    for (after, ground) in [(1, Ground::Free), (2, Ground::Lost)] {
        let mut w = World::new("rx-follows");
        w.dji(LINKED);
        w.start(0);
        w.yes();
        w.wait(200);
        w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
        w.wait(300);
        assert!(w.r.receives());
        w.dji(&lost(after));
        w.turn(|r, _, t, _| r.stop(t));
        w.lock = None;
        w.wait(500);
        assert_eq!((w.phase(), w.turn(|r, _, t, _| r.ground(t))), (Phase::Off, ground), "{after}");
    }
}

/// The answer was for a start that never came: it is not for a loss that comes later
#[test]
fn an_answer_that_nothing_came_of() {
    let mut w = World::new("rx-nothing");
    w.dji("boot=b1\npid=1\nlinked=1\nlost=0\nlosses=0\n");
    w.start(0);
    let dir = w.d.path("run/radio");
    let may = |mode| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
    may(0o500);
    w.yes();
    may(0o700);
    assert_eq!((w.phase(), w.r.doing), (Phase::Off, Doing::Idle));
    w.dji("boot=b1\npid=1\nlinked=0\nlost=0\nlosses=0\n");
    w.wait(200);
    w.analog_runs();
    w.dji(&lost(1));
    w.turn(|r, _, t, _| r.stop(t));
    w.lock = None;
    w.wait(500);
    assert_eq!((w.phase(), w.turn(|r, _, t, _| r.ground(t))), (Phase::Off, Ground::Lost));
}

#[test]
fn a_look_asks_after_a_loss() {
    let mut w = World::new("rx-look-lost");
    w.dji(&lost(1));
    w.look();
    assert_eq!((w.place, w.r.doing), (Place::Ground, Doing::Idle));
    w.key(Key::Ok); // Cancel
    assert_eq!((w.place, w.r.doing, w.answered()), (Place::Home, Doing::Idle, None));
    w.look();
    w.yes();
    assert_eq!((w.place, w.r.doing), (Place::Home, Doing::Looking));
    assert_eq!(w.answered().as_deref(), Some("boot=b1\nlost=1\n"));
}

#[test]
fn an_aircraft_that_comes_while_the_last_one_stops() {
    let mut w = World::new("rx-came");
    w.analog_runs();
    w.start(1);
    w.wait(500);
    assert_eq!((w.phase(), w.r.doing), (Phase::Stopping, Doing::Starting { quiet: false }));
    w.dji(LINKED);
    w.lock = None;
    w.wait(300);
    assert_eq!((w.place, w.wants()), (Place::Live, "none  0".into()), "its picture is free");
    // asked once more, as ever
    w.start(1);
    assert_eq!(w.place, Place::Ground);
    w.yes();
    w.wait(200);
    assert_eq!(w.wants(), "fpvos CH 15 0");
}

#[test]
fn armed() {
    let mut w = World::new("rx-armed");
    w.analog_runs();
    w.d.put("run/radio/flying", "", 1);
    assert!(!w.turn(|r, _, t, _| r.stop(t)));
    assert_eq!((w.r.doing, w.wants()), (Doing::Running, "analog R5 1".into()));
    w.start(1);
    assert_eq!((w.wants(), w.r.doing, w.place), ("analog R5 1".into(), Doing::Running, Place::Home));
    assert!(w.said.contains("Disarm before switching"));
}

/// A folder that nobody may look into: whether an aircraft is armed cannot be read
#[test]
fn not_known_whether_armed() {
    let mut w = World::new("rx-unknown");
    w.analog_runs();
    let dir = w.d.path("run/fpvos");
    let may = |mode| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
    may(0);
    assert!(!w.turn(|r, _, t, _| r.stop(t)));
    assert_eq!((w.place, w.wants()), (Place::Ground, "analog R5 1".into()));
    w.key(Key::Ok);
    // it was asked over the picture
    assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Running));
    w.turn(|r, _, t, _| r.stop(t));
    w.key(Key::Right);
    w.key(Key::Ok);
    let (wants, doing) = (w.wants(), w.r.doing);
    may(0o755);
    assert_eq!((wants, doing), ("none  0".into(), Doing::Stopping));
}

#[test]
fn the_last_one_at_power_on() {
    for (dji, place, said) in [
        (FREE, Place::Starting, ""),
        (LINKED, Place::Home, "Not resumed: DJI drone connected"),
        ("", Place::Home, "Not resumed: DJI drone status unknown"),
        // DJI's radio itself has not answered
        ("boot=b1\npid=1\nlinked=0\nlost=0\n", Place::Home, "Not resumed: DJI drone status unknown"),
    ] {
        let mut w = World::new("rx-resume");
        w.dji(dji);
        w.fleet.last = Some(w.fleet.crafts[0].clone());
        w.turn(|r, _, t, _| r.resume(t.a.now));
        w.wait(1_000);
        assert_eq!((w.r.doing, w.wants()), (Doing::Idle, "  ".into()));
        w.wait(if matches!(dji, FREE | LINKED) { 2_000 } else { 60_000 });
        assert_eq!((w.place, &*w.said), (place, said));
    }
}

#[test]
fn a_scan() {
    let mut w = World::new("rx-scan");
    w.place = Place::Channel;
    w.turn(|r, _, t, _| r.scan(t, Source::Fpvos));
    w.wait(200);
    assert_eq!((w.r.doing, w.wants()), (Doing::Scanning, "analog scan 0".into()));
    // Analog listens for fpvOS: by MHz, as fpvOS's list goes
    let mhz = |w: &World| crate::notes::field(&fs::read_to_string(w.d.path("run/radio/want")).unwrap(), "mhz").map(str::to_owned);
    assert_eq!(mhz(&w).as_deref(), Some("5740"));
    assert!(Source::Fpvos.about().channels[0].is_sorted_by_key(|c| c.mhz));
    w.comes("data/analog", "service.lock", "");
    w.d.put("run/radio/levels", "5806 -50 1\nnow 5806\n", 1);
    w.wait(200);
    assert_eq!(w.r.levels.list.len(), 1);
    w.d.put("run/radio/levels", "5806 -50 1\nnow 5843\n", 2);
    w.wait(200);
    assert_eq!((w.r.levels.before, w.r.levels.now), (Some(5806), Some(5843)));
    // of fpvOS's four channels, not of Analog's
    w.d.put("run/radio/levels", "5740 -80 0 -85 -75 9\n5770 -80 0 -85 -75 9\n5805 -80 0 -85 -75 9\n5839 -95 0 -97 -93 9\nnow 5839\n", 3);
    w.wait(200);
    assert_eq!(w.r.levels.quietest, Some(5839));
    w.place = Place::Home;
    w.wait(100);
    assert_eq!((w.r.doing, w.wants()), (Doing::Idle, "none  0".into()));
}

#[test]
fn it_listens_beside_the_picture_only_while_it_says_so() {
    let mut w = World::new("rx-beside");
    w.analog_runs();
    let look = |w: &mut World, when: i64, text: &str| {
        w.d.put("run/radio/levels", text, when);
        w.now += 400;
        w.turn(|r, _, t, _| r.look_at_levels(t));
        (w.r.levels.live.clone(), w.r.levels.list.len())
    };
    let live = "live analog\nnow 5880\n5880 -66 0\n";
    assert_eq!(look(&mut w, 1, live), (String::new(), 1)); // may be of an earlier receiver
    assert_eq!(look(&mut w, 2, live), ("analog".into(), 1));
    w.now += 1700;
    assert_eq!(look(&mut w, 2, live), (String::new(), 1)); // it ended
    assert_eq!(w.r.levels.now, None);
    assert_eq!(look(&mut w, 3, "5880 -66 0\n"), (String::new(), 1)); // the panel closed, or its switch is off

    // why it does not scan counts as long as somebody says it
    let why = "say No scan: Antennas not on All four\n5880 -66 0\n";
    look(&mut w, 4, why);
    look(&mut w, 5, why);
    assert_eq!(w.r.levels.say, "No scan: Antennas not on All four");
    w.now += 1700;
    look(&mut w, 5, why);
    assert_eq!(w.r.levels.say, "");
}

#[test]
fn a_home_before_this_one_started_it() {
    let mut w = World::new("rx-before");
    w.analog_runs();
    let link = Link { connected: Sure::No, losses: Some(0) };
    w.radio = Radio::open(w.d.as_ref(), &w.d.path("boot"), &PLACES, link, w.now).unwrap();
    w.r = Receive::new(w.d.path(""));
    w.turn(|r, _, t, _| r.take_over(t));
    assert_eq!((w.r.doing, &*w.r.running.name, &*w.r.engine), (Doing::Running, "quad", "analog"));
}

#[test]
fn an_aircraft_is_on() {
    let mut w = World::new("rx-seen");
    w.fleet.crafts[2].id = "d1".into();
    w.d.put("run/radio/seen.dji", "boot=b1 seq=0 source=none\nseen id=d1 channel=-\nend=ok listened_ms=0\n", 1);
    w.dji(LINKED);
    w.wait(200);
    assert!(w.s.is_open());
    let busy = Busy::default();
    // too early: the page's, and the question waits until it is quiet
    assert!(!w.turn(|r, s, t, _| s.key(r, t, busy, Key::Ok)) && !w.s.is_open());
    w.wait(900);
    assert!(!w.s.is_open());
    w.wait(600);
    assert!(w.s.is_open());
    w.wait(900);
    // nothing in focus: nothing happens, but the page does not get it either
    assert!(w.turn(|r, s, t, _| s.key(r, t, busy, Key::Ok)) && w.s.is_open());
    w.turn(|r, s, t, _| s.key(r, t, busy, Key::Back));
    assert_eq!((w.s.is_open(), &*w.said), (false, "Connected in background"));
    w.wait(2_000);
    assert!(!w.s.is_open());
    // it goes and comes again
    w.d.put("run/radio/seen.dji", "boot=b1 seq=0 source=none\nend=ok listened_ms=0\n", 1);
    w.wait(1_000);
    w.d.put("run/radio/seen.dji", "boot=b1 seq=0 source=none\nseen id=d1 channel=-\nend=ok listened_ms=0\n", 1);
    w.wait(1_000);
    assert!(w.s.is_open());
}

const D1: &str = "boot=b1 seq=0 source=none\nseen id=d1 channel=-\nend=ok listened_ms=0\n";

/// Linked before Home came up, or while it is open, and not in the list: asked once. Open leads to its picture, and nothing is asked
/// of the radio
#[test]
fn a_dji_drone_that_is_not_in_the_list() {
    let busy = Busy::default();
    for (fleet, seen, by) in [("", D1, 200), ("craft=analog|R5|quad\n", D1, 200), (R5, "", 3_600)] {
        for open in [true, false] {
            let mut w = World::new("rx-stranger");
            w.fleet = fleet::parse(fleet);
            w.dji(LINKED);
            if !seen.is_empty() {
                w.d.put("run/radio/seen.dji", seen, 1);
            }
            w.wait(by);
            assert!(w.s.is_open(), "{fleet}");
            w.wait(900);
            w.turn(|r, s, t, _| s.key(r, t, busy, if open { Key::Left } else { Key::Right }));
            w.turn(|r, s, t, _| s.key(r, t, busy, Key::Ok));
            let at = if open { Place::Live } else { Place::Home };
            w.wait(5_000);
            assert_eq!((w.s.is_open(), w.place, w.wants()), (false, at, "  ".into()));
            w.place = Place::Home;
            w.wait(5_000);
            assert!(!w.s.is_open(), "once for each link");
        }
    }
}

#[test]
fn a_dji_drone_that_goes_or_flies() {
    let mut w = World::new("rx-stranger-goes");
    w.fleet = fleet::parse("");
    w.dji(LINKED);
    w.d.put("run/radio/seen.dji", D1, 1);
    w.wait(200);
    assert!(w.s.is_open());
    w.d.put("run/radio/flying", "", 1);
    w.wait(600);
    assert!(!w.s.is_open(), "no question over an armed one");
    // Home that the user opened over its picture
    let mut w = World::new("rx-stranger-known");
    w.fleet = fleet::parse("");
    w.dji(LINKED);
    w.turn(|r, s, t, _| s.knows(r, t));
    w.wait(5_000);
    assert!(!w.s.is_open());
    w.dji(FREE);
    w.wait(1_000);
    w.dji(LINKED);
    w.wait(4_000);
    assert!(w.s.is_open());
}

/// By itself after the start: an armed aircraft is not covered, whether that is known at once or later. Opened by the user it stays
#[test]
fn opened_by_itself_in_flight() {
    for (by_itself, armed_first) in [(true, true), (true, false), (false, true)] {
        let mut w = World::new("rx-by-itself");
        w.closes = true;
        w.dji(LINKED);
        if armed_first {
            w.d.put("run/radio/flying", "", 1);
        }
        if by_itself {
            assert_eq!(w.turn(|r, _, t, _| r.opened_by_itself(t)), armed_first);
        }
        w.wait(if armed_first { 100 } else { 1_000 });
        w.d.put("run/radio/flying", "", 1);
        w.wait(100);
        assert_eq!(w.place, if by_itself { Place::Live } else { Place::Home });
    }
}

/// The question never takes a press out of the middle of others, wherever among them it would have come
#[test]
fn a_question_takes_no_press_of_others() {
    for comes_at in 0..14 {
        for gap in [100, 200, 400, 700, 900] {
            let mut w = World::new("rx-presses");
            w.fleet.crafts[2].id = "d1".into();
            w.dji(LINKED);
            for press in 0..14 {
                if press == comes_at {
                    w.d.put("run/radio/seen.dji", "boot=b1 seq=0 source=none\nseen id=d1 channel=-\nend=ok listened_ms=0\n", 1);
                }
                let took = w.turn(|r, s, t, _| s.key(r, t, Busy::default(), Key::Down));
                assert!(!took, "press {press} of a row, {gap} ms apart, the drone came at {comes_at}");
                w.wait(gap);
            }
            w.wait(1_600);
            assert!(w.s.is_open(), "it is asked when nobody presses any more");
        }
    }
}

#[test]
fn a_look_for_an_aircraft() {
    let mut w = World::new("rx-look");
    w.dji(LOST);
    w.look();
    assert_eq!((w.r.doing, w.wants()), (Doing::Idle, "  ".into()));
    w.key(Key::Back);
    w.dji(FREE);
    w.wait(1_100);
    w.look();
    w.wait(200);
    assert_eq!((w.r.doing, w.wants()), (Doing::Looking, "fpvos probe 0".into()));
    w.comes("run/fpvos", "view.lock", "");
    w.wait(500);
    let seq = w.radio.switch().seq();
    w.d.put("run/radio/seen", format!("boot=b1 seq={seq} source=fpvos\nseen id=a1 channel=CH 15\nend=ok listened_ms=9\n"), 1);
    w.lock = None;
    w.wait(1_000);
    assert_eq!((w.r.doing, w.s.heard, &*w.fleet.crafts[1].id, w.s.is_open()), (Doing::Idle, Some(true), "a1", true));
}

/// A loss that the user has answered for: they may start a receiver again without a question, or let Home listen. Back still leads
/// to DJI's picture
#[test]
fn a_loss_that_was_answered_for() {
    let mut w = World::new("rx-answered");
    w.dji(LOST);
    w.start(0);
    w.key(Key::Right);
    w.key(Key::Ok);
    w.wait(200);
    w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
    w.wait(300);
    assert!(w.turn(|r, _, t, _| r.stop(t)));
    w.lock = None;
    w.wait(6_000);
    assert_eq!((w.r.doing, w.turn(|r, _, t, _| r.ground(t))), (Doing::Idle, Ground::Free));
    assert!(w.turn(|r, _, t, _| r.flight_back(t)));
    assert_eq!(w.place, Place::Live);
    w.place = Place::Home;
    w.look();
    assert_eq!((w.r.doing, w.place), (Doing::Looking, Place::Home));
}

#[test]
fn back_to_djis_picture() {
    for (dji, flying, goes) in [(LINKED, false, true), (LOST, false, true), ("", false, true), (FREE, true, true), (FREE, false, false)] {
        let mut w = World::new("rx-flight");
        w.dji(dji);
        if flying {
            w.d.put("run/radio/flying", "", 1);
        }
        w.wait(200);
        assert_eq!(w.turn(|r, _, t, _| r.flight_back(t)), goes, "{dji} {flying}");
        assert_eq!((w.place, w.wants()), (if goes { Place::Live } else { Place::Home }, "  ".into()));
    }
    let mut w = World::new("rx-flight");
    w.analog_runs();
    w.place = Place::Home;
    w.d.put("run/radio/flying", "", 1);
    assert!(!w.turn(|r, _, t, _| r.flight_back(t)));
    assert_eq!((w.place, w.r.doing), (Place::Home, Doing::Running));
}

/// DJI is chosen: with the radio at DJI's nothing is switched, also in flight
#[test]
fn dji_chosen() {
    for flying in [false, true] {
        let mut w = World::new("rx-dji");
        w.dji(LINKED);
        if flying {
            w.d.put("run/radio/flying", "", 1);
        }
        w.start(2);
        assert_eq!((w.place, w.r.doing, w.wants()), (Place::Live, Doing::Running, "  ".into()));
        w.wait(3_000);
        assert_eq!((w.place, w.wants(), &*w.fleet.last.as_ref().unwrap().name), (Place::Live, "  ".into(), "mini"));
    }
    // while the last receiver is still ending it is not DJI's yet
    let mut w = World::new("rx-dji");
    w.analog_runs();
    w.turn(|r, _, t, _| r.stop(t));
    w.wait(200);
    w.start(2);
    assert_eq!(w.place, Place::Starting);
    // armed by now: the picture first, whatever is still to end
    w.place = Place::Home;
    w.r.doing = Doing::Stopping;
    w.d.put("run/radio/flying", "", 1);
    assert!(w.turn(|r, _, t, _| r.flight_back(t)));
    w.lock = None;
    w.wait(5_000);
    assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Running));
}

#[test]
fn no_question_over_an_aircraft_that_is_armed() {
    let mut w = World::new("rx-clear");
    w.dji(LINKED);
    w.start(0);
    assert_eq!(w.place, Place::Ground);
    w.d.put("run/radio/flying", "", 1);
    w.wait(100);
    assert_eq!((w.place, &*w.said, w.wants()), (Place::Home, "Drone armed", "  ".into()));
    w.place = Place::Failed;
    w.wait(100);
    assert_eq!(w.place, Place::Home);
}

/// Once, and not when it was armed before Home was opened
#[test]
fn home_goes_by_itself() {
    let mut w = World::new("rx-closes");
    w.closes = true;
    w.d.put("run/radio/flying", "", 1);
    w.place = Place::Clips;
    w.wait(1_000);
    assert_eq!(w.place, Place::Clips);
    fs::remove_file(w.d.path("run/radio/flying")).unwrap();
    w.wait(1_000);
    w.d.put("run/radio/flying", "", 1);
    w.wait(200);
    assert_eq!(w.place, Place::Live);
    w.place = Place::Home;
    w.wait(1_000);
    assert_eq!(w.place, Place::Home);
}

/// Analog runs with a picture; then it says `said` for `ms`, and DJI's menu needs the radio
fn dji_menu_after(ms: i64, said: &str, backpack: Backpack) -> World {
    let mut w = World::new("rx-dji-ask");
    w.analog_runs();
    w.r.armed.backpack = backpack;
    let end = w.now + ms;
    loop {
        w.d.put("run/radio/status", format!("source=analog\nchannel=R5\nmhz=5658\n{said}at={}\n", w.now), 1);
        if w.now >= end {
            break;
        }
        w.wait(1_000);
    }
    w.dji_menu(1);
    w
}

/// What could cost a running picture goes by the picture: only a drone that is surely disarmed is not asked about
#[test]
fn a_press_in_djis_menu() {
    const NOT_KNOWN: Backpack = Backpack::On(None);
    for (said, backpack, place) in [
        ("video=1\nsignal=3\n", Backpack::Off, Place::DjiAsk),
        ("video=1\nsignal=3\n", NOT_KNOWN, Place::DjiAsk),
        ("video=0\nsignal=1\n", Backpack::Off, Place::DjiAsk),
        // no receiver's own word for "armed" counts, and none is no "disarmed"
        ("video=1\narmed=1\n", Backpack::Off, Place::DjiAsk),
        ("video=1\n", Backpack::On(Some(true)), Place::DjiAsk),
        ("video=0\nsignal=0\n", Backpack::On(Some(true)), Place::DjiAsk),
        // surely disarmed
        ("video=1\narmed=0\n", Backpack::Off, Place::Starting),
        ("video=1\n", Backpack::On(Some(false)), Place::Starting),
        // it does not say whether it has one
        ("", Backpack::Off, Place::DjiAsk),
    ] {
        let w = dji_menu_after(40_000, said, backpack);
        assert_eq!(w.place, place, "{said} {backpack:?}");
        assert_eq!(w.wants() == "analog R5 1", place == Place::DjiAsk, "{said} {backpack:?}: {}", w.wants());
    }
}

/// Not known, and no picture: nothing is lost. One that has only just gone may come back
#[test]
fn djis_menu_without_a_picture() {
    let none = "video=0\nsignal=0\n";
    for (ms, place) in [(0, Place::DjiAsk), (20_000, Place::DjiAsk), (40_000, Place::Starting)] {
        assert_eq!(dji_menu_after(ms, none, Backpack::Off).place, place, "{ms} ms without one");
    }
    // a receiver that hangs says nothing any more: whether there is a picture is not known
    let mut w = dji_menu_after(40_000, none, Backpack::On(Some(true)));
    w.r.armed.backpack = Backpack::Off;
    w.now += 1_000;
    w.turn(|r, _, t, sel| r.dji_ask_key(t, sel, Key::Back));
    assert_eq!(w.place, Place::Live);
    w.now += 10_000;
    w.dji_menu(2);
    assert_eq!(w.place, Place::DjiAsk);
    // a Home that has just begun does not know when there was one
    let mut w = dji_menu_after(40_000, none, Backpack::On(Some(true)));
    (w.r, w.place) = (Receive::new(w.d.path("")), Place::Live);
    w.turn(|r, _, t, _| r.take_over(t));
    w.dji_menu(2);
    assert_eq!(w.place, Place::DjiAsk);
}

/// The question, and that no answer keeps the picture
#[test]
fn the_question_of_djis_menu() {
    let ask = || dji_menu_after(1_000, "video=1\nsignal=3\n", Backpack::Off);
    let answer = |w: &World| fs::read_to_string(w.d.path("run/radio/dji_answer")).unwrap_or_default();
    let tick = |w: &mut World, ms| {
        w.now += ms;
        w.turn(|r, _, t, _| r.dji_ask_tick(t));
    };

    let mut w = ask();
    let words = software::dji_question(&w);
    assert_eq!(words, ["Stop Analog?", "DJI menu needs the radio. Video stops", "Keep", "Stop"]);
    assert_eq!((w.sel, answer(&w)), (0, String::new()));
    tick(&mut w, 19_000);
    assert_eq!((w.place, answer(&w)), (Place::DjiAsk, String::new()));
    tick(&mut w, 1_000);
    assert_eq!((w.place, w.wants()), (Place::Live, "analog R5 1".into()));
    assert!(answer(&w).contains("go=0\n"), "{}", answer(&w));

    for (keys, place, wants) in [(&[Key::Ok][..], Place::Live, "analog R5 1"), (&[Key::Right, Key::Ok][..], Place::Starting, "none  0")] {
        let mut w = ask();
        w.now += 1_000;
        for key in keys {
            w.turn(|r, _, t, sel| r.dji_ask_key(t, sel, *key));
        }
        assert_eq!((w.place, w.wants()), (place, wants.into()), "{keys:?}");
    }
}

/// Home was ended because it hung, and is started again behind what is on the screen
#[test]
fn started_again_hidden() {
    let mut w = World::new("rx-hidden");
    w.fleet.last = Some(w.fleet.crafts[0].clone());
    w.turn(|r, _, t, _| {
        r.resume(t.a.now);
        r.show_hidden(t);
    });
    w.wait(20_000);
    assert_eq!((w.place, w.r.running.source, w.wants()), (Place::Live, Source::Dji, "  ".into()));

    let mut w = World::new("rx-hidden-runs");
    w.analog_runs();
    (w.r, w.place) = (Receive::new(w.d.path("")), Place::Home);
    w.turn(|r, _, t, _| {
        r.take_over(t);
        r.show_hidden(t);
    });
    w.wait(5_000);
    assert_eq!((w.place, w.r.running.source, w.wants()), (Place::Live, Source::Analog, "analog R5 1".into()));
}

/// The receiver died while Home hung, and an aircraft is armed meanwhile
#[test]
fn started_again_hidden_in_flight() {
    let mut w = World::new("rx-hidden-flight");
    w.analog_runs();
    w.lock = None;
    w.d.put("run/radio/flying", "", 1);
    w.dji(LINKED);
    (w.r, w.place) = (Receive::new(w.d.path("")), Place::Home);
    w.turn(|r, _, t, _| {
        r.take_over(t);
        r.show_hidden(t);
    });
    w.wait(1000);
    assert!(!w.r.receives());
    w.place = Place::Home; // as it opens when the receiver is found dead
    assert!(w.turn(|r, _, t, _| r.flight_tick(t, true)));
    assert_eq!(w.place, Place::Live);
}

/// An answer that is not of this power-on, or is no number, is none
#[test]
fn an_answer_that_cannot_be() {
    for (text, answered) in [("boot=b1\nlost=3\n", 3), ("boot=b0\nlost=3\n", 0), ("boot=b1\nlost=x\n", 0), ("boot=b1\nlost=-1\n", 0), ("boot=b1\n", 0), ("", 0)]
    {
        let mut w = World::new("rx-answer");
        w.d.put("run/radio/answered", text, 1);
        w.turn(|r, _, t, _| r.load_answer(t));
        w.dji(&lost(3));
        let free = w.turn(|r, _, t, _| r.ground(t)) == Ground::Free;
        assert_eq!(free, answered == 3, "{text}");
    }
}

/// The page of a scan is left in flight: the radio goes back to DJI at once. Only to DJI
#[test]
fn a_scan_in_flight() {
    let mut w = World::new("rx-scan-flight");
    w.place = Place::Channel;
    w.turn(|r, _, t, _| r.scan(t, Source::Analog));
    w.wait(200);
    w.comes("data/analog", "service.lock", "");
    w.wait(200);
    w.d.put("run/radio/flying", "", 1);
    w.start(0);
    assert_eq!(w.wants(), "analog scan 1");
    w.place = Place::Home;
    w.wait(300);
    assert_eq!((w.r.doing, w.wants()), (Doing::Idle, "none  0".into()));
    assert!(w.turn(|r, _, t, _| r.flight_back(t)));
    w.lock = None;
    w.wait(5_000);
    assert_eq!((w.place, w.r.doing, w.r.running.source), (Place::Live, Doing::Running, Source::Dji));
}

/// Home goes by itself, and nobody is there to end the scan
#[test]
fn closing_by_itself_ends_a_scan() {
    let mut w = World::new("rx-scan-closes");
    w.closes = true;
    w.place = Place::Channel;
    w.turn(|r, _, t, _| r.scan(t, Source::Analog));
    w.wait(200);
    w.comes("data/analog", "service.lock", "");
    w.wait(200);
    w.d.put("run/radio/flying", "", 1);
    w.wait(300);
    assert_eq!((w.place, w.wants()), (Place::Live, "none  0".into()));
    w.lock = None;
    w.wait(5_000);
    assert_eq!((w.place, w.r.doing, w.r.running.source), (Place::Live, Doing::Running, Source::Dji));
}

/// Home was closed over the picture: Back is not taken for a second, only in flight, and only while it is armed
#[test]
fn quiet_after_closing_in_flight() {
    let quiet = |w: &mut World, ms: i64| {
        let now = std::mem::replace(&mut w.now, ms);
        let said = w.turn(|r, _, t, _| r.flight_quiet(t));
        w.now = now;
        said
    };
    let mut w = World::new("rx-quiet");
    w.now = 5_000;
    w.turn(|r, _, t, _| r.flight_closed(t));
    assert!(!quiet(&mut w, 5_001), "on the ground");
    w.d.put("run/radio/flying", "", 1);
    assert!(!quiet(&mut w, 5_001), "it was closed on the ground");
    w.turn(|r, _, t, _| r.flight_closed(t));
    assert_eq!([5_000, 5_999, 6_000].map(|ms| quiet(&mut w, ms)), [true, true, false]);
    fs::remove_file(w.d.path("run/radio/flying")).unwrap();
    assert!(!quiet(&mut w, 5_300), "disarmed meanwhile");

    let mut w = World::new("rx-quiet-ours");
    w.analog_runs();
    w.d.put("run/radio/flying", "", 1);
    w.turn(|r, _, t, _| r.flight_closed(t));
    let now = w.now;
    assert!(quiet(&mut w, now + 1), "over a receiver of ours, too: two presses must not cover its picture");
}

/// From the page of fpvOS: on its own channel, which it knows itself. By itself Home looks only for a drone of the list
#[test]
fn a_look_without_a_drone_in_the_list() {
    let mut w = World::new("rx-look-alone");
    w.fleet = fleet::parse("craft=analog|R5|quad\n");
    w.s.due = true;
    w.wait(61_000);
    assert_eq!((w.r.doing, w.s.due), (Doing::Idle, false));
    w.look();
    w.wait(200);
    let want = fs::read_to_string(w.d.path("run/radio/want")).unwrap();
    assert_eq!((w.r.doing, w.wants(), crate::notes::field(&want, "mhz")), (Doing::Looking, "fpvos probe 0".into(), Some("0")));
    w.s = Search::new(false);
    w.r.doing = Doing::Idle;
    w.look();
    assert_eq!(w.r.doing, Doing::Idle, "this fpvOS cannot look");
}

#[test]
fn a_look_is_given_up_after_two() {
    let mut w = World::new("rx-look-twice");
    for _ in 0..2 {
        w.look();
        assert_eq!(w.r.doing, Doing::Looking);
        w.wait(60_000);
        assert_eq!(w.r.doing, Doing::Idle);
    }
    w.look();
    assert_eq!((w.r.doing, &*w.said), (Doing::Idle, "Failed twice. Restart the goggles"));
}

/// Home has asked for nobody, and one has the radio all the same: it has to go first
#[test]
fn dji_chosen_while_a_stranger_has_the_radio() {
    let mut w = World::new("rx-stranger");
    w.comes("data/analog", "service.lock", "");
    w.start(2);
    assert_eq!((w.place, w.wants()), (Place::Starting, "none  0".into()));
    w.lock = None;
    w.wait(1_000);
    assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Running));
}

/// DJI's picture was chosen before the last one has let go. Nothing is taken from DJI's link behind it, and nothing is asked
#[test]
fn no_look_while_the_last_one_still_ends() {
    let mut w = World::new("rx-still-ends");
    w.analog_runs();
    assert!(w.turn(|r, _, t, _| r.stop(t)));
    fs::remove_file(w.d.path("run/radio/dji")).unwrap();
    w.wait(1_500);
    w.place = Place::Home;
    assert!(w.turn(|r, _, t, _| r.flight_back(t)));
    assert!(w.r.still_ends());
    w.place = Place::Home;
    w.look();
    assert_eq!((w.r.doing, &*w.said), (Doing::Running, "Not available: receiver running"));
    w.lock = None;
    w.wait(8_000);
    assert_eq!((w.wants(), w.r.still_ends()), ("none  0".into(), false));
}

#[test]
fn one_that_never_stops_is_said() {
    for back in [false, true] {
        let mut w = World::new("rx-never");
        w.analog_runs();
        w.dji(LINKED);
        w.place = Place::Home;
        assert!(w.turn(|r, _, t, _| r.stop(t)));
        if back {
            assert!(w.turn(|r, _, t, _| r.flight_back(t)));
        }
        w.wait(85_000);
        assert_eq!((&*w.said, w.phase()), ("Receiver not stopped. Restart the goggles", Phase::Failed), "{back}");
    }
}

#[test]
fn it_ended_while_the_question_was_there() {
    let mut w = World::new("rx-ended-asked");
    w.analog_runs();
    let dir = w.d.path("run/fpvos");
    let may = |mode| fs::set_permissions(&dir, fs::Permissions::from_mode(mode)).unwrap();
    may(0);
    assert!(!w.turn(|r, _, t, _| r.stop(t)));
    w.lock = None;
    w.key(Key::Right);
    w.key(Key::Ok);
    may(0o755);
    assert_eq!(&*w.said, "quad has stopped");
}

/// A search had DJI's radio a moment ago, which says nothing about its link yet. That excuses the radio, not a user interface that hangs
#[test]
fn after_a_search_an_old_word_still_clears_nobody() {
    let mut w = World::new("rx-search-old");
    let now = |w: &mut World| w.turn(|r, _, t, _| r.dji_now(t));
    w.r.listened = Some(0);
    w.dji("boot=b1\npid=7\nlinked=-1\narmed=-1\nlost=0\nlosses=0\n");
    assert_eq!(now(&mut w).linked, Some(false));
    w.up = UP + 11_000;
    assert_eq!((now(&mut w).linked, now(&mut w).ground(0)), (None, Ground::Unknown));
    w.dji("boot=b1\npid=7\nlinked=-1\narmed=-1\nlost=3\nlosses=3\n");
    assert_eq!(now(&mut w).ground(3), Ground::Unknown, "an answered loss does not count for what came since");
}

/// Before the receiver has the screen DJI's own would be seen: the page that says "Starting" stays, and its Back works
#[test]
fn the_page_stays_until_the_receiver_has_the_screen() {
    let begins = |name: &str| {
        let mut w = World::new(name);
        w.screen = false;
        w.start(0);
        w.wait(200);
        w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=0\n");
        w.wait(3000);
        assert_eq!((w.place, w.r.doing), (Place::Starting, Doing::Starting { quiet: false }));
        w
    };
    let mut w = begins("screen");
    w.screen = true;
    w.wait(200);
    assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Running));

    let mut w = begins("screen-late");
    w.wait(crate::receive::SCREEN_MS);
    assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Running), "not for ever");

    let mut w = begins("screen-back");
    w.key(Key::Back);
    assert_eq!(w.place, Place::Home);

    let mut w = begins("screen-dji");
    w.dji(LINKED);
    w.wait(1200);
    assert_ne!(w.place, Place::Starting, "nothing lies over the picture of a DJI drone");
}

/// It links just then: its picture is free at once, whatever the receiver has said so far. And nothing opens over it again by itself
#[test]
fn a_dji_drone_that_links_while_a_receiver_starts() {
    let begins = |name: &str| {
        let mut w = World::new(name);
        w.screen = false;
        w.start(0);
        w.wait(200);
        assert_eq!((w.place, w.phase()), (Place::Starting, Phase::Starting), "nobody has said that it is up");
        w.dji(LINKED);
        w.wait(200);
        assert_eq!((w.place, w.r.doing), (Place::Live, Doing::Starting { quiet: true }), "{name}");
        w
    };
    let mut w = begins("starts-dji-up");
    w.comes("data/analog", "service.lock", "source=analog\nchannel=R5\nvideo=1\n");
    w.wait(300);
    assert_eq!((w.place, w.r.doing, w.r.running.source), (Place::Live, Doing::Running, Source::Analog));

    let mut w = begins("starts-dji-never");
    w.wait(60_000);
    assert_eq!((w.place, w.phase(), w.r.running.source), (Place::Live, Phase::Failed, Source::Dji), "no page about it over the picture");

    // the receiver before it still stops: the radio goes back to DJI's link
    let mut w = World::new("starts-dji-stops");
    w.analog_runs();
    w.start(1);
    w.wait(500);
    assert_eq!((w.place, w.phase()), (Place::Starting, Phase::Stopping));
    w.dji(LINKED);
    w.wait(200);
    assert_eq!(w.place, Place::Live);
    w.lock = None;
    w.wait(1000);
    assert_eq!((w.place, w.wants(), w.r.running.source), (Place::Live, "none  0".into(), Source::Dji));

    // the user has answered for one that was linked before: the page stays as ever
    let mut w = World::new("starts-dji-answered");
    w.screen = false;
    w.dji(LINKED);
    w.start(0);
    w.yes();
    w.wait(300);
    assert_eq!((w.place, w.r.doing), (Place::Starting, Doing::Starting { quiet: false }));
}
