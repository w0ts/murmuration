//! The right password counts as a login for the change that it came with: on the ground, beside a receiver and with a drone about. What the
//! web server says of each is in os/plugins/airdrop/src/home.rs; a wrong password does not come as far as Home (password_tests.rs there).

use home_pages::field::{Field, Kind};
use home_pages::region::{Zone, CHOSEN};
use home_pages::services::{Phase, Service, ServiceRow};

use super::web::{ask, row};
use super::web_buttons::at;
use super::*;

const GUEST: &str = "\nguest";

fn page(w: &World, app: &mut App, who: &str, place: Place) -> String {
    ask(w, app, &format!("{who}\npage\n{}\n0", place as i32))
}

fn press(w: &World, app: &mut App, who: &str, key: &str, seen: &str, label: &str) -> String {
    ask(w, app, &format!("{who}\n{key}\n{}\n{}", at(seen), row(seen, label)))
}

/// Whether it was changed: a plain setting, and something of a drone
fn changes(w: &World, app: &mut App, who: &str, seen: [&str; 2]) -> [bool; 2] {
    let was = (app.fleet.hold, app.fleet.crafts.clone());
    press(w, app, who, "right", seen[0], "Hold Back: stop receiver");
    let is_held = app.fleet.hold != was.0;
    press(w, app, who, "ok", seen[1], "Auto-connect");
    [is_held, app.fleet.crafts != was.1]
}

/// `words`: what the web server says of a guest without the password, and of everybody else
fn in_each(w: &World, app: &mut App, words: (&str, &str)) {
    let (none, beside) = words;
    let of = |more: &str| format!("{beside}{more}");
    for (who, wanted) in [
        (format!("{none}{GUEST}"), [false, false]),
        (of("kept\nguest"), [true, false]),
        (of("proven\nguest"), [true, true]),
        // the password counted for that change only
        (format!("{none}{GUEST}"), [false, false]),
        // a login or the cable, without it and with it
        (of("sure"), [true, true]),
        (of("proven"), [true, true]),
    ] {
        // the page of a guest, and that of somebody known: a login in another tab, or one that ended meanwhile
        for drawn in [format!("{none}{GUEST}"), of("sure")] {
            let seen = [Place::General, Place::Craft].map(|place| page(w, app, &drawn, place));
            assert_eq!(changes(w, app, &who, [&seen[0], &seen[1]]), wanted, "{who:?} on the page of {drawn:?}");
        }
    }
    // a guest's page has all rows and locks none. Each says that it wants the password, also after a change with it
    let seen = page(w, app, &format!("{none}{GUEST}"), Place::General);
    let after = press(w, app, &of("proven\nguest"), "right", &seen, "Hold Back: stop receiver");
    for page in [&seen, &after] {
        assert!(page.contains("\"beside\":true") && page.contains("\"sure\":1,\"once\":1") && !page.contains("\"off\""), "{page}");
    }
    let known = page(w, app, &of("sure"), Place::General);
    assert!(!known.contains("\"sure\""), "{known}");
}

/// With the password a region is chosen as with a login: after its warning
fn a_region(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let asks = Place::RegionAsk as i32;
    let word = |page: &str| page.split("\"word\":\"").nth(1).map(|t| t.split('"').next().unwrap().to_owned());
    let yes = |word: &str| format!("proven\nguest\nok\n{asks}\n1\n2\nSet USA and Canada\n\n{word}");
    assert!(ask(w, &mut app, &yes("")).contains("Read the warning first"));
    let fresh = word(&ask(w, &mut app, &format!("change\nguest\npage\n{asks}\n1"))).unwrap();
    let after = ask(w, &mut app, &yes(&fresh));
    let hand = |app: &App| app.parts.find("fpvos").and_then(|p| p.region.clone()).unwrap().hand;
    assert!(hand(&app) == Some(Zone::Usa) && tg::path(CHOSEN).exists(), "{after}");
    ask(w, &mut app, &format!("proven\nguest\nok\n{}\n{}", at(&after), row(&after, "DJI region file: unknown")));
    assert_eq!((hand(&app), tg::path(CHOSEN).exists()), (None, false));
}

/// The answer to a change with the password is a guest's: who watches from where is not in it
fn no_address(w: &World) {
    let mut app = w.calm(Air::Nothing);
    let choices = ["Off", "Open"].map(String::from).to_vec();
    let view = Field { kind: Kind::Choice, live: true, key: "view".into(), label: "Goggles view".into(), value: "Off".into(), choices, ..Field::default() };
    let watches = ServiceRow { id: "viewer".into(), label: "Watching".into(), value: "192.0.2.7".into(), ..ServiceRow::default() };
    app.core.now.list =
        vec![Service { id: "share".into(), name: "Sharing".into(), phase: Phase::On, fields: vec![view], rows: vec![watches], ..Service::default() }];
    for (who, is_told) in [("sure", true), ("proven", true), ("change\nguest", false), ("kept\nguest", false), ("proven\nguest", false)] {
        let seen = ask(w, &mut app, &format!("{who}\nservice\nshare"));
        let after = ask(w, &mut app, &format!("{who}\nchoose\n{}\n{}\nOpen", at(&seen), row(&seen, "Goggles view")));
        assert_eq!([&seen, &after].map(|page| page.contains("192.0.2.7")), [is_told; 2], "{who}: {after}");
    }
}

pub(super) fn all(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.now += 5000;
    in_each(w, &mut app, ("change", ""));
    drop(app);
    let (mut app, lock) = w.analog();
    app.now += 5000;
    in_each(w, &mut app, ("beside", "beside "));
    assert!(app.place == Place::Live && app.is_running(), "the picture stays");
    drop((app, lock));
    for air in FLIES {
        let mut app = w.calm(air);
        app.now += 5000;
        in_each(w, &mut app, ("read", "beside "));
    }
    a_region(w);
    no_address(w);
}
