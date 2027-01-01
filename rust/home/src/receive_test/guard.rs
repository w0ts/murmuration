//! The start by itself at power-on, and the note that keeps it from bringing the goggles down again and again.

use std::fs;
use std::os::unix::fs::PermissionsExt;

use home_disk::{Radio, PLACES};
use home_radio::{Link, Phase, Sure};

use super::{World, FREE};
use crate::channels::Source;
use crate::fleet::Craft;
use crate::home::Place;
use crate::receive::{Doing, Receive};

const NOTE: &str = "data/home/autostart";
const PICTURE: &str = "source=analog\nchannel=R5\nvideo=1\n";

impl World {
    pub(super) fn home_begins(&mut self) {
        let link = Link { connected: Sure::No, losses: Some(0) };
        self.radio = Radio::open(self.d.as_ref(), &self.d.path("boot"), &PLACES, link, self.now).unwrap();
        self.r = Receive::new(self.d.path(""));
        (self.place, self.said) = (Place::Home, String::new());
        self.turn(|r, _, t, _| {
            r.load_guard(t);
            r.take_over(t);
        });
    }

    /// What is in memory is gone. Whether the last receiver was to be started
    pub(super) fn power_on(&mut self, boot: &str) -> bool {
        self.lock = None;
        fs::remove_dir_all(self.d.path("run")).unwrap();
        for dir in ["run/radio", "run/menu", "run/home", "run/twotoz_analog", "run/fpvos", "run/open_ofdm"] {
            fs::create_dir_all(self.d.path(dir)).unwrap();
        }
        self.d.put("boot", format!("{boot}\n"), 1);
        self.dji(&FREE.replace("b1", boot));
        self.now = 20_000;
        self.home_begins();
        self.turn(|r, _, t, _| r.at_power_on(t))
    }

    fn starts(&mut self) -> bool {
        self.wait(2_000);
        self.wants().starts_with("analog R5")
    }

    fn runs(&mut self) {
        self.comes("data/analog", "service.lock", PICTURE);
        self.wait(300);
        assert_eq!((self.r.doing, self.place), (Doing::Running, Place::Live));
    }

    fn noted(&self) -> bool {
        self.d.path(NOTE).exists()
    }
}

fn world(name: &str) -> World {
    let mut w = World::new(name);
    (w.fleet.resume, w.fleet.last) = (true, Some(w.fleet.crafts[0].clone()));
    w
}

/// It brings the goggles down each time: every second power-on is without it, and says so
#[test]
fn the_loop_is_broken_after_one_round() {
    let mut w = world("rx-guard-loop");
    for (boot, starts) in [("b1", true), ("b2", false), ("b3", true), ("b4", false)] {
        // skipped or not, nothing else takes the radio by itself
        assert!(w.power_on(boot));
        assert!(!w.noted(), "{boot}: the note comes with the start, and goes with the skip");
        assert_eq!(w.starts(), starts, "{boot}");
        assert_eq!((w.noted(), w.fleet.resume), (starts, true), "{boot}");
        assert_eq!(w.said, if starts { "" } else { "Auto-start skipped: last start failed" });
    }
    // by hand it starts as ever, and that needs no note
    w.start(0);
    w.wait(200);
    assert!(w.wants().starts_with("analog R5") && !w.noted());
}

/// The last one is not in this version: nothing starts and nothing is said, and what is saved stays. With the receiver it is as before
#[test]
fn the_last_receiver_is_not_in_the_load() {
    for (source, last) in [(Source::Hdzero, "open_ofdm|R1|robin"), (Source::Fpvos, "fpvos|CH 15|Martin")] {
        let mut w = World::new("rx-guard-without");
        w.fleet = crate::fleet::parse(&format!("resume=1\nlast={last}\ncraft={last}\ncraft=none||mini\n"));
        w.without = Some(source);
        let saved = w.fleet.text();
        for boot in ["b1", "b2"] {
            assert!(!w.power_on(boot), "{last}: a look for drones may begin");
            w.wait(20_000);
            assert_eq!((w.said.as_str(), w.wants().trim(), w.place), ("", "", Place::Home), "{last} {boot}");
            assert!(!w.noted() && w.fleet.text() == saved, "{last} {boot}");
        }
        w.without = None;
        assert!(w.power_on("b3"), "{last}");
        w.wait(2_000);
        assert!(w.wants().starts_with(source.about().id), "{last}: {}", w.wants());
    }
}

