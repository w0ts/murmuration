//! The list of the drones by the joystick alone: the plus behind them on Home, and a drone that is held.

use super::*;

/// The joystick goes to the row with this name, and presses
fn choose(app: &mut App, label: &str) {
    let rows = |app: &mut App| {
        let nav = app.nav();
        app.with_home(|h| home_pages::list::tells(h, &nav))
    };
    let n = rows(app).3;
    (0..n).for_each(|_| press(app, Key::Up));
    for _ in 0..=n {
        if rows(app).1 == label {
            return press(app, Key::Ok);
        }
        press(app, Key::Down);
    }
    let seen = rows(app);
    panic!("{label} is not on {:?}: {seen:?}", app.place);
}

fn names(app: &App) -> Vec<&str> {
    app.fleet.crafts.iter().map(|c| &*c.name).collect()
}

fn hold_on(app: &mut App, at: usize) {
    app.focus = Focus { line: Line::Craft, at, ..Focus::default() };
    hold_ok(app);
    assert_eq!(app.place, Place::Tile);
}

fn plus(app: &mut App) {
    assert_eq!(app.place, Place::Home);
    app.focus = Focus { line: Line::Craft, at: app.fleet.crafts.len(), ..Focus::default() };
    press(app, Key::Ok);
    assert_eq!(app.place, Place::New);
}

pub fn all(w: &World) {
    by_hand(w);
    the_current_one(w);
    on_djis_link(w);
}

fn by_hand(w: &World) {
    // Back leads to the choice, and then to Home
    let mut app = w.calm(Air::Nothing);
    plus(&mut app);
    choose(&mut app, "Current drone");
    assert_eq!(app.place, Place::New, "there is none");
    choose(&mut app, "Manual setup");
    assert_eq!(app.place, Place::Add);
    press(&mut app, Key::Back);
    assert_eq!((app.place, app.sel), (Place::New, 1));
    press(&mut app, Key::Back);
    assert_eq!((app.place, app.focus.at, app.fleet.crafts.len()), (Place::Home, 4, 4));
    plus(&mut app);
    for label in ["Manual setup", "Analog"] {
        choose(&mut app, label);
    }
    assert_eq!((app.place, names(&app)), (Place::Craft, vec!["mini", "Swift 75", "Martin", "maxi", "Analog drone"]));
    choose(&mut app, "Receiver");
    assert_eq!(app.fleet.crafts[4].source, Source::Fpvos);
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home);

    // held on a drone
    hold_on(&mut app, 1);
    choose(&mut app, "Edit");
    assert_eq!((app.place, app.craft), (Place::Craft, Some(1)));
    press(&mut app, Key::Back);
    assert_eq!((app.place, app.focus.at), (Place::Home, 1));

    // all of them go: the plus is still there
    for left in (0..5).rev() {
        hold_on(&mut app, 0);
        choose(&mut app, "Remove");
        choose(&mut app, "Remove");
        assert_eq!((app.place, app.focus.at, app.fleet.crafts.len()), (Place::Home, 0, left));
    }
    plus(&mut app);
    choose(&mut app, "Manual setup");
    choose(&mut app, "DJI");
    assert_eq!((app.place, names(&app)), (Place::Craft, vec!["DJI drone"]));
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::Home, "it was added from there");
}

/// What the running receiver has is saved, with another name, and nothing is asked of the radio
fn the_current_one(w: &World) {
    let (mut app, _lock) = w.analog();
    let was = w.want();
    app.go(Place::Home, 0);
    app.search.put_away();
    plus(&mut app);
    choose(&mut app, "Current drone");
    assert_eq!((app.place, app.fleet.crafts.len()), (Place::Current, 4), "nothing is saved yet");
    press(&mut app, Key::Back);
    assert_eq!(app.place, Place::New);
    choose(&mut app, "Current drone");
    choose(&mut app, "Name");
    assert_eq!((app.place, app.typing.text.as_str()), (Place::Name, "Analog drone"));
    app.typing.text = "whoop".into();
    app.leave();
    app.keep_typed();
    assert_eq!((app.place, app.fleet.crafts.len()), (Place::Current, 4));
    choose(&mut app, "Save");
    assert_eq!((app.place, app.focus.at, names(&app)), (Place::Home, 4, vec!["mini", "Swift 75", "Martin", "maxi", "whoop"]));
    let c = &app.fleet.crafts[4];
    assert_eq!((c.source, c.channel.as_str()), (Source::Analog, "R5"));
    assert!(fs::read_to_string(app.places.fleet()).unwrap().ends_with("craft=analog|R5|whoop\n"));

    // it is that one now: not added a second time
    plus(&mut app);
    choose(&mut app, "Current drone");
    assert_eq!((app.place, app.craft, app.fleet.crafts.len()), (Place::Craft, Some(4), 5));
    press(&mut app, Key::Back);

    // armed: neither way, and not on the page that was open already
    app.receive.running.name.clear();
    app.fleet.crafts[4].channel = "F4".into();
    plus(&mut app);
    choose(&mut app, "Current drone");
    assert_eq!(app.place, Place::Current);
    w.put("run/radio/flying", "1\n");
    choose(&mut app, "Save");
    assert_eq!((app.place, app.fleet.crafts.len()), (Place::Current, 5));
    press(&mut app, Key::Back);
    for label in ["Current drone", "Manual setup"] {
        choose(&mut app, label);
        assert_eq!(app.place, Place::New, "{label}");
    }
    w.away("run/radio/flying");
    assert!(app.receive.receives() && was == w.want(), "the radio was asked for");
}

/// It is saved with its number, and then no question about it comes
fn on_djis_link(w: &World) {
    let mut app = w.fresh(Air::StateUnknown);
    app.fleet.crafts.retain(|c| c.source != Source::Dji);
    later(&mut app, 1000);
    app.search.put_away();
    plus(&mut app);
    choose(&mut app, "Current drone");
    choose(&mut app, "Save");
    assert_eq!((app.place, names(&app)), (Place::Home, vec!["Swift 75", "Martin", "Avata 2"]));
    assert_eq!(app.fleet.crafts[2].id, "DJI123");
    later(&mut app, 6000);
    assert!(!app.search.is_open() && app.place == Place::Home, "it asks about the one that was just saved");
    plus(&mut app);
    choose(&mut app, "Current drone");
    assert_eq!((app.place, app.craft, app.fleet.crafts.len()), (Place::Craft, Some(2), 3), "a second time");
    assert_eq!(w.want(), "", "the radio was asked for");
}
