//! A radio says that its drone is on: Home offers that drone while nothing else is there, and only a press starts it.

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixDatagram;

use hmac::{Hmac, KeyInit, Mac};
use home_pages::transmitter_pages;
use sha2::Sha256;

use super::*;

const SECRET: [u8; 32] = [0x5a; 32];
const FLEET_WITH_RADIO: &str =
    "craft=none||mini\npaired=0|0|DJI123\ncraft=analog|R5|Swift 75\nradio=77686f6f700000000000\ncraft=fpvos|CH 15|Martin\ncraft=none||maxi\n";
const FREE: &str = "linked=0\narmed=-1\nlost=0\nheard=1\n";

pub(super) fn all(w: &World) {
    not_offered(w);
    only_a_press_starts(w);
    one_press(w);
    the_joystick(w);
    a_link_that_flickers(w);
    a_button_in_the_moment_of_the_move(w);
    counters(w);
    backpack(w);
    chosen_by_its_craft_name(w);
    keys_of_radios(w);
    w.away("data/home/radios");
    w.away("data/home/settings");
}

pub(super) fn made(counter: u32, flags: u8, name: &str) -> Vec<u8> {
    let mut signed = vec![1, 1];
    signed.extend(counter.to_le_bytes());
    signed.extend([flags, 99, 0]);
    signed.extend(name.bytes().chain([0; 10]).take(10));
    let mut mac = Hmac::<Sha256>::new_from_slice(&SECRET).unwrap();
    mac.update(&signed);
    [&[0x1e, 0xff, 0xff, 0xff], &signed[..], &mac.finalize().into_bytes()[..8]].concat()
}

/// What DJI's radio says
fn link(w: &World, says: &str) {
    w.put("run/radio/dji", &format!("boot={BOOT}\npid={}\n{says}at={}\n", std::process::id(), tg::since_power_on()));
}

/// As the Backpack does (mods/backpack/src/home.c): it never waits for Home. Linux may keep only ten for it, and refuses the others
pub(super) fn send(w: &World, data: &[u8]) -> bool {
    let from = UnixDatagram::unbound().unwrap();
    from.set_nonblocking(true).unwrap();
    from.send_to(data, w.0.join("run/home/drone.sock")).is_ok()
}

/// Paired, switched on, nobody in the air
fn ready(w: &World) -> App {
    ready_with(w, FLEET_WITH_RADIO)
}

pub(super) fn ready_with(w: &World, fleet: &str) -> App {
    w.put("data/home/radios", &format!("radio=1|0|{}\n", "5a".repeat(32)));
    let mut app = w.fresh(Air::Nothing);
    link(w, FREE);
    app.fleet = home_pages::fleet::parse(fleet);
    turn_on(&mut app, Phase::On);
    later(&mut app, 2000);
    app.search.put_away();
    app.place = Place::Home;
    app
}

/// ELRS Backpack
fn turn_on(app: &mut App, phase: Phase) {
    app.core.now.list = vec![Service { id: "backpack".into(), name: "ELRS Backpack".into(), phase, ..Service::default() }];
}

/// Two calls, as the radio sends them
pub(super) fn calls(w: &World, app: &mut App, from: u32) {
    for n in from..from + 2 {
        send(w, &made(n, 1, "whoop"));
        later(app, 200);
    }
}

pub(super) fn offered(app: &mut App) -> Vec<usize> {
    app.with_home(|h| h.calls.on.clone())
}

fn door(w: &World) -> bool {
    w.0.join("run/home/drone.sock").exists()
}

fn not_offered(w: &World) {
    let mut app = ready(w);
    calls(w, &mut app, 1);
    assert!(offered(&mut app) == [1] && door(w));
    assert_eq!(fs::metadata(w.0.join("run/home/drone.sock")).unwrap().permissions().mode() & 0o777, 0o600);
    let mut n = 10;
    let states = [
        "linked=1\narmed=0\nlost=0\nheard=1\n",
        "linked=1\narmed=1\nlost=0\nheard=1\n",
        "linked=0\narmed=-1\nlost=1\naloft=1\nheard=1\n",
        "linked=0\narmed=-1\nlost=0\n",
        "linked=-1\n",
    ];
    for says in states {
        link(w, says);
        later(&mut app, 400);
        assert!(offered(&mut app).is_empty() && !door(w), "{says}");
        calls(w, &mut app, n);
        assert!(offered(&mut app).is_empty() && !door(w), "{says}");
        link(w, FREE);
        later(&mut app, 400);
        assert!(offered(&mut app).is_empty(), "what was said before does not count");
        calls(w, &mut app, n + 2);
        assert_eq!(offered(&mut app), [1], "{says}");
        n += 10;
    }
    // DJI's user interface is silent
    w.away("run/radio/dji");
    later(&mut app, 400);
    assert!(offered(&mut app).is_empty() && !door(w));
    link(w, FREE);
    later(&mut app, 400);
    w.put("run/radio/flying", "1\n");
    later(&mut app, 400);
    assert!(!door(w), "armed");
    w.away("run/radio/flying");
    later(&mut app, 400);
    assert!(door(w));
    turn_on(&mut app, Phase::Off);
    later(&mut app, 200);
    assert!(!door(w), "switched off");
}

