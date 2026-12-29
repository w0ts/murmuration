//! A receiver crashes, alone or with Home and DJI's user interface.

use std::fs;

use home_disk::{Radio, PLACES};
use home_radio::{Link, Phase, Sure};
use home_ui::Key;

use super::{World, FREE, LINKED, LOST};
use crate::home::Place;
use crate::receive::{Crash, Doing, Receive};

const ARMED: &str = "boot=b1\npid=1\nlinked=1\nlost=0\narmed=1\n";
const PICTURE: &str = "source=analog\nchannel=R5\nvideo=1\n";

impl World {
    /// `firmware`: its own is still on the radio; else DJI's is back
    fn crashes(&mut self, firmware: bool) {
        self.lock = None;
        let note = self.d.path("data/analog/radio");
        if firmware {
            fs::write(note, "b1\n").unwrap();
        } else if note.exists() {
            fs::remove_file(note).unwrap();
        }
    }

    fn analog_comes(&mut self) {
        self.comes("data/analog", "service.lock", PICTURE);
        self.wait(300);
    }

    /// The next Home knows only the files
    fn next_home(&mut self) {
        let link = Link { connected: Sure::No, losses: Some(0) };
        self.radio = Radio::open(self.d.as_ref(), &self.d.path("boot"), &PLACES, link, self.now).unwrap();
        self.r = Receive::new(self.d.path(""));
        self.place = Place::Home;
        self.turn(|r, _, t, _| r.take_over(t));
    }
}

fn world(name: &str) -> World {
    let mut w = World::new(name);
    fs::create_dir_all(w.d.path("run/home")).unwrap();
    w.now = 1_000_000;
    w.analog_runs();
    w
}

/// No "none" in between, and the picture's page stays
#[test]
fn with_the_radio_it_has() {
    let mut w = world("rx-crash");
    let picture_at = w.r.picture_at;
    w.crashes(true);
    w.wait(100);
    assert_eq!((w.wants(), w.phase()), ("analog R5 0".into(), Phase::Starting));
    assert_eq!((w.r.doing, w.r.crash, w.place), (Doing::Starting { quiet: false }, Crash::Back, Place::Starting));
    assert_eq!(w.r.picture_at, picture_at);
    w.analog_comes();
    assert_eq!((w.r.doing, w.place, w.wants()), (Doing::Running, Place::Live, "analog R5 1".into()));
    // on another page now, and it ends again: the user decides
    w.place = Place::Clips;
    w.crashes(true);
    w.wait(200);
    assert_eq!((w.r.doing, w.place, &*w.said, w.wants()), (Doing::Idle, Place::Clips, "quad has stopped", "none  0".into()));
    w.place = Place::Home;
    w.wait(100);
    assert_eq!((w.place, w.r.crash, w.r.comes_by_itself()), (Place::Failed, Crash::Again, false));
    // "Try again", and it works for longer than five minutes
    w.key(Key::Ok);
    w.crashes(false);
    w.wait(4_200);
    w.analog_comes();
    w.wait(300_000);
    w.crashes(true);
    w.wait(100);
    assert_eq!((w.wants(), w.r.crash), ("analog R5 0".into(), Crash::Back));
}

#[test]
fn on_another_page() {
    let mut w = world("rx-crash-away");
    w.place = Place::Clips;
    w.crashes(true);
    w.wait(200);
    assert_eq!((w.r.doing, w.place, &*w.said), (Doing::Starting { quiet: true }, Place::Clips, "quad stopped. Restarting"));
    w.analog_comes();
    assert_eq!((w.r.doing, w.place, &*w.said), (Doing::Running, Place::Clips, "quad restarted"));
}

/// While another channel was asked for, and before it said a word about it
#[test]
fn while_it_changes_the_channel() {
    let mut w = world("rx-crash-change");
    let to = crate::fleet::Craft { channel: "R1".into(), ..w.r.running.clone() };
    w.turn(|r, _, t, _| r.change(t, to));
    w.wait(100);
    assert_eq!((w.wants(), w.r.doing), ("analog R1 1".into(), Doing::Starting { quiet: true }));
    w.crashes(true);
    w.wait(100);
    assert_eq!((w.wants(), w.r.crash), ("analog R1 0".into(), Crash::Back));
}

