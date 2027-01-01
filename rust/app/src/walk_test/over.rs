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
    more_of_the_panel(w);
    back_from_everywhere(w);
    back_out_of_menus(w);
    another_button_between(w);
}

/// Nobody knows of DJI's link: Left asks
const ASKED: [Air; 2] = [Air::Silent, Air::NobodyKnows];
const ANSWERS: &str = "run/radio/answered";

/// A whole page: over DJI's picture only when nobody is there, or the user says so
fn left(w: &World) {
    for a in FLIES.into_iter().filter(|a| !ASKED.contains(a)).chain([Air::Nothing]) {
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
    left_asks(w);
}

/// No press without an effect: Yes leads on to Settings, Cancel and Back to the picture
fn left_asks(w: &World) {
    for a in ASKED {
        let asked = || {
            w.away(ANSWERS);
            let mut app = w.fresh(a);
            let at = closes(&mut app) + 5000;
            app.quit = false; // a window that is not there cannot tell
            assert!(asked_at(&mut app, at, SETTINGS), "{a:?}: Left is dead");
            assert_eq!((app.place, app.sel), (Place::Ground, 0), "{a:?}: Cancel is in focus");
            app.draw();
            (app, at)
        };
        for key in [Key::Ok, Key::Back] {
            let (mut app, at) = asked();
            app.key(key);
            assert!(app.place == Place::Live && !app.quit && !w.0.join(ANSWERS).exists(), "{a:?}, {key:?}: on {:?}", app.place);
            assert!(asked_at(&mut app, at + 5000, SETTINGS) && app.place == Place::Ground, "{a:?}: the next Left asks again");
        }
        let (mut app, at) = asked();
        app.key(Key::Right);
        app.key(Key::Ok);
        assert_eq!(app.place, Place::Status, "{a:?}: Yes leads on");
        assert!(w.0.join(ANSWERS).exists() && w.want().is_empty());
        app.key(Key::Back);
        assert!(app.place == Place::Live && !app.quit, "{a:?}: and Back to the picture, on {:?}", app.place);
        assert!(asked_at(&mut app, at + 5000, SETTINGS) && app.place == Place::Status, "{a:?}: answered once");
        // one that is there since is not covered, whatever is pressed
        for since in [Air::StateUnknown, Air::Lost, Air::Armed] {
            let (mut app, _) = asked();
            w.air(since);
            app.key(Key::Right);
            app.key(Key::Ok);
            assert!(app.place == Place::Live && !w.0.join(ANSWERS).exists(), "{a:?}, then {since:?}: on {:?}", app.place);
        }
        // and the question goes by itself: its picture may be back
        for since in [Air::StateUnknown, Air::Lost, Air::Armed] {
            let (mut app, _) = asked();
            w.air(since);
            app.now += 2000;
            app.tick();
            assert!(app.place == Place::Live && !w.0.join(ANSWERS).exists(), "{a:?}, then {since:?}: the question stays");
        }
        // it answers, and nobody is there: Yes leads on all the same
        let (mut app, _) = asked();
        w.air(Air::Nothing);
        app.key(Key::Right);
        app.key(Key::Ok);
        assert!(app.place == Place::Status && !w.0.join(ANSWERS).exists(), "{a:?}: on {:?}", app.place);
    }
    w.away(ANSWERS);
}

/// core.display starts Home for it, and a drone can have come since
fn started_by_left(w: &World) {
    for a in FLIES.into_iter().chain([Air::NobodyKnows, Air::Nothing]) {
        let mut app = w.fresh(a);
        app.next.screen = i64::MAX; // without a window here
        let start = app.allowed(Start::Settings);
        app.first_look(start);
        app.begin_by_itself(start);
        let is_free = a == Air::Nothing || ASKED.contains(&a);
        let there = match a {
            Air::Nothing => Place::Status,
            _ if is_free => Place::Ground,
            _ => Place::Live,
        };
        assert_eq!((app.place, app.search.due, w.want()), (there, is_free, String::new()), "{a:?}");
        if there == Place::Ground {
            app.key(Key::Back);
            assert!(app.quit, "{a:?}: it was started for this press only");
        }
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
    app.open_bar(Key::Left);
    assert_eq!((app.place, app.frame()), (Place::Status, Some(bar::LEFT)));
    let mut seen = vec![];
    let sections = app.with_home(home_pages::sections::of).len();
    // through all of them, to the last one
    let keys = [Key::Down, Key::Right, Key::Back].into_iter().chain(std::iter::repeat_n(Key::Down, sections - 2)).chain([Key::Ok, Key::Back]);
    for key in keys {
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

/// Back from a recording, at the start and when the goggles are put on: no other background for a moment before the front camera
pub(super) fn waits_for_the_front_camera(w: &World) {
    let folder = w.0.join("data/tinkerglass/config");
    fs::create_dir_all(&folder).unwrap();
    fs::create_dir_all(w.0.join("run/display")).unwrap();
    let mut app = w.calm(Air::Nothing);
    let home = app.parts.place(home_pages::parts::HOME).unwrap();
    let fields = &mut app.parts.list[home].fields;
    fields.retain(|f| f.key != home_pages::behind::ROOM);
    fields.push(home_pages::field::Field { key: home_pages::behind::ROOM.into(), value: "on".into(), ..Default::default() });
    app.places.hides = true;
    app.screen = Screen::unseen(c"home");
    app.behind_in_test("Last light", home_pages::backdrop::load("Last light"));
    app.go(Place::Home, 0);
    let usual = |app: &mut App, ms: i64| {
        app.now += ms;
        app.draw();
        app.sky.under_page
    };
    assert!(!usual(&mut app, 0) && !usual(&mut app, 3500), "it is on its way");
    app.room.is_shown_in_test(true);
    assert!(!usual(&mut app, 100), "it is there");
    app.room.is_shown_in_test(false);
    app.go(Place::Play, 0);
    app.draw();
    app.go(Place::Home, 0);
    assert!(!usual(&mut app, 100) && !usual(&mut app, 3500), "after a recording");
    assert!(usual(&mut app, 6000), "it does not come: the usual background");
    w.put("run/display/cameras.why", "not worn\n");
    assert!(usual(&mut app, 100), "not worn");
    w.away("run/display/cameras.why");
    assert!(!usual(&mut app, 100), "put on");
    let share = |view: &str| {
        let fields = vec![Field { key: "view".into(), value: view.into(), ..Field::default() }];
        vec![Service { id: "share".into(), phase: Phase::On, tone: Tone::Good, fields, ..Service::default() }]
    };
    app.core.now.list = share("Off");
    assert!(usual(&mut app, 100), "somebody watches who may not see the pilot's room");
    app.core.now.list = share("Password");
    assert!(!usual(&mut app, 100), "somebody watches: it comes all the same");
    app.room.closes_in_test();
    assert!(usual(&mut app, 100), "it is set to close for them: Home with its background");
    app.core.now.list = [].into();
    assert!(!usual(&mut app, 100), "nobody watches any more");
    // what core.display refuses is not waited for either
    app.receive.dji.armed = Some(true);
    assert!(usual(&mut app, 100), "an armed DJI drone");
    app.receive.dji.armed = Some(false);
    assert!(!usual(&mut app, 100), "it is disarmed");
    app.receive.dji.linked = Some(true);
    assert!(usual(&mut app, 100), "a DJI drone");
}

/// A panel lies on the side of the push. The swap of Up and Down that an older version kept does nothing: nobody could take it back
fn sides(w: &World) {
    let folder = w.0.join("data/tinkerglass/config");
    fs::create_dir_all(&folder).unwrap();
    for (setting, pressed, kind) in [
        ("Normal", Key::Up, Kind::Recorder),
        ("Normal", Key::Down, Kind::Settings),
        ("Normal", Key::Right, Kind::Channels),
        ("Swapped over the picture", Key::Up, Kind::Recorder),
        ("Swapped everywhere", Key::Up, Kind::Recorder),
        ("Swapped everywhere", Key::Down, Kind::Settings),
    ] {
        fs::write(folder.join("home.conf"), format!("up_down={setting}\n")).unwrap();
        let (mut app, _lock) = w.analog();
        app.key(pressed);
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

/// "More" on the panel: the receiver's page stays, though nothing of Settings is below it, and its Back is the panel
fn more_of_the_panel(w: &World) {
    // once right away, and once after Settings had been open at a section that is a page of its own
    for was_in_settings in [false, true] {
        let (mut app, _lock) = w.analog();
        let analog = app.parts.place("analog").unwrap();
        if was_in_settings {
            app.open_bar(Key::Left);
            app.section(Place::Part, analog);
            app.leave();
            assert_eq!(app.place, Place::Live);
        }
        app.open_bar(Key::Down);
        app.grant(Wish::More);
        for _ in 0..3 {
            app.read_ahead();
            app.draw();
            later(&mut app, 100);
        }
        assert_eq!((app.place, app.at, app.is_section()), (Place::Part, analog, false), "was in Settings: {was_in_settings}");
        super::press(&mut app, Key::Back);
        assert_eq!(app.place, Place::Bar, "was in Settings: {was_in_settings}");
    }
}

/// However Home came over the picture: slow Backs, and nothing else, lead to it again, and the receiver goes on
fn back_from_everywhere(w: &World) {
    type Way = (&'static str, fn(&mut App));
    let ways: [Way; 8] = [
        ("Back over the picture", |a| a.key(Key::Back)),
        ("Left: Settings", |a| a.open_bar(Key::Left)),
        ("deep inside Settings", |a| {
            a.settings_from(Place::Live);
            a.enter(Place::System, 0);
            a.enter(Place::Part, 0);
        }),
        ("a panel, then Settings", |a| {
            a.open_bar(Key::Up);
            a.settings_from(Place::Live);
        }),
        ("a page of the panel", |a| {
            a.open_bar(Key::Down);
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