fn only_a_press_starts(w: &World) {
    let mut app = ready(w);
    let was = w.want();
    for n in 1..60 {
        send(w, &made(n, 1, "whoop"));
        later(&mut app, 200);
    }
    assert!(offered(&mut app) == [1] && app.place == Place::Home && !app.is_running());
    assert_eq!(was, w.want(), "a call alone asked for the radio");
    send(w, &made(100, 3, "whoop"));
    later(&mut app, 100);
    assert!(offered(&mut app).is_empty(), "armed on the radio");
    calls(w, &mut app, 101);
    assert_eq!(offered(&mut app), [1]);
    later(&mut app, 5000);
    assert!(offered(&mut app).is_empty(), "silent");
}

fn one_press(w: &World) {
    let mut app = ready(w);
    calls(w, &mut app, 1);
    later(&mut app, 1000);
    assert_eq!((app.focus.line, app.focus.at), (Line::Craft, 1));
    app.key(Key::Ok);
    app.tile_let_go();
    later(&mut app, 300);
    assert!(app.place == Place::Starting && w.want().contains("source=analog") && w.want().contains("R5"), "{:?} {}", app.place, w.want());
    assert!(!door(w) && offered(&mut app).is_empty(), "a receiver has the radio");
    assert!(fs::read_to_string(w.0.join("data/home/radios")).unwrap().starts_with("radio=1|2|"), "the counter is kept with a start");
    // DJI's link is looked at once more with the press
    let mut app = ready(w);
    calls(w, &mut app, 1);
    later(&mut app, 1000);
    let was = w.want();
    link(w, "linked=1\narmed=0\nlost=0\nheard=1\n");
    app.key(Key::Ok);
    app.tile_let_go();
    assert_eq!((app.place, w.want()), (Place::Ground, was));
}

fn the_joystick(w: &World) {
    let on_it = |app: &App| app.focus.line == Line::Craft && app.focus.at == 1;
    // someone uses it: later, and not at all after a press on the first page
    let mut app = ready(w);
    app.key_down(Key::Right);
    app.focus = Focus { line: Line::Craft, at: 3, ..Focus::default() };
    calls(w, &mut app, 1);
    assert!(offered(&mut app) == [1] && !on_it(&app));
    app.key_down(Key::Right);
    let was = app.focus.at;
    for n in 3..20 {
        send(w, &made(n, 1, "whoop"));
        later(&mut app, 200);
    }
    assert_eq!((app.focus.at, offered(&mut app)), (was, vec![1]));
    // a press in the moment of the change was for another tile
    let mut app = ready(w);
    app.focus = Focus { line: Line::Craft, at: 2, ..Focus::default() };
    app.key_at = app.now - 5000;
    calls(w, &mut app, 1);
    assert!(on_it(&app));
    let was = w.want();
    press(&mut app, Key::Ok);
    app.tile_let_go();
    assert_eq!((app.place, w.want()), (Place::Home, was));
    later(&mut app, 800);
    app.key(Key::Ok);
    app.tile_let_go();
    assert_ne!(app.place, Place::Home);
    // on another page nothing moves
    let mut app = ready(w);
    app.open_settings();
    let (place, focus) = (app.place, app.focus);
    calls(w, &mut app, 1);
    later(&mut app, 2000);
    assert_eq!((app.place, app.focus), (place, focus));
}

fn at(app: &App) -> (Line, usize) {
    (app.focus.line, app.focus.at)
}

fn put(app: &mut App, at: usize) {
    app.focus = Focus { line: Line::Craft, at, ..Focus::default() };
}