/// In its own menu: the switch asks for that one
#[test]
fn on_the_channel_it_was_on() {
    let mut w = world("rx-crash-tuned");
    w.wait(4_000);
    w.d.put("run/radio/status", "source=analog\nchannel=R3\nvideo=1\n", 1);
    w.wait(1_100);
    w.crashes(true);
    w.wait(100);
    assert_eq!(w.wants(), "analog R3 0");
}

#[test]
fn djis_firmware_is_back() {
    let mut w = world("rx-crash-dji");
    w.crashes(false);
    w.wait(200);
    assert_eq!((w.wants(), w.place, w.r.comes_by_itself()), ("none  0".into(), Place::Failed, true));
    w.wait(1_600);
    assert_eq!((w.r.doing, w.r.crash, w.place), (Doing::Starting { quiet: false }, Crash::Back, Place::Starting));
    // Cancel ends the waiting, a recording holds it up, an aircraft ends it
    for (what, dji) in [("cancel", FREE), ("play", FREE), ("", LINKED), ("", LOST), ("", "")] {
        let mut w = world("rx-crash-waits");
        w.crashes(false);
        w.wait(200);
        w.dji(dji);
        match what {
            "cancel" => {
                w.key(Key::Right);
                w.key(Key::Ok);
            }
            "play" => w.place = Place::Play,
            _ => {}
        }
        w.wait(20_000);
        assert_eq!((w.wants(), w.r.doing), ("none  0".into(), Doing::Idle), "{what} {dji}");
        w.wait(41_000);
        assert!(!w.r.comes_by_itself(), "{what} {dji}");
    }
}

#[test]
fn over_an_armed_aircraft() {
    for firmware in [false, true] {
        let mut w = world("rx-crash-armed");
        w.d.put("run/radio/flying", "", 1);
        w.crashes(firmware);
        w.wait(200);
        assert_eq!((w.wants(), w.r.doing, w.place), ("none  0".into(), Doing::Idle, Place::Home));
        assert_eq!(w.said, "quad has stopped. Not restarted: drone armed");
    }
}

#[test]
fn the_user_ended_it_elsewhere() {
    for firmware in [false, true] {
        let mut w = world("rx-left");
        w.d.put("run/radio/left", "analog\n", 1);
        w.crashes(firmware);
        w.wait(200);
        assert_eq!((w.r.doing, w.place, &*w.said, w.r.crash), (Doing::Idle, Place::Home, "quad has stopped", Crash::No));
    }
}

/// DJI's user interface crashed, and all of ours with it. What the next Home does
#[test]
fn everybody_crashes() {
    const NOW: i32 = 0;
    const LATER: i32 = 1;
    const NOT: i32 = 2;
    for (what, firmware, before, dji, then) in [
        ("the receiver's firmware is still there", true, None, FREE, NOW),
        ("DJI's is back, no DJI drone", false, None, FREE, LATER),
        ("DJI's is back, a drone is connected", false, None, LINKED, NOT),
        ("DJI's is back, a drone was lost", false, None, LOST, NOT),
        ("DJI's is back, a drone is armed", false, None, ARMED, NOT),
        ("DJI's is back, nobody tells of DJI", false, None, "", NOT),
        ("the second time in five minutes", true, Some(60_000), FREE, NOT),
        ("the last time is long ago", true, Some(400_000), FREE, NOW),
    ] {
        let mut w = world("rx-crash-all");
        w.crashes(firmware);
        w.dji(dji);
        if let Some(before) = before {
            w.d.put("run/home/revived", format!("boot=b1\nat={}\n", w.now - before), 1);
        }
        w.now += 5_000;
        w.next_home();
        w.wait(500);
        assert_eq!(w.wants() == "analog R5 0", then == NOW, "{what}: at once: {}", w.wants());
        w.wait(20_000);
        assert_eq!(w.wants() == "analog R5 0", then != NOT, "{what}: later: {}", w.wants());
        assert!(then != LATER || w.place == Place::Starting, "{what}: {:?}", w.place);
        if then != NOT {
            assert_eq!(&*w.r.wanted.name, "quad", "{what}");
            // the one after that remembers it
            w.next_home();
            w.crashes(true);
            w.wait(100);
            assert_eq!(fs::read_to_string(w.d.path("run/home/revived")).unwrap().lines().count(), 2, "{what}");
        }
    }
}
