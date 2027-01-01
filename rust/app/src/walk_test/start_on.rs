//! "Start on: Scan", from the tile on Home to the channel that is chosen, with the radio's own channel on the way.

use std::fs;

use home_pages::fleet::{load, parse};
use home_pages::receive::Doing;

use super::radio_wish::Radio;
use super::*;

const SCANS: &str = "receiver=analog|E2|used\nstart.analog=scan\ncraft=analog|R5|Swift 75\n";

pub(super) fn all(w: &World) {
    a_press(w);
    a_choice(w);
    a_drone(w);
    with_a_dji_drone(w);
    in_the_air(w);
    first_start(w);
    on_the_web_page(w);
    the_radios_channel(w);
    a_question_over_a_scan(w);
    before_the_auto_start(w);
}

/// Nothing is in the air, and this is what was chosen
fn home(w: &World, fleet: &str) -> App {
    let mut app = w.calm(Air::Nothing);
    app.fleet = parse(fleet);
    app.go(Place::Home, 0);
    app
}

fn press_analog(app: &mut App) {
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    app.key(Key::Ok);
    app.tile_let_go();
}

fn scans(w: &World, app: &App) -> bool {
    app.place == Place::Channel && app.receive.doing == Doing::Scanning && w.want().contains("channel=scan\n")
}

fn a_press(w: &World) {
    let mut app = home(w, SCANS);
    press_analog(&mut app);
    later(&mut app, 300);
    assert!(scans(w, &app), "{:?} {}", app.place, w.want());
    // nothing is heard: the page stays, on the last channel
    let lock = w.hold();
    w.put("run/radio/levels", "5705 -95 0\nnow 5705\n");
    later(&mut app, 60_000);
    assert!(scans(w, &app) && app.sel == -1, "{:?} {}", app.place, app.sel);
    app.key(Key::Back);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=E2\n"), "{:?} {}", app.place, w.want());
    // without the setting
    drop((app, lock));
    let mut app = home(w, &SCANS.replace("start.analog=scan\n", ""));
    press_analog(&mut app);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=E2\n"), "{:?} {}", app.place, w.want());
}

fn a_choice(w: &World) {
    let mut app = home(w, SCANS);
    press_analog(&mut app);
    later(&mut app, 300);
    let lock = w.hold();
    app.key(Key::Right);
    app.key(Key::Ok);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=E3\n"), "{:?} {}", app.place, w.want());
    w.put("run/radio/status", "source=analog\nchannel=E3\nvideo=1\n");
    later(&mut app, 1500);
    assert_eq!((app.place, &*app.fleet.receivers[1], app.fleet.scans[1]), (Place::Live, "E3", true));
    let saved = load(&app.places.fleet());
    assert_eq!((&*saved.receivers[1], saved.scans[1]), ("E3", true));
    // its tile leads to its picture while it runs
    let was = w.want();
    app.go(Place::Home, 0);
    press_analog(&mut app);
    later(&mut app, 300);
    assert_eq!((app.place, w.want()), (Place::Live, was));
    drop(lock);
}

/// A drone's tile has a channel of its own
fn a_drone(w: &World) {
    let mut app = home(w, SCANS);
    app.focus = Focus { line: Line::Craft, ..Focus::default() };
    app.key(Key::Ok);
    app.tile_let_go();
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=R5\n"), "{:?} {}", app.place, w.want());
}

/// Asked first; and whatever is answered, Back leads out
fn with_a_dji_drone(w: &World) {
    let mut app = w.calm(Air::StateUnknown);
    app.fleet = parse(SCANS);
    app.go(Place::Home, 0);
    let was = w.want();
    press_analog(&mut app);
    assert_eq!((app.place, w.want()), (Place::Ground, was.clone()));
    press(&mut app, Key::Ok);
    assert_eq!((app.place, w.want()), (Place::Channel, was.clone()), "Cancel: the channels without a scan");
    press(&mut app, Key::Back);
    assert_eq!((app.place, w.want()), (Place::Ground, was.clone()), "the last channel, and that is asked, too");
    press(&mut app, Key::Ok);
    press(&mut app, Key::Back);
    assert_eq!((app.place, w.want()), (Place::Home, was));
}

fn in_the_air(w: &World) {
    let mut app = w.calm(Air::Armed);
    app.fleet = parse(SCANS);
    app.go(Place::Home, 0);
    let was = w.want();
    press_analog(&mut app);
    later(&mut app, 300);
    assert_eq!(w.want(), was);
    backs(&mut app, "a scan with an armed drone");
}

