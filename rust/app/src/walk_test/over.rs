//! What lies over a picture, and the way back to it: Left, the panels, and Back from wherever Home has got to.

use home_pages::bar::{self, Kind};

use super::*;
use crate::run::Start;

const SETTINGS: &str = "settings\n";

pub fn all(w: &World) {
    left(w);
    started_by_left(w);
    settings_over_a_receiver(w);
    sides(w);
    back_from_everywhere(w);
    back_out_of_menus(w);
    another_button_between(w);
}

/// A whole page: over DJI's picture only when it is sure that nobody is there
fn left(w: &World) {
    for a in FLIES.into_iter().chain([Air::Nothing]) {
        let mut app = w.fresh(a);
        let closed = closes(&mut app);
        assert_eq!(asked_at(&mut app, closed + 5000, SETTINGS), a == Air::Nothing, "{a:?}: Left");
        if a != Air::Nothing {
            assert!(app.screen.is_none(), "{a:?}: refused, and yet it has a window");
            assert!(asked_at(&mut app, closed + 10_000, ""), "{a:?}: Back is dead after a refused Left");
        }
    }
    let mut app = w.fresh(Air::Nothing);
    let closed = closes(&mut app);
    w.air(Air::Armed);
    assert!(!asked_at(&mut app, closed + 5000, SETTINGS), "armed after core.display had asked");
    // the user has answered for this loss
    w.put("run/radio/answered", &format!("boot={BOOT}\nlost=1\n"));
    let mut app = w.fresh(Air::Lost);
    let closed = closes(&mut app);
    assert!(asked_at(&mut app, closed + 5000, SETTINGS), "lost and answered: Left is dead");
    w.away("run/radio/answered");
}

/// core.display starts Home for it, and a drone can have come since
fn started_by_left(w: &World) {
    for a in FLIES.into_iter().chain([Air::Nothing]) {
        let mut app = w.fresh(a);
        app.next.screen = i64::MAX; // without a window here
        let start = app.allowed(Start::Settings);
        app.first_look(start);
        app.begin_by_itself(start);
        let is_free = a == Air::Nothing;
        let there = if is_free { Place::Status } else { Place::Live };
        assert_eq!((app.place, app.search.due, w.want()), (there, is_free, String::new()), "{a:?}");
    }
    // without the switch nobody knows
    let mut app = w.fresh(Air::Nothing);
    app.radio = None;
    let start = app.allowed(Start::Settings);
    app.first_look(start);
    assert_eq!((start, app.place), (Start::Hidden, Place::Live));
}

/// With the picture seen through them on every page of theirs, whatever flies; from Home itself never
fn settings_over_a_receiver(w: &World) {
    let (mut app, _lock) = w.analog();
    let was = w.want();
    app.open_bar(Key::Left, Key::Left);
    assert_eq!((app.place, app.frame()), (Place::Status, Some(bar::LEFT)));
    let mut seen = vec![];
    for key in [Key::Down, Key::Right, Key::Back, Key::Up, Key::Up, Key::Up, Key::Up, Key::Ok, Key::Back] {
        later(&mut app, 1500);
        app.key(key);
        assert_eq!(app.frame(), Some(bar::LEFT), "{key:?}: on {:?}", app.place);
        seen.push(app.place);
    }
    assert!(seen.contains(&Place::Receivers) && seen.contains(&Place::Power) && seen.contains(&Place::General), "{seen:?}");
    app.key(Key::Back);
    assert_eq!((app.place, was == w.want()), (Place::Live, true));
    app.go(Place::Home, 0);
    app.open_settings();
    assert_eq!(app.frame(), None, "Settings from Home");
    w.air(Air::Armed);
    app.go(Place::Live, 0);
    app.places.hides = true;
    app.next.screen = i64::MAX;
    let now = app.now + 5000;
    assert!(asked_at(&mut app, now, SETTINGS), "over a receiver of ours Left is refused");
}

