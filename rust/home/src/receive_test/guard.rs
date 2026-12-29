//! The start by itself at power-on, and the note that keeps it from bringing the goggles down again and again.

use std::fs;

use home_disk::{Radio, PLACES};
use home_radio::{Link, Phase, Sure};

use super::{World, FREE};
use crate::channels::Source;
use crate::home::Place;
use crate::receive::{Doing, Receive};

const NOTE: &str = "data/home/autostart";
const PICTURE: &str = "source=analog\nchannel=R5\nvideo=1\n";

impl World {
    fn home_begins(&mut self) {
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
    fn power_on(&mut self, boot: &str) -> bool {
        self.lock = None;
        fs::remove_dir_all(self.d.path("run")).unwrap();
        for dir in ["run/radio", "run/home", "run/twotoz_analog", "run/fpvos", "run/open_ofdm"] {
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

/// HDZero was the last one, and this version is without it: said, nothing else starts, and what is saved stays
#[test]
fn the_last_receiver_is_not_in_the_load() {
    let mut w = World::new("rx-guard-without");
    w.fleet = crate::fleet::parse("resume=1\nlast=open_ofdm|R1|robin\nreceiver=open_ofdm|F4|used\ncraft=open_ofdm|R1|robin\ncraft=analog|R5|quad\n");
    w.without = Some(Source::Hdzero);
    let saved = w.fleet.text();
    for boot in ["b1", "b2"] {
        assert!(w.power_on(boot));
        w.wait(20_000);
        assert_eq!((w.said.as_str(), w.wants().trim(), w.place), ("HDZero not supported", "", Place::Home), "{boot}");
        assert!(!w.noted() && w.fleet.text() == saved, "{boot}");
    }
    // by hand: the same, and another drone starts as ever
    w.start(0);
    w.wait(2000);
    assert_eq!((w.said.as_str(), w.wants().trim(), w.fleet.text() == saved), ("HDZero not supported", "", true));
    w.start(1);
    w.wait(2000);
    assert!(w.wants().starts_with("analog R5"));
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