fn a_link_that_flickers(w: &World) {
    let mut app = ready(w);
    let mut n = 1;
    let mut again = |app: &mut App, silent: i64| {
        later(app, silent);
        assert!(offered(app).is_empty());
        calls(w, app, n);
        n += 2;
        later(app, 1200);
        assert_eq!(offered(app), [1]);
    };
    again(&mut app, 100);
    assert_eq!(at(&app), (Line::Craft, 1));
    // on another tile without the joystick, as after another page: it does not jump back each time
    put(&mut app, 3);
    for _ in 0..8 {
        again(&mut app, 6000);
        assert_eq!(at(&app), (Line::Craft, 3));
    }
    // half a minute of silence: that is the next battery
    again(&mut app, 36_000);
    assert_eq!(at(&app), (Line::Craft, 1));
    // the user goes away from it: not again, however long it was silent
    press(&mut app, Key::Right);
    assert_eq!(at(&app), (Line::Craft, 2));
    for silent in [6000, 36_000, 200_000] {
        again(&mut app, silent);
        assert_eq!(at(&app), (Line::Craft, 2));
    }
    // it is still offered, and starts as always
    press(&mut app, Key::Left);
    later(&mut app, 1000);
    app.key(Key::Ok);
    app.tile_let_go();
    assert_ne!(app.place, Place::Home);
    // away from it while the link is gone for a moment
    let mut app = ready(w);
    calls(w, &mut app, 1);
    later(&mut app, 6000);
    assert!(at(&app) == (Line::Craft, 1) && offered(&mut app).is_empty());
    press(&mut app, Key::Right);
    later(&mut app, 2000);
    calls(w, &mut app, 3);
    later(&mut app, 1500);
    assert_eq!((offered(&mut app), at(&app)), (vec![1], (Line::Craft, 2)));
}

fn a_button_in_the_moment_of_the_move(w: &World) {
    let opened = |app: &mut App| {
        app.key(Key::Ok);
        app.tile_let_go();
        app.place != Place::Home
    };
    // nothing moved: Right and OK at once is how Home always was
    let mut app = ready(w);
    put(&mut app, 1);
    app.key_down(Key::Right);
    assert!(at(&app) == (Line::Craft, 2) && opened(&mut app));
    // the joystick went from 2 to 1, and Right comes just then: from 2, and OK at once opens neither
    let moved = |from: usize| {
        let mut app = ready(w);
        put(&mut app, from);
        calls(w, &mut app, 1);
        assert_eq!(at(&app), (Line::Craft, 1));
        app
    };
    let (mut app, was) = (moved(2), w.want());
    later(&mut app, 300);
    app.key_down(Key::Right);
    assert_eq!(at(&app), (Line::Craft, 3));
    later(&mut app, 500);
    assert!(!opened(&mut app) && w.want() == was);
    later(&mut app, 300);
    assert!(at(&app) == (Line::Craft, 3) && opened(&mut app));
    // seen for long enough: from the new tile, and OK is not held up
    let mut app = moved(2);
    later(&mut app, 900);
    app.key_down(Key::Right);
    assert!(at(&app) == (Line::Craft, 2) && opened(&mut app));
    // a direction that is held for long is a joystick in use
    let mut app = ready(w);
    put(&mut app, 3);
    app.key_at = app.now - 5000;
    for n in 1..8 {
        app.key(Key::Down);
        put(&mut app, 3);
        send(w, &made(n, 1, "whoop"));
        later(&mut app, 200);
    }
    assert_eq!((offered(&mut app), at(&app)), (vec![1], (Line::Craft, 3)));
}

fn counters(w: &World) {
    let kept = || fs::read_to_string(w.0.join("data/home/radios")).unwrap().split('|').nth(1).unwrap().parse::<u32>().unwrap();
    let mut app = ready(w);
    calls(w, &mut app, 5);
    assert_eq!(kept(), 0, "not with each call");
    later(&mut app, 60_000);
    assert_eq!(kept(), 6);
    calls(w, &mut app, 7);
    app.calls.close(&app.places, app.now);
    assert!(kept() == 8 && !door(w));
    // the next Home does not take them again
    let mut app = w.fresh(Air::Nothing);
    link(w, FREE);
    app.fleet = home_pages::fleet::parse(FLEET_WITH_RADIO);
    turn_on(&mut app, Phase::On);
    later(&mut app, 400);
    calls(w, &mut app, 7);
    assert!(offered(&mut app).is_empty() && door(w));
    calls(w, &mut app, 9);
    assert_eq!(offered(&mut app), [1]);
    // too long, empty, and more of them than fit in a round
    (0..80).for_each(|_| {
        send(w, &[0x1e; 200]);
        send(w, b"");
    });
    later(&mut app, 600);
    assert_eq!(offered(&mut app), [1]);
}

fn backpack(w: &World) {
    let mut app = ready(w);
    app.fleet = home_pages::fleet::parse("craft=analog|R5|Swift 75\nradio=77686f6f700000000000\n");
    let focus = app.focus;
    send(w, b"elrs on 1");
    later(&mut app, 1500);
    assert_eq!(app.with_home(|h| (h.calls.on.clone(), h.calls.nameless)), (vec![], true), "not even when there is only one drone");
    assert_eq!(app.focus, focus);
    later(&mut app, 5000);
    assert!(!app.with_home(|h| h.calls.nameless));
    for (phase, hears) in [(Phase::Off, false), (Phase::Starting, true), (Phase::On, true), (Phase::Failed, false), (Phase::On, true), (Phase::Off, false)] {
        turn_on(&mut app, phase);
        later(&mut app, 400);
        send(w, b"elrs on 2");
        later(&mut app, 200);
        assert_eq!((door(w), app.with_home(|h| h.calls.nameless)), (hears, hears), "{phase:?}");
    }
    // the switch from before, saved as on: it stays in the file, and does nothing
    let own = app.parts.place(home_pages::parts::HOME).unwrap();
    app.parts.list[own].fields.iter_mut().filter(|f| f.key == "radio_call").for_each(|f| f.value = "on".into());
    later(&mut app, 400);
    assert!(app.own_setting("radio_call") == "on" && !door(w));
}

