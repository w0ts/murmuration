//! A direction that is held, and a press that Home did not see the end of.

use home_pages::field::Kind;
use home_pages::logs::{Line as LogLine, MOST as LOG_LINES};
use home_pages::repeat::Repeat;

use super::*;

pub fn all(w: &World) {
    in_a_list(w);
    in_the_log(w);
    only_a_number(w);
    leaves_nothing(w);
    what_comes_up_under_it(w);
    a_press_and_its_end(w);
}

fn hold(app: &mut App, key: Option<Key>, ms: i64) {
    for at in (10..=ms).step_by(10) {
        app.now += 10;
        app.key_held(key);
        if at % STEP_MS == 0 {
            app.tick();
        }
    }
}

/// The one before was let go
fn push(app: &mut App, key: Key) {
    app.key_held(None);
    app.key_down(key);
}

fn on(w: &World, place: Place) -> App {
    let mut app = w.calm(Air::Nothing);
    app.go(place, 0);
    app.rail = false;
    app
}

fn is_over(app: &App) -> bool {
    app.repeat == Repeat::default()
}

fn in_a_list(w: &World) {
    let mut app = on(w, Place::Tile);
    push(&mut app, Key::Down);
    assert_eq!(app.sel, 1, "the first step is at once");
    hold(&mut app, Some(Key::Down), 380);
    assert_eq!(app.sel, 1, "too soon");
    hold(&mut app, Some(Key::Down), 40);
    assert_eq!(app.sel, 2);
    hold(&mut app, Some(Key::Down), 5000);
    let last = app.sel;
    assert!(app.place == Place::Tile && last == 2 && is_over(&app), "{:?}, {last}", app.place);
    push(&mut app, Key::Up);
    hold(&mut app, Some(Key::Up), 410);
    let at = app.sel;
    assert_eq!(at, last - 2);
    app.sel = last;
    hold(&mut app, None, 1000);
    hold(&mut app, Some(Key::Up), 1000);
    assert_eq!(app.sel, last, "let go, and it goes on without a new push");
}

/// The longest list: to its end in a few seconds
fn in_the_log(w: &World) {
    let mut app = on(w, Place::Logs);
    app.logs.lines = vec![LogLine { text: "a line".into(), ..LogLine::default() }; LOG_LINES];
    let from = app.now;
    push(&mut app, Key::Down);
    while !is_over(&app) && app.now < from + 60_000 {
        app.now += 10;
        app.key_held(Some(Key::Down));
    }
    let took = app.now - from;
    assert!(app.place == Place::Logs && app.sel as usize >= LOG_LINES && (3000..8000).contains(&took), "row {} after {took} ms", app.sel);
}

/// Left and Right: choices and switches change once for each push
fn only_a_number(w: &World) {
    let mut app = on(w, Place::Home);
    push(&mut app, Key::Right);
    app.key_held(None); // only then a number goes on
    let mut seen = vec![];
    for i in 0..app.parts.list.len() {
        app.go(Place::Part, 0);
        (app.at, app.rail) = (i, false);
        for n in 0..app.parts.list[i].fields.len() {
            app.sel = n as i32;
            let mut nav = app.nav();
            let (_, label, ..) = app.with_home(|h| home_pages::list::tells(h, &nav));
            let Some(kind) = app.parts.list[i].fields.iter().find(|f| f.label == label).map(|f| f.kind) else { continue };
            for key in [Key::Left, Key::Right] {
                assert_eq!(app.with_home(|h| home_pages::list::goes_on(h, &mut nav, key)), kind == Kind::Number, "{label}, {key:?}");
            }
            seen.push(kind);
        }
    }
    assert!(seen.contains(&Kind::Number) && seen.contains(&Kind::Choice) && seen.contains(&Kind::Switch), "{seen:?}");
}

/// It neither opens nor leaves a page
fn leaves_nothing(w: &World) {
    let mut app = w.calm(Air::Nothing);
    app.focus = Focus { line: Line::Craft, at: 2, ..Focus::default() };
    push(&mut app, Key::Left);
    hold(&mut app, Some(Key::Left), 3000);
    assert_eq!((app.place, app.focus.at), (Place::Home, 0));
    push(&mut app, Key::Left);
    let page = app.place;
    assert!(page != Place::Home && app.rail, "a new push opens Settings");
    hold(&mut app, Some(Key::Left), 2000);
    assert!(app.place == page && app.rail, "it goes on in the page that it opened: {:?}", app.place);
    push(&mut app, Key::Down);
    hold(&mut app, Some(Key::Down), 8000);
    assert!(app.rail && is_over(&app) && app.is_section() && app.place != page, "past the end of the sections");
    push(&mut app, Key::Ok);
    assert!(is_over(&app), "OK is no direction");
}

/// A page or a question that comes by itself, under the finger
fn what_comes_up_under_it(w: &World) {
    for place in [Place::Starting, Place::Failed, Place::Ground, Place::Stop, Place::PlayAsk] {
        let mut app = w.calm(Air::Nothing);
        app.key_down(Key::Down);
        app.go(place, 0);
        app.sel = 0;
        for _ in 0..60 {
            app.now += 10;
            app.key_held(Some(Key::Down));
        }
        assert_eq!((is_over(&app), app.sel), (true, 0), "{place:?}");
    }
    let mut app = on(w, Place::Tile);
    app.key_down(Key::Down);
    app.search.opened(false, app.now - 5000);
    let sel = app.sel;
    for _ in 0..200 {
        app.now += 10;
        app.key_held(Some(Key::Down));
    }
    assert_eq!((app.search.is_open(), app.sel), (true, sel), "it answers a question");
}

/// The end of a press starts a receiver only when it is the end of a press of now
fn a_press_and_its_end(w: &World) {
    let pressed = || {
        let mut app = w.calm(Air::Nothing);
        app.focus = Focus { line: Line::Craft, at: 1, ..Focus::default() };
        app.key_down(Key::Ok);
        assert!(app.pressed.is_some(), "the press is not kept");
        app
    };
    let starts = |app: &App| app.place != Place::Home || w.want().contains("source=analog\n");

    let mut app = pressed();
    app.key_held(None);
    app.pressed_tick(false);
    assert!(starts(&app), "let go, and it does not start");

    let mut app = pressed();
    app.screen = Screen::unseen(c"home");
    app.hide();
    app.key_held(None);
    app.pressed_tick(false);
    assert!(!starts(&app), "the window went away");

    // nobody has looked for long: the storage was busy, or the goggles slept
    let mut app = pressed();
    app.now += 1500;
    app.key_held(None);
    app.pressed_tick(false);
    assert!(!starts(&app), "seen 1.5 s later");
    let mut app = pressed();
    app.now += 1500;
    app.key(Key::Down);
    assert!(!starts(&app), "another button 1.5 s later");

    let mut app = pressed();
    app.key(Key::Exit);
    app.pressed_tick(false);
    assert!(!starts(&app) && app.pressed.is_none(), "told to stop, or Back held");
}
