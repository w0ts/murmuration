//! "Start on: Scan" and what begins by itself: that is on the last channel, always. And what Back does in a scan that a press began.

use std::fs;

use super::{World, LINKED};
use crate::channels::Source;
use crate::fleet::{parse, Craft};
use crate::home::Place;
use crate::receive::Doing;

/// It was on E2 last, and starts at power-on
const FLEET: &str = "resume=1\nlast=analog|E2|\nreceiver=analog|E2|used\nstart.analog=scan\n";

/// Analog says this once a second, for so long. The text is of E2
fn says(w: &mut World, what: &str, ms: i64) {
    let end = w.now + ms;
    while w.now < end {
        w.d.put("run/radio/status", format!("source=analog\nchannel=E2\n{what}at={}\n", w.now), w.now);
        w.wait(1_000);
    }
}

/// Power-on, and it runs on E2 without a word so far
fn on(name: &str, fleet: &str) -> World {
    let mut w = World::new(name);
    w.fleet = parse(fleet);
    assert!(w.power_on("b1"));
    w.wait(2_000);
    assert_eq!(w.wants(), "analog E2 0");
    w.comes("data/analog", "service.lock", &format!("source=analog\nchannel=E2\nvideo=0\nsignal=0\nat={}\n", w.now));
    w.wait(300);
    assert_eq!((w.r.doing, w.place), (Doing::Running, Place::Live));
    w
}

/// Without a picture for long: a drone may be flying there, too far away for one
fn stays(w: &mut World, how: &str) {
    says(w, "video=0\nsignal=0\n", 60_000);
    assert!(w.r.doing == Doing::Running && w.wants() == "analog E2 1", "{how}: {:?} {}", w.r.doing, w.wants());
}

#[test]
fn never_by_itself() {
    let mut w = on("rx-on-scan", FLEET);
    stays(&mut w, "power-on");
    w.place = Place::Home;
    w.wait(200);
    w.place = Place::Live;
    stays(&mut w, "a menu");

    // its firmware is still on the radio
    w.crashes(true);
    w.wait(200);
    assert_eq!((w.r.doing, w.wants()), (Doing::Starting { quiet: false }, "analog E2 0".into()));
    w.comes("data/analog", "service.lock", "source=analog\nchannel=E2\nvideo=0\n");
    w.wait(300);
    stays(&mut w, "it came back at once");

    // Home is started again, and the receiver goes on
    let lock = w.lock.take();
    w.home_begins();
    w.lock = lock;
    w.place = Place::Live;
    stays(&mut w, "another Home");
}

/// "Start on" is changed while it runs: that counts for the next press
#[test]
fn changed_while_it_runs() {
    let mut w = on("rx-on-changed", &FLEET.replace("start.analog=scan\n", ""));
    w.fleet = crate::start_on::turned(&w.fleet, Source::Analog);
    stays(&mut w, "changed to a scan");
    assert!(w.fleet.text().contains("start.analog=scan\n"));
}

/// A DJI drone may be on: that is asked first, and Back goes to the last channel all the same
#[test]
fn a_question_before_the_scan() {
    for yes in [true, false] {
        let mut w = World::new("rx-on-ground");
        w.dji(LINKED);
        w.place = Place::Channel;
        w.turn(|r, _, t, _| r.scan(t, Source::Analog));
        w.r.back = Some(Craft { source: Source::Analog, channel: "E2".into(), ..Craft::default() });
        w.wait(1_000);
        assert_eq!((w.place, w.wants()), (Place::Ground, "  ".into()));
        if yes {
            w.yes();
        } else {
            w.key(home_ui::Key::Ok);
        }
        w.wait(300);
        assert_eq!((w.place, w.r.doing == Doing::Scanning), (Place::Channel, yes));
        assert_eq!(w.r.back.as_ref().map(|c| &*c.channel), Some("E2"));
    }
}

fn e2_comes(w: &mut World) {
    w.comes("data/analog", "service.lock", "source=analog\nchannel=E2\nvideo=1\nsignal=2\n");
    w.wait(300);
    assert_eq!(w.r.doing, Doing::Running);
}

