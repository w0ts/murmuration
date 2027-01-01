//! A recording goes by a press on "Delete" and by nothing else: every way to that question, and every way along it.

use home_pages::group;
use home_pages::recordings::{self, View};
use home_pages::rows::Page;
use home_pages::settings::Group;
use home_pages::spots::{Spot, SECTIONS};
use home_ui::{HEIGHT, WIDTH};

use super::draws::kept;
use super::remote::{rounds, Page as Browser};
use super::web::{ask, row};
use super::web_buttons::at;
use super::*;

/// Longer than anybody holds the joystick
const HELD_MS: i64 = 4000;
const DIRECTIONS: [Key; 4] = [Key::Up, Key::Down, Key::Left, Key::Right];
const QUESTION: i32 = Place::ClipDelete as i32;
const PRESS_AGAIN: &str = "Not deleted: press again";
const TURN_AGAIN: &str = "Not changed: press again";

/// On the question about the newest recording, as it is drawn
fn question(w: &World) -> App {
    let mut app = w.calm(Air::Nothing);
    app.screen = Screen::unseen(c"home");
    app.go(Place::Home, 0);
    app.look_at_card();
    app.enter(Place::Clip, 0);
    app.enter(Place::ClipDelete, 0);
    app.draw();
    app.spots_step(None);
    app
}

fn videos(w: &World) -> usize {
    kept(w).keys().filter(|name| name.extension().is_some_and(|end| end == "MOV")).count()
}

pub(super) fn nth(page: &Page, label: &str) -> i32 {
    page.rows.iter().position(|r| r.label.as_deref() == Some(label)).unwrap() as i32
}

/// Held as run.rs has it, with a picture each round
pub(super) fn hold(app: &mut App, key: Key) {
    app.key_down(key);
    for _ in 0..HELD_MS / 20 {
        app.now += 20;
        app.key_held(Some(key));
        app.pressed_tick(key == Key::Ok);
        app.draw();
    }
    app.key_held(None);
}

fn joystick(w: &World, all: usize) {
    for key in DIRECTIONS {
        for then in DIRECTIONS {
            let mut app = question(w);
            for key in [key, then, key, Key::Down] {
                hold(&mut app, key);
                assert_eq!(videos(w), all, "{key:?} held, on {:?}", app.place);
            }
        }
    }
    // OK held from the recording's page on: the question opens, and it is no answer
    let mut app = question(w);
    app.leave();
    app.sel = app.with_home(|h| nth(&recordings::page(&h.card, View::One(0)), "Delete"));
    hold(&mut app, Key::Ok);
    assert_eq!((app.place, app.sel, videos(w)), (Place::ClipDelete, 0, all));
}

/// A joystick that is pressed a little askew says Down and OK in one; after a slow round two presses come at once
fn in_one_with_the_push(w: &World, all: usize) {
    for ms in [0, 20, 200] {
        let mut app = question(w);
        app.now += 5000;
        app.key_down(Key::Down);
        app.now += ms;
        app.key_down(Key::Ok);
        assert_eq!((app.place, &*app.notice, videos(w)), (Place::ClipDelete, PRESS_AGAIN, all), "{ms} ms");
        // and again soon: that is still the same shake, also when Down itself is long enough ago
        for more in [50, 250] {
            app.now += more;
            app.key_down(Key::Ok);
            assert_eq!((app.place, videos(w)), (Place::ClipDelete, all), "{ms} ms, and {more} later");
        }
    }
}