/// By hand, should a press get through: said, nothing starts, and another one starts as ever
#[test]
fn a_press_on_one_that_is_not_in_the_load() {
    let mut w = World::new("rx-guard-pressed");
    w.fleet = crate::fleet::parse("craft=open_ofdm|R1|robin\ncraft=analog|R5|quad\n");
    w.without = Some(Source::Hdzero);
    let saved = w.fleet.text();
    w.start(0);
    w.wait(2000);
    assert_eq!((w.said.as_str(), w.wants().trim(), w.fleet.text() == saved), ("HDZero not supported", "", true));
    w.start(1);
    w.wait(2000);
    assert!(w.wants().starts_with("analog R5"));
}

/// Nothing new can be written: the pilot's stop goes through, a start does not
#[test]
fn stopped_on_a_full_storage() {
    let mut w = world("rx-guard-full");
    assert!(w.power_on("b1") && w.starts());
    w.runs();
    let full = w.d.path("run/radio/want.tmp");
    fs::create_dir(&full).unwrap();
    w.turn(|r, _, t, _| r.stop(t));
    assert_eq!((w.r.doing, w.wants().trim_end()), (Doing::Stopping, "none  0"), "{}", w.said);
    w.lock = None;
    w.wait(5_000);
    assert_eq!((w.r.doing, w.phase()), (Doing::Idle, Phase::Off));
    w.start(0);
    w.wait(2_000);
    assert!(w.wants().starts_with("none"), "{}", w.wants());
}

/// Home ends in the middle of the pilot's stop. The next one writes it to its end, and says so as long as that does not work
#[test]
fn a_stop_that_the_next_home_finishes() {
    let mut w = world("rx-guard-half");
    assert!(w.power_on("b1") && w.starts());
    w.runs();
    let want = fs::read_to_string(w.d.path("run/radio/want")).unwrap();
    w.d.put("run/radio/want", format!("\n{}", &want[1..]), 1);
    let full = w.d.path("run/radio/want.tmp");
    fs::create_dir(&full).unwrap();
    let may = |mode| fs::set_permissions(w.d.path("run/radio/want"), fs::Permissions::from_mode(mode)).unwrap();
    may(0o444);
    w.radio = Radio::open(w.d.as_ref(), &w.d.path("boot"), &PLACES, Link { connected: Sure::No, losses: Some(0) }, w.now).unwrap();
    w.r = Receive::new(w.d.path(""));
    w.wait(300);
    assert_eq!((&*w.said, w.phase()), ("Storage error: still stopping", Phase::Stopping));
    w.said.clear();
    w.wait(6_000);
    assert_eq!(&*w.said, "Storage error: still stopping");
    fs::set_permissions(w.d.path("run/radio/want"), fs::Permissions::from_mode(0o644)).unwrap();
    w.wait(200);
    assert_eq!((w.wants().trim_end(), w.phase()), ("none  0", Phase::Stopping));
    w.lock = None;
    w.wait(5_000);
    assert_eq!(w.phase(), Phase::Off);
}

/// It cannot change: its picture stays, the request goes back to the old channel, and the user reads why
#[test]
fn another_channel_refused() {
    for told in [true, false] {
        let mut w = World::new("rx-refused");
        w.analog_runs();
        w.wait(4_000);
        let to = Craft { channel: "R1".into(), ..w.r.running.clone() };
        w.turn(|r, _, t, _| r.change(t, to));
        assert_eq!(w.wants(), "analog R1 0");
        if told {
            let want = fs::read_to_string(w.d.path("run/radio/want")).unwrap();
            let seq = crate::notes::field(&want, "seq").unwrap().to_owned();
            w.d.put("run/radio/why", format!("seq={seq}\nsource=analog\nstays=1\nwhy=Drone armed\n"), 1);
        }
        // each second, and it is still on the old one; with that alone Home knows it when the reason could not be written
        w.d.put("run/radio/status", "source=analog\nchannel=R5\nvideo=1\n", 1);
        w.wait(if told { 1_000 } else { 11_000 });
        let why = if told { "Channel not changed: drone armed" } else { "Channel not changed: no answer" };
        assert_eq!((w.wants(), w.phase(), &*w.said), ("analog R5 1".into(), Phase::Up, why));
        assert_eq!((w.r.doing, &*w.r.running.channel, w.place), (Doing::Running, "R5", Place::Live));
        // one that gives up is still taken back
        let want = fs::read_to_string(w.d.path("run/radio/want")).unwrap();
        let seq = crate::notes::field(&want, "seq").unwrap().to_owned();
        w.d.put("run/radio/why", format!("seq={seq}\nsource=analog\nwhy=The radio did not start\n"), 1);
        w.wait(1_000);
        assert_eq!(w.wants(), "none  0");
    }
}