/// A panel lies on the side of the push, whatever "Up and Down" says is in it
fn sides(w: &World) {
    let folder = w.0.join("data/tinkerglass/config");
    fs::create_dir_all(&folder).unwrap();
    for (setting, pressed, kind) in [
        ("As drawn", Key::Up, Kind::Recorder),
        ("As drawn", Key::Down, Kind::Settings),
        ("As drawn", Key::Right, Kind::Channels),
        ("Swapped over the picture", Key::Up, Kind::Settings),
        ("Swapped over the picture", Key::Down, Kind::Recorder),
        ("Swapped everywhere", Key::Up, Kind::Settings),
        ("Swapped in menus", Key::Up, Kind::Recorder),
    ] {
        fs::write(folder.join("home.conf"), format!("up_down={setting}\n")).unwrap();
        let (mut app, _lock) = w.analog();
        let key = app.meant(home_pages::up_down::Where::OverPicture, pressed);
        app.open_bar(key, pressed);
        let at = app.frame().unwrap();
        let is_there = match pressed {
            Key::Up => at.y < 100 && at.h < 500,
            Key::Down => at.y > 500,
            _ => at.x > 700 && at.h > 900,
        };
        assert!(app.place == Place::Bar && app.bar.kind == kind && is_there, "{setting}, {pressed:?}: {:?}, {at:?}", app.bar.kind);
        app.go(Place::Play, 0); // a recording out of that panel: its line is at the foot
        assert!(app.frame().unwrap().y > 500);
    }
    fs::remove_file(folder.join("home.conf")).unwrap();
}

/// However Home came over the picture: slow Backs, and nothing else, lead to it again, and the receiver goes on
fn back_from_everywhere(w: &World) {
    type Way = (&'static str, fn(&mut App));
    let ways: [Way; 8] = [
        ("Back over the picture", |a| a.key(Key::Back)),
        ("Left: Settings", |a| a.open_bar(Key::Left, Key::Left)),
        ("deep inside Settings", |a| {
            a.settings_from(Place::Live);
            a.enter(Place::System, 0);
            a.enter(Place::Part, 0);
        }),
        ("a panel, then Settings", |a| {
            a.open_bar(Key::Up, Key::Up);
            a.settings_from(Place::Live);
        }),
        ("a page of the panel", |a| {
            a.open_bar(Key::Down, Key::Down);
            a.enter(Place::Part, 0);
        }),
        ("the recordings", |a| {
            a.key(Key::Back);
            a.enter(Place::Clips, 0);
        }),
        ("Home, Settings, Home again", |a| {
            a.key(Key::Back);
            a.open_settings();
            later(a, 1000);
            a.go(Place::Home, 0);
        }),
        ("Home, after a long time", |a| {
            a.key(Key::Back);
            later(a, 60_000);
        }),
    ];
    let leads = |mut app: App, was: &str, way: &str| {
        assert_ne!(app.place, Place::Live, "{way}: it is not there");
        later(&mut app, 1000);
        for _ in 0..6 {
            if app.place != Place::Live {
                press(&mut app, Key::Back);
                later(&mut app, 1000);
            }
        }
        assert!(app.place == Place::Live && !app.quit && app.receive.receives() && w.want() == was, "{way}: on {:?}, {}", app.place, w.want());
    };
    for (name, way) in ways {
        let (mut app, _lock) = w.analog();
        let was = w.want();
        way(&mut app);
        leads(app, &was, name);
    }
    // a new Home, visible, while it runs
    let (app, _lock) = w.analog();
    let was = w.want();
    drop(app);
    let mut app = w.fresh(Air::Nothing);
    w.put("run/radio/want", &was);
    app.begin();
    leads(app, &was, "a new Home");
}

/// As fast as one likes: the picture is one of the two places it ends on, and nothing is stopped
fn back_out_of_menus(w: &World) {
    for gap in [100, 200, 300, 400] {
        let (mut app, _lock) = w.analog();
        let was = w.want();
        app.go(Place::Home, 0);
        app.open_settings();
        app.enter(Place::System, 0);
        for _ in 0..9 {
            app.key(Key::Back);
            later(&mut app, gap);
        }
        assert!(matches!(app.place, Place::Live | Place::Home) && app.receive.receives() && was == w.want(), "each {gap} ms: on {:?}", app.place);
    }
}

fn another_button_between(w: &World) {
    let (mut app, _lock) = w.analog();
    let was = w.want();
    [Key::Back, Key::Down, Key::Back].into_iter().for_each(|k| app.key(k));
    assert_eq!((app.place, was == w.want()), (Place::Live, true));
    app.go(Place::Home, 0);
    app.key(Key::Exit);
    assert_eq!((app.place, app.quit, was == w.want()), (Place::Live, false, true), "held, as the toolkit says it");
}