/// Down is held for longer than the joystick has to stand still, and OK comes with it, or just as it is let go
fn in_one_with_a_long_push(w: &World, all: usize) {
    let hold_down = |app: &mut App| {
        app.now += 5000;
        app.lets_go[0].pressed(Key::Up);
        app.key_held(None); // a press before it was let go: these goggles tell
        app.key_down(Key::Down);
        for _ in 0..50 {
            app.now += 20;
            app.key_held(Some(Key::Down));
        }
    };
    for (let_go, ms) in [(false, 20), (true, 0), (true, 200), (true, 399)] {
        let mut app = question(w);
        hold_down(&mut app);
        if let_go {
            app.key_held(None);
        }
        app.now += ms;
        app.key_down(Key::Ok);
        assert_eq!((app.place, &*app.notice, videos(w)), (Place::ClipDelete, PRESS_AGAIN, all), "let go: {let_go}, {ms} ms");
    }
    // let go, and pressed again calmly: that is an answer
    let was = kept(w);
    let mut app = question(w);
    hold_down(&mut app);
    app.now += 20;
    app.key_down(Key::Ok);
    app.now += 20;
    app.key_held(None);
    app.now += 500;
    app.key_down(Key::Ok);
    assert_eq!((&*app.notice, videos(w)), ("Recording deleted", all - 1));
    super::draws::put_back(w, &was);
}

/// `read`, `pressed`: so long after Down Home reads OK, and so long after it OK was pressed
fn after_down(w: &World, read: i64, pressed: i64) -> App {
    let mut app = question(w);
    app.now += 5000;
    let down = app.now;
    app.key_down_at(Key::Down, down);
    app.now = down + read;
    app.key_down_at(Key::Ok, down + pressed);
    app
}

/// A round of Home took long after Down: OK was pressed with it, and is only read late. Nor does a clock that was set say enough
fn in_a_slow_round(w: &World, all: usize) {
    for (read, pressed) in [(900, 20), (900, 399), (20, 900), (399, 5000), (900, -3000)] {
        let app = after_down(w, read, pressed);
        assert_eq!((app.place, &*app.notice, videos(w)), (Place::ClipDelete, PRESS_AGAIN, all), "read {read}, pressed {pressed}");
    }
    let was = kept(w);
    assert_eq!((&*after_down(w, 900, 400).notice, videos(w)), ("Recording deleted", all - 1));
    super::draws::put_back(w, &was);
}

fn web_keys(w: &World, all: usize) {
    for held in ["up", "down", "left", "right"] {
        let (mut app, mut page) = (question(w), Browser::default());
        let word = format!("{held}#{}", app.spots.page());
        for _ in 0..30 {
            page.says(w, &mut app, &word);
            rounds(&mut app, 5);
            app.draw();
        }
        page.says(w, &mut app, "");
        page.tap(w, &mut app, "down");
        app.draw();
        assert_eq!(videos(w), all, "{held}");
    }
}

/// A click beside the answers, and the wheel over them
fn mouse(w: &World, all: usize) {
    let mut app = question(w);
    let mut page = Browser::default();
    let answers: Vec<Spot> =
        (0..HEIGHT).step_by(12).flat_map(|y| (0..WIDTH).step_by(12).map(move |x| (x, y))).filter_map(|(x, y)| app.spots.under(x, y)).collect();
    let delete = *answers.iter().find(|s| s.line != SECTIONS && s.at == 1).unwrap();
    let (x, y) = (delete.area.x + delete.area.w / 2, delete.area.y + delete.area.h / 2);
    let now = app.spots.page();
    for word in [format!("down@{x},{y},{now}"), format!("up@{x},{y},{now}"), format!("ok@1,1,{now}"), format!("ok@{x},{y},{}", now + 7)] {
        page.says(w, &mut app, &word);
        rounds(&mut app, 5);
        page.says(w, &mut app, "");
        rounds(&mut app, 5);
        app.draw();
        assert_eq!(videos(w), all, "{word}");
    }
}