/// No last channel: its channels open either way, and Back is Home
fn first_start(w: &World) {
    for set in ["", "start.analog=scan\n"] {
        let mut app = home(w, set);
        press_analog(&mut app);
        later(&mut app, 300);
        assert!(scans(w, &app), "{set:?}: {:?}", app.place);
        press(&mut app, Key::Back);
        assert_eq!(app.place, Place::Home, "{set:?}");
    }
}

fn on_the_web_page(w: &World) {
    let mut app = home(w, SCANS);
    let at = app.parts.place("analog").unwrap();
    let place = Place::Part as i32;
    let page = web::ask(w, &mut app, &format!("change\npage\n{place}\n{at}"));
    let row = web::row(&page, "Start on");
    assert!(row.ends_with("\nScan"), "{row}");
    let after = web::ask(w, &mut app, &format!("sure\nright\n{place}\n{at}\n{row}"));
    assert!(web::row(&after, "Start on").ends_with("\nLast channel") && !app.fleet.scans[1], "{after}");
    app.web_rests();
    assert!(!load(&app.places.fleet()).scans[1], "it is kept");
}

/// It wins over the scan: at once when the service says so, else after a question that leaves the scan as it is
fn the_radios_channel(w: &World) {
    let mut r = Radio(w, 1000);
    let scan = || {
        let mut app = home(w, SCANS);
        press_analog(&mut app);
        later(&mut app, 300);
        assert!(scans(w, &app));
        app
    };
    let mut app = scan();
    let lock = w.hold();
    r.channel(5658, "R1", "analog", 0);
    later(&mut app, 300);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=R1\n"), "{:?} {}", app.place, w.want());
    assert_eq!(r.said("channel"), "Analog R1 starting");
    drop((app, lock));
    for yes in [false, true] {
        let mut app = scan();
        let lock = w.hold();
        r.channel(5658, "R1", "analog", 1);
        later(&mut app, 1200);
        assert!(app.place == Place::VtxAsk && w.want().contains("channel=scan\n"), "{:?} {}", app.place, w.want());
        if yes {
            app.key(Key::Right);
        }
        app.key(Key::Ok);
        later(&mut app, 300);
        let _lock = lock;
        let said = r.said("channel");
        if yes {
            later(&mut app, 300);
            assert!(app.place == Place::Starting && w.want().contains("channel=R1\n") && said == "Analog R1 starting", "{:?} {said}", app.place);
        } else {
            assert!(scans(w, &app) && said == "R1 not set", "{:?} {said}", app.place);
            app.key(Key::Back);
            later(&mut app, 300);
            assert!(w.want().contains("channel=E2\n"), "Back goes to the last channel still: {}", w.want());
        }
    }
    ["channel", "channel.said"].iter().for_each(|f| w.away(&format!("run/radio/backpack.{f}")));
    w.away("run/radio/levels");
    assert!(fs::metadata(w.0.join("run/radio/levels")).is_err());
}

/// Looked at again while it stands: a DJI drone is lost or armed. Then no channel is set
fn a_question_over_a_scan(w: &World) {
    let mut r = Radio(w, 2000);
    for (what, air) in [("", None), ("lost", Some(Air::Lost)), ("armed", Some(Air::Armed))] {
        let mut app = home(w, SCANS);
        press_analog(&mut app);
        later(&mut app, 300);
        let lock = w.hold();
        r.channel(5658, "R1", "analog", 1);
        later(&mut app, 1200);
        assert!(app.place == Place::VtxAsk && w.want().contains("channel=scan\n"), "{what}: {:?} {}", app.place, w.want());
        app.key(Key::Right);
        if let Some(air) = air {
            w.air(air);
            later(&mut app, 1500);
            assert_ne!(app.place, Place::VtxAsk, "{what}");
        }
        app.key(Key::Ok);
        later(&mut app, 300);
        assert_eq!(w.want().contains("channel=R1\n"), air.is_none(), "{what}: {:?} {}", app.place, w.want());
        assert_eq!(r.said("channel"), if air.is_none() { "Analog R1 starting" } else { "R1 not set" }, "{what}");
        w.air(Air::Nothing);
        drop((app, lock));
    }
    ["channel", "channel.said"].iter().for_each(|f| w.away(&format!("run/radio/backpack.{f}")));
}

/// The goggles may have been restarted in flight: no scan before the last channel was tried
fn before_the_auto_start(w: &World) {
    let mut app = home(w, SCANS);
    app.receive.resume(app.now);
    press_analog(&mut app);
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("channel=E2\n"), "{:?} {}", app.place, w.want());
}