/// Home ends right after it asked for a channel that is then refused. The next one goes back to the picture's channel, not before 10 s:
/// a receiver may take its time to change
#[test]
fn another_channel_refused_while_home_starts() {
    let mut w = World::new("rx-refused-home");
    w.analog_runs();
    w.wait(4_000);
    let to = Craft { channel: "R1".into(), ..w.r.running.clone() };
    w.turn(|r, _, t, _| r.change(t, to));
    assert_eq!(w.wants(), "analog R1 0");
    w.radio = Radio::open(w.d.as_ref(), &w.d.path("boot"), &PLACES, Link { connected: Sure::No, losses: Some(0) }, w.now).unwrap();
    w.r = Receive::new(w.d.path(""));
    w.turn(|r, _, t, _| r.take_over(t));
    w.d.put("run/radio/status", "source=analog\nchannel=R5\nvideo=1\n", 1);
    w.wait(9_000);
    assert_eq!((w.wants(), &*w.r.wanted.channel), ("analog R1 1".into(), "R1"));
    w.wait(2_000);
    assert_eq!((w.wants(), w.phase(), &*w.said), ("analog R5 1".into(), Phase::Up, "Channel not changed: no answer"));
    assert_eq!((w.r.doing, &*w.r.running.channel, w.place), (Doing::Running, "R5", Place::Live));
}

#[test]
fn stopped_in_order() {
    let mut w = world("rx-guard-stop");
    assert!(w.power_on("b1") && w.starts());
    w.runs();
    w.turn(|r, _, t, _| r.stop(t));
    w.wait(200);
    assert!(w.noted(), "it still has the radio");
    w.lock = None;
    w.wait(300);
    assert_eq!((w.r.doing, w.noted()), (Doing::Idle, false));
    assert!(w.power_on("b2") && w.starts());
    // given up before it was there
    w.turn(|r, _, t, _| r.cancel(t));
    // nobody has the radio, and it has had its rest
    w.wait(5_000);
    assert_eq!((w.phase(), w.noted()), (Phase::Off, false));
    // the goggles are switched off from Home
    assert!(w.power_on("b3") && w.starts());
    w.runs();
    assert!(w.noted());
    w.r.ended_in_order();
    assert!(!w.noted() && w.power_on("b4") && w.starts());
}

#[test]
fn a_cut_after_two_minutes() {
    let mut w = world("rx-guard-cut");
    assert!(w.power_on("b1") && w.starts());
    w.runs();
    w.wait(119_000);
    assert!(w.noted());
    w.wait(1_500);
    assert!(!w.noted());
    assert!(w.power_on("b2") && w.starts());
}

/// Only what runs counts, also when Home itself was started again meanwhile
#[test]
fn two_minutes_without_a_break() {
    let mut w = world("rx-guard-break");
    assert!(w.power_on("b1") && w.starts());
    w.wait(20_000);
    w.runs();
    w.wait(100_000);
    w.home_begins();
    assert_eq!((w.r.doing, w.phase(), w.noted()), (Doing::Running, Phase::Up, true));
    w.wait(100_000);
    assert!(w.noted());
    w.wait(21_000);
    assert!(!w.noted());
}

/// It crashes alone: that is no end in order
#[test]
fn a_crash_leaves_the_note() {
    let mut w = world("rx-guard-crash");
    assert!(w.power_on("b1") && w.starts());
    w.runs();
    w.lock = None;
    w.wait(300);
    assert!(w.noted());
    assert!(w.power_on("b2") && !w.starts());
    assert_eq!(w.said, "Auto-start skipped: last start failed");
}

#[test]
fn without_a_note_no_start() {
    let mut w = world("rx-guard-full");
    // nothing can be renamed over a folder that is not empty
    let there = w.d.path(NOTE);
    assert!(w.power_on("b1"));
    fs::create_dir_all(there.join("x")).unwrap();
    assert!(!w.starts());
    assert_eq!((w.r.doing, w.place, &*w.said), (Doing::Idle, Place::Home, "Auto-start skipped: storage error"));
    w.wait(120_000);
    assert_eq!(w.wants(), "  ");
    fs::remove_dir_all(there).unwrap();
    assert!(w.power_on("b2") && w.starts());
}

/// One that is refused has not begun
#[test]
fn a_refused_start_leaves_no_note() {
    let mut w = world("rx-guard-refused");
    if let Some(last) = &mut w.fleet.last {
        last.channel = "R9".into();
    }
    assert!(w.power_on("b1") && !w.starts());
    assert_eq!((&*w.said, w.noted()), ("no such channel", false));
}

/// Switched off meanwhile, or DJI chosen last: the old note goes without a word
#[test]
fn an_old_note_that_nobody_needs() {
    let mut w = world("rx-guard-old");
    w.d.put(NOTE, "boot=b1\nat=1\n", 1);
    w.fleet.resume = false;
    assert!(!w.power_on("b2"));
    assert!(!w.noted() && w.said.is_empty() && !w.starts());
}