/// The page of the question in Settings of the web page is only shown; and who may not is refused, with OK, too
fn web_page(w: &World, all: usize) {
    let mut app = question(w);
    let seen = ask(w, &mut app, &format!("sure\npage\n{QUESTION}\n0"));
    let press = |may: &str, key: &str| format!("{may}\n{key}\n{}\n{}", at(&seen), row(&seen, "Delete"));
    assert!(at(&seen).contains('.'), "the recording's mark: {seen}");
    for may in ["sure", "beside sure", "change", "beside\nguest"] {
        ask(w, &mut app, &format!("{may}\npage\n{QUESTION}\n0"));
        for key in ["right", "left"] {
            ask(w, &mut app, &press(may, key));
        }
        assert_eq!(videos(w), all, "{may}");
    }
    for may in ["change\nguest", "beside\nguest", "change", "read"] {
        let said = ask(w, &mut app, &press(may, "ok"));
        assert_eq!(videos(w), all, "{may}: {said}");
    }
    // the same words of who may: it was the right that was missing, and no word
    let was = kept(w);
    let said = ask(w, &mut app, &press("sure", "ok"));
    assert_eq!(videos(w), all - 1, "{said}");
    super::draws::put_back(w, &was);
}

/// The player, and the last 15 seconds in it: no key there is for a file
fn player(w: &World, all: usize) {
    for replay in [false, true] {
        for key in DIRECTIONS.into_iter().chain([Key::Ok, Key::Back]) {
            let mut app = question(w);
            app.go(Place::Home, 0);
            app.play(0, replay);
            hold(&mut app, key);
            app.key_down(key);
            app.draw();
            assert_eq!(videos(w), all, "{key:?}, replay {replay}");
        }
    }
}

/// "Auto-delete oldest" deletes flights later on: moving over it does not switch it on
fn the_oldest(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.screen = Screen::unseen(c"home");
    let row = app.with_home(|h| nth(&group::page(h, Group::Recordings), "Auto-delete oldest"));
    let there = |app: &mut App, row: i32| {
        (app.place, app.at, app.sel, app.held, app.rail) = (Place::Group, Group::Recordings as usize, row, None, false);
        app.draw();
    };
    for key in [Key::Right, Key::Left] {
        there(&mut app, row);
        hold(&mut app, key);
        assert!(!app.recordings.favourites.clears(), "{key:?} has switched it on");
    }
    // in one with the push onto it, and read late
    for (read, pressed) in [(0, 0), (20, 20), (200, 200), (900, 20)] {
        there(&mut app, row - 1);
        app.now += 5000;
        let down = app.now;
        app.key_down_at(Key::Down, down);
        app.now += read;
        app.key_down_at(Key::Ok, down + pressed);
        assert_eq!((app.sel, &*app.notice, app.recordings.favourites.clears()), (row, TURN_AGAIN, false), "read {read}, pressed {pressed}");
    }
    // Down is held until it is there: the step counts, not the push long before it
    there(&mut app, row - 3);
    app.now += 5000;
    app.key_down(Key::Down);
    for _ in 0..HELD_MS / 20 {
        if app.sel == row {
            break;
        }
        app.now += 20;
        app.key_held(Some(Key::Down));
    }
    assert_eq!(app.sel, row, "Down leads there");
    let step = app.now;
    app.now += 500;
    app.key_down_at(Key::Ok, step + 20);
    assert_eq!((app.sel, &*app.notice, app.recordings.favourites.clears()), (row, TURN_AGAIN, false), "held onto it");
    app.key_held(None);
    there(&mut app, row);
    for is_on in [true, false] {
        app.now += 1000;
        app.key_down(Key::Ok);
        assert_eq!(app.recordings.favourites.clears(), is_on, "{}", app.notice);
    }
}

fn by_a_press(w: &World, all: usize) {
    let was = kept(w);
    let mut app = question(w);
    hold(&mut app, Key::Down);
    app.now += 500;
    app.key_down(Key::Ok);
    assert_eq!((videos(w), &*app.notice), (all - 1, "Recording deleted"));
    super::draws::put_back(w, &was);
}

pub(super) fn only_by_a_press(w: &World) {
    let all = videos(w);
    assert!(all > 0);
    joystick(w, all);
    web_keys(w, all);
    mouse(w, all);
    web_page(w, all);
    player(w, all);
    by_a_press(w, all);
    in_one_with_the_push(w, all);
    in_one_with_a_long_push(w, all);
    in_a_slow_round(w, all);
    the_oldest(w);
}
