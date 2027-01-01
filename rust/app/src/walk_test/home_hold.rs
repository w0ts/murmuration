//! A recording on Home's first page: a press plays it, held it opens the same menu as in the list, about that one. Back is where it was.

use home_pages::auto_record::Backpack;
use home_pages::channels::Source;
use home_pages::fleet::Craft;
use home_pages::home::Wish;
use home_pages::recordings::{self, View};
use home_pages::settings::Group;

use super::deletes::{hold, nth};
use super::draws::{kept, put_back};
use super::outside::put;
use super::*;
use crate::{On, Pressed};

const NAMES: [&str; 3] = ["DJI_0993.MOV", "DJI_0992.MOV", "DJI_0991.MOV"];

fn on(w: &World, at: usize) -> App {
    let mut app = w.calm(Air::Nothing);
    app.screen = Screen::unseen(c"home");
    app.go(Place::Home, 0);
    app.focus = Focus { line: Line::Clip, at, ..Focus::default() };
    app.draw();
    app
}

fn has(w: &World, name: &str) -> bool {
    w.0.join("DCIM/100MEDIA").join(name).exists()
}

fn opened(app: &App) -> String {
    app.recordings.open.as_ref().map(|c| c.name.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Calmly, a while after the last one
fn press(app: &mut App, key: Key) {
    app.now += 1000;
    app.key_down(key);
    app.key_held(None);
    app.pressed_tick(false);
}

fn short_and_long(w: &World) {
    for (i, name) in NAMES.iter().enumerate() {
        let mut app = on(w, i + 1);
        app.key_down(Key::Ok);
        assert_eq!(app.place, Place::Home, "nothing before it is let go");
        app.now += 200;
        app.pressed_tick(true);
        assert!(app.tile_fills() > 0, "it is seen how long it is held");
        app.key_held(None);
        app.pressed_tick(false);
        assert_eq!((app.place, app.play.clip()), (Place::Play, i), "a short press plays");

        let mut app = on(w, i + 1);
        hold(&mut app, Key::Ok);
        app.pressed_tick(false);
        app.press_tick(false);
        assert_eq!((app.place, app.at, app.sel), (Place::Clip, i, 0), "held, and let go");
        assert!(opened(&app).ends_with(name), "{} for {name}", opened(&app));
        let mut list = on(w, 1);
        list.go(Place::Clips, i as i32);
        list.lets_go[1].pressed(Key::Ok);
        list.key_held(None); // a press before it was let go: these goggles tell
        list.key_down(Key::Ok);
        for _ in 0..30 {
            list.now += 20;
            list.key_held(Some(Key::Ok));
            list.press_tick(true);
        }
        let rows = |app: &mut App| {
            app.with_home(|h| recordings::page(&h.card, View::One(i)).rows.iter().map(|r| r.label.as_deref().unwrap_or("").to_owned()).collect::<Vec<_>>())
        };
        assert_eq!((list.place, list.at, rows(&mut list)), (app.place, app.at, rows(&mut app)), "as in the list");
        press(&mut app, Key::Back);
        assert_eq!((app.place, app.focus.line, app.focus.at), (Place::Home, Line::Clip, i + 1));
        assert!(!app.fleet.menu, "what a drone's tile does is still told");
    }
}

/// On the question, the joystick on "Delete"
fn asked(w: &World, at: usize) -> App {
    let mut app = on(w, at);
    hold(&mut app, Key::Ok);
    for _ in 0..app.with_home(|h| nth(&recordings::page(&h.card, View::One(at - 1)), "Delete")) {
        press(&mut app, Key::Down);
    }
    app.now += 1000;
    hold(&mut app, Key::Ok);
    assert_eq!((app.place, app.sel), (Place::ClipDelete, 0), "held it only asks");
    app
}

fn deleted(w: &World) {
    let was = kept(w);
    for (at, name) in NAMES.iter().enumerate().map(|(i, name)| (i + 1, name)) {
        let mut app = asked(w, at);
        let next = app.recordings.clips.list.get(at).map(|c| c.name.clone());
        // in one with the push
        app.now += 1000;
        app.key_down(Key::Down);
        app.key_down(Key::Ok);
        assert_eq!((app.place, has(w, name)), (Place::ClipDelete, true), "{}", app.notice);
        app.key_held(None);
        app.now += 1000;
        app.key_down(Key::Ok);
        assert_eq!((app.place, &*app.notice, has(w, name)), (Place::Home, "Recording deleted", false));
        assert_eq!((app.focus.line, app.focus.at), (Line::Clip, at));
        assert_eq!(app.recordings.clips.list.get(at - 1).map(|c| c.name.clone()), next, "the gap is closed");
        put_back(w, &was);
    }
    // it was the last one: on the one before, and with none left on "All recordings"
    let mut app = on(w, 1);
    for clip in app.recordings.clips.list.split_off(NAMES.len()) {
        (1..=clip.parts.max(1)).for_each(|part| fs::remove_file(clip.file(&app.places.card, part)).unwrap());
    }
    for (at, to) in [(3, 2), (2, 1), (1, 1)] {
        let mut app = asked(w, at);
        press(&mut app, Key::Down);
        press(&mut app, Key::Ok);
        assert_eq!((app.place, &*app.notice, app.focus.at), (Place::Home, "Recording deleted", to));
        assert_eq!(app.recordings.clips.list.len(), at - 1);
    }
    put_back(w, &was);
}

fn guards(w: &World) {
    let was = kept(w);
    // it is still being written
    put(w, NAMES[0], 0);
    let mut app = asked(w, 1);
    press(&mut app, Key::Down);
    press(&mut app, Key::Ok);
    assert_eq!((app.place, &*app.notice, has(w, NAMES[0])), (Place::Clip, "Not deleted: recording in progress", true));
    put_back(w, &was);
    // in the air
    let mut app = asked(w, 1);
    w.put("run/radio/flying", "1\n");
    press(&mut app, Key::Down);
    press(&mut app, Key::Ok);
    assert_eq!((app.place, &*app.notice, has(w, NAMES[0])), (Place::Clip, "Not deleted: drone armed", true));
    w.away("run/radio/flying");
    let mut app = asked(w, 1);
    app.receive.dji.armed = Some(true);
    app.grant(Wish::Card(recordings::Wish::Delete(0)));
    assert_eq!((&*app.notice, has(w, NAMES[0])), ("Not deleted: drone armed", true), "DJI's own");
    // one of ours: the radio says so, with a receiver on or without
    let mut app = asked(w, 1);
    app.receive.armed.backpack = Backpack::On(Some(true));
    app.grant(Wish::Card(recordings::Wish::Delete(0)));
    assert_eq!((&*app.notice, has(w, NAMES[0])), ("Not deleted: drone armed", true), "the backpack");
    // nobody is armed, or nobody knows: that a receiver misses DISARMED in its text is no such word
    for (backpack, armed, ago) in [(Some(false), Some(false), 0), (None, None, 0), (None, Some(true), 0)] {
        put(w, "DJI_0995.MOV", 60);
        let mut app = asked(w, 1);
        app.receive.armed.backpack = Backpack::On(backpack);
        app.receive.said.armed = armed;
        app.receive.said.at = Some(app.now - ago);
        app.receive.dji.armed = Some(false).filter(|_| backpack.is_some());
        app.grant(Wish::Card(recordings::Wish::Delete(0)));
        assert!(!has(w, "DJI_0995.MOV"), "{backpack:?} {armed:?} {ago}: {}", app.notice);
    }
    put_back(w, &was);
}

/// Another one comes or goes meanwhile
fn others(w: &World) {
    let was = kept(w);
    let mut app = on(w, 1);
    hold(&mut app, Key::Ok);
    put(w, "DJI_0994.MOV", 20);
    press(&mut app, Key::Back);
    assert_eq!((app.place, app.focus.at, app.recordings.clips.list[1].name.ends_with(NAMES[0])), (Place::Home, 2, true), "on the same one");
    fs::remove_file(w.0.join("DCIM/100MEDIA/DJI_0994.MOV")).unwrap();

    let mut app = on(w, 1);
    app.key_down(Key::Ok);
    fs::remove_file(w.0.join("DCIM/100MEDIA").join(NAMES[0])).unwrap();
    app.look_at_card();
    app.now += 600;
    app.pressed_tick(true);
    assert_eq!((app.place, app.pressed.is_some()), (Place::Home, false), "that one is gone, and no other one opens");
    put_back(w, &was);
}

/// "Last 15 s" and "All recordings"
fn beside_them(w: &World) {
    let mut app = on(w, 0);
    app.key_down(Key::Ok);
    let waits = matches!(app.pressed, Some(Pressed { on: On::Tile(_), .. }));
    assert!(!waits && (app.place != Place::Home || !app.notice.is_empty()), "at once, as ever: {}", app.notice);
    let mut app = on(w, 4);
    press(&mut app, Key::Ok);
    assert_eq!(app.place, Place::Clips);
    let mut app = on(w, 4);
    hold(&mut app, Key::Ok);
    assert_eq!((app.place, app.at), (Place::Group, Group::Recordings as usize));
    press(&mut app, Key::Back);
    if app.place != Place::Home {
        press(&mut app, Key::Back);
    }
    assert_eq!((app.place, app.focus.line, app.focus.at), (Place::Home, Line::Clip, 4));
}

/// The receiver that was stopped for a recording is hidden: the newest recording, also one that nobody has read yet
fn the_newest(w: &World) {
    let was = kept(w);
    let mut app = on(w, 1);
    app.go(Place::Live, 0);
    app.fleet.hidden[Source::Analog as usize] = true;
    put(w, "DJI_0995.MOV", 20);
    app.grant(Wish::HomeAt(Craft { source: Source::Analog, channel: "R1".into(), ..Craft::default() }));
    assert!(app.recordings.clips.list[0].name.ends_with("DJI_0995.MOV"));
    assert_eq!((app.place, app.focus.line, app.focus.at), (Place::Home, Line::Clip, 1));
    put_back(w, &was);
}

/// While it is held another one is recorded, or the card is pulled out
fn while_held(w: &World) {
    let was = kept(w);
    for long in [true, false] {
        let mut app = on(w, 1);
        app.key_down(Key::Ok);
        put(w, "DJI_0994.MOV", 20);
        app.look_at_card();
        app.now += if long { 600 } else { 100 };
        app.key_held(long.then_some(Key::Ok));
        app.pressed_tick(long);
        if long {
            assert!(app.place == Place::Clip && opened(&app).ends_with(NAMES[0]), "{}", opened(&app));
        } else {
            assert_eq!((app.place, app.play.clip()), (Place::Play, 1), "the one that was pressed");
        }
        put_back(w, &was);
    }
    for long in [true, false] {
        let mut app = on(w, 2);
        app.key_down(Key::Ok);
        let (card, away) = (w.0.join("DCIM"), w.0.join("DCIM-away"));
        fs::rename(&card, &away).unwrap();
        app.look_at_card();
        app.now += if long { 600 } else { 100 };
        app.key_held(long.then_some(Key::Ok));
        app.pressed_tick(long);
        assert_eq!((app.place, app.pressed.is_some()), (Place::Home, false), "nothing opens");
        fs::rename(&away, &card).unwrap();
    }
}

/// Past Status, whose first picture waits for no settings: this page shows them, and they are read before it does
fn settings_of_now(w: &World) {
    let mut app = on(w, 4);
    app.grant_all(vec![Wish::Settings, Wish::Section(Place::Group, Group::Recordings as usize)]);
    assert!(app.place == Place::Group && !app.settings_due);
}

pub(super) fn all(w: &World) {
    let was = kept(w);
    NAMES.iter().zip([70, 80, 90]).for_each(|(name, ago)| put(w, name, ago));
    short_and_long(w);
    while_held(w); // before one is deleted: put back, a large one has nothing in it and does not play
    deleted(w);
    guards(w);
    others(w);
    beside_them(w);
    the_newest(w);
    settings_of_now(w);
    put_back(w, &was);
}