/// DJI's firmware is back on the radio, and no DJI drone is there: it comes back on its channel, and nothing scans on the way
#[test]
fn a_crash_with_djis_firmware_back() {
    let mut w = on("rx-on-dji-back", FLEET);
    w.crashes(false);
    w.wait(200);
    assert_eq!((w.place, w.wants(), w.r.comes_by_itself()), (Place::Failed, "none  0".into(), true));
    for _ in 0..200 {
        if w.wants() != "none  0" {
            break;
        }
        w.wait(100);
        assert!(!w.wants().contains("scan") && w.r.doing != Doing::Scanning, "{} {:?}", w.wants(), w.r.doing);
    }
    assert_eq!((w.wants(), w.place), ("analog E2 0".into(), Place::Starting));
    e2_comes(&mut w);
    stays(&mut w, "it came back later");
}

/// Also when it is given up: the goggles may have been restarted in flight
#[test]
fn while_the_auto_start_waits() {
    let mut w = World::new("rx-on-waits");
    w.fleet = parse(FLEET);
    assert!(!w.r.goes_on() && w.power_on("b1") && w.r.goes_on());
    w.place = Place::Clips; // it waits for the first page
    w.wait(5_000);
    assert!(w.r.goes_on());
    w.wait(60_000);
    assert!(w.r.goes_on() && w.wants() != "analog E2 0", "it is not started any more: {}", w.wants());
    // a receiver that comes up ends it
    let e2 = Craft { source: Source::Analog, channel: "E2".into(), ..Craft::default() };
    w.turn(|r, _, t, _| r.start(t, e2));
    w.wait(200);
    e2_comes(&mut w);
    assert!(!w.r.goes_on());
}

/// "Auto-start skipped", "Not resumed": the same, and only for this start of the goggles
#[test]
fn after_an_auto_start_that_did_not_come() {
    let mut w = World::new("rx-on-skipped");
    w.fleet = parse(FLEET);
    w.d.put("data/home/autostart", "boot=b0\nat=1\n", 1);
    assert!(w.power_on("b1"));
    assert_eq!((w.said.as_str(), w.r.goes_on()), ("Auto-start skipped: last start failed", true));
    w.home_begins();
    assert!(w.r.goes_on(), "the next Home knows it");
    // the note cannot be written
    let note = w.d.path("data/home/autostart");
    assert!(w.power_on("b2"));
    fs::create_dir_all(note.join("x")).unwrap();
    w.wait(2_000);
    assert_eq!((w.said.as_str(), w.r.goes_on()), ("Auto-start skipped: storage error", true));
    fs::remove_dir_all(note).unwrap();
    assert!(w.power_on("b3"));
    w.dji(&LINKED.replace("b1", "b3"));
    w.wait(200);
    assert_eq!((w.said.as_str(), w.r.goes_on()), ("Not resumed: DJI drone connected", true));
}

/// Whatever becomes of the page that says so, and of Home, until one runs or the user stops one
#[test]
fn after_one_that_ended_by_itself() {
    let fell = |name: &str| {
        let mut w = on(name, FLEET);
        w.d.put("run/radio/flying", "", 1);
        w.crashes(false);
        w.wait(200);
        assert_eq!((w.r.doing, w.place, w.r.comes_by_itself(), w.r.goes_on()), (Doing::Idle, Place::Home, false, true), "armed");
        fs::remove_file(w.d.path("run/radio/flying")).unwrap();
        w
    };
    let e2 = || Craft { source: Source::Analog, channel: "E2".into(), ..Craft::default() };
    let mut w = fell("rx-on-fell");
    w.home_begins();
    w.wait(200);
    assert!(w.r.goes_on(), "the next Home knows it");
    // a start that does not come up
    w.turn(|r, _, t, _| r.start(t, e2()));
    w.wait(50_000);
    assert!(w.place == Place::Failed && w.r.goes_on(), "{:?}", w.place);
    // cancelled on that page
    w.key(home_ui::Key::Right);
    w.key(home_ui::Key::Ok);
    assert!(w.place == Place::Home && w.r.goes_on(), "{:?}", w.place);
    w.turn(|r, _, t, _| r.start(t, e2()));
    w.wait(200);
    e2_comes(&mut w);
    assert!(!w.r.goes_on(), "it runs");
    let lock = w.lock.take();
    w.home_begins();
    w.lock = lock;
    assert!(!w.r.goes_on(), "nor does the next Home");
    w.wait(200);
    // with the user's own stop there is nothing to go on with
    assert!(w.turn(|r, _, t, _| r.stop(t)));
    w.lock = None;
    w.wait(500);
    assert!(w.r.doing == Doing::Idle && !w.r.goes_on(), "{:?}", w.r.doing);
    // another start of the goggles
    let mut w = fell("rx-on-fell-boot");
    w.fleet.resume = false;
    assert!(!w.power_on("b2") && !w.r.goes_on());
}