/// The craft name over ELRS: the joystick goes to that drone, and nothing starts. Never while something receives, or armed
fn chosen_by_its_craft_name(w: &World) {
    const LIST: &str = "craft=analog|R5|Swift 75\ncraft=analog|F4|Kestrel\nown_name=KESTREL\ncraft=fpvos|CH 15|Martin\nown_name=MARTIN\n";
    let says = |app: &mut App, name: &[u8]| super::drones::drone_says(w, app, name, 2000);
    let mut app = ready_with(w, LIST);
    let was = w.want();
    says(&mut app, b"KESTREL");
    assert_eq!((offered(&mut app), app.focus.line, app.focus.at), (vec![1], home_pages::first::Line::Craft, 1));
    assert_eq!((w.want(), app.receive.doing), (was.clone(), Doing::Idle), "it starts nothing");
    // another drone: the joystick goes once more
    says(&mut app, b"MARTIN");
    assert_eq!((offered(&mut app), app.focus.at, w.want()), (vec![2], 2, was));
    // armed
    let mut app = ready_with(w, LIST);
    let focus = app.focus;
    w.put("run/radio/flying", "1\n");
    later(&mut app, 400);
    says(&mut app, b"MARTIN");
    assert_eq!((offered(&mut app), app.focus), (vec![], focus));
    w.away("run/radio/flying");
    // a picture is there
    let (mut app, lock) = w.analog();
    app.fleet = home_pages::fleet::parse(LIST);
    super::drones::backpack_on(&mut app);
    let (was, focus) = (w.want(), app.focus);
    says(&mut app, b"MARTIN");
    assert_eq!((offered(&mut app), app.focus, w.want(), app.is_running()), (vec![], focus, was, true));
    drop(lock);
}

fn keys_of_radios(w: &World) {
    let path = w.0.join("data/home/radios");
    let mut app = ready(w);
    w.away("data/home/radios");
    app.calls = crate::calls::Calls::load(&app.places);
    app.enter(Place::Service, 0);
    app.grant(Wish::MakeKey(1));
    assert_eq!(app.place, Place::RadioKey);
    let hex = app.with_home(|h| h.new_key.as_ref().unwrap().secret.hex());
    assert!(hex.len() == 64 && !path.exists(), "nothing is kept before Save");
    // no trace of it for a computer that walks through the pages, nor for the browser
    w.put("run/home/tell", "");
    app.now += 5000;
    app.here_step();
    let here = fs::read_to_string(w.0.join("run/home/here")).unwrap();
    assert!(here.contains("place=RadioKey") && app.with_home(|h| transmitter_pages::is_watched(h).is_some()), "{here}");
    let page = super::web::ask(w, &mut app, "get");
    let four = &hex[..4];
    assert!(!here.contains(four) && !page.contains(&hex[..8]) && !page.contains(&format!("{four} {}", &hex[4..8])), "{here}");
    w.away("run/home/tell");
    app.now += 5000;
    app.here_step();
    app.leave();
    later(&mut app, 100);
    assert!(app.with_home(|h| h.new_key.is_none()) && !path.exists());
    app.grant(Wish::MakeKey(1));
    let hex = app.with_home(|h| h.new_key.as_ref().unwrap().secret.hex());
    app.grant(Wish::KeepKey);
    later(&mut app, 100);
    assert_eq!((app.place, fs::read_to_string(&path).unwrap()), (Place::Service, format!("radio=1|0|{hex}\n")));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(app.with_home(|h| h.radios == [1] && h.new_key.is_none()));
    // others see the screen
    app.core.now.there = true;
    app.core.now.list.push(Service { id: "airdrop".into(), name: "Web page".into(), phase: Phase::On, ..Service::default() });
    app.grant(Wish::MakeKey(1));
    assert!(app.place == Place::Service && app.notice.contains("Web page"), "{}", app.notice);
    app.enter(Place::Radio, 1);
    app.enter(Place::RadioDelete, 1);
    app.grant(Wish::DropRadio(1));
    assert_eq!((app.place, fs::read_to_string(&path).unwrap()), (Place::Service, String::new()));
}
