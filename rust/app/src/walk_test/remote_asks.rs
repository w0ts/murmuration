//! For which page a button of the web page was pressed, and when: a question is answered only by who has seen it.

use super::*;

/// A button that comes late does not press another page than the one that was in the picture
pub(super) fn the_page_that_was_meant(w: &World) {
    let late = r#""late":true"#;
    let (mut app, mut page) = (on_page(w, Place::General, 0), Page::default());
    let old = app.spots.page();
    let again = |app: &mut App| {
        app.draw();
        app.spots_step(None);
    };
    // it came by itself, or the wearer opened it
    app.now += 5000;
    app.enter(Place::Power, 0);
    again(&mut app);
    let was = on(&app);
    let press = format!("down#{old}");
    assert!(page.says(w, &mut app, &press).contains(late));
    page.tap(w, &mut app, &press);
    assert_eq!(on(&app), was);
    page.says(w, &mut app, "");
    let now = format!("down#{}", app.spots.page());
    assert!(!page.says(w, &mut app, &now).contains(late));
    rounds(&mut app, 1);
    assert_ne!(on(&app), was);
    // two quick ones: the second was pressed before the picture of the first one's page came
    let (mut app, mut page) = (on_page(w, Place::Region, 0), Page::default());
    app.enter(Place::Radio, 1);
    again(&mut app);
    let first = app.spots.page();
    page.tap(w, &mut app, &format!("back#{first}"));
    again(&mut app);
    assert_eq!(app.place, Place::Region, "{}", app.notice);
    let was = app.sel;
    page.tap(w, &mut app, &format!("down#{first}"));
    assert!(app.place == Place::Region && app.sel != was);
}

/// A question: a press from before it was seen is no answer to it, even on the way of the presses before
pub(super) fn a_question_that_was_seen(w: &World) {
    let late = r#""late":true"#;
    let again = |app: &mut App| {
        app.draw();
        app.spots_step(None);
    };
    let lists = [(Place::Sure, 1), (Place::Delete, 0), (Place::ClipDelete, 0), (Place::RegionAsk, 1), (Place::RadioDelete, 1), (Place::Service, 0)];
    for (place, at) in lists {
        let row = |a: &str| ServiceRow { id: format!("ask.7.{a}"), label: a.into(), ..ServiceRow::default() };
        let firewall = Service { id: "firewall".into(), name: "Firewall".into(), phase: Phase::On, ..Service::default() };
        let (mut app, mut page) = (on_page(w, Place::General, 0), Page::default());
        app.core.now.list = vec![firewall];
        if place == Place::Service {
            // it is asked on the page that is open
            app.enter(place, at);
            again(&mut app);
        }
        let old = app.spots.page();
        page.tap(w, &mut app, &format!("left#{old}"));
        if place == Place::Service {
            app.core.now.list[0].rows = ["allow", "once", "block"].map(row).into();
        } else {
            app.enter(place, at);
            app.craft = Some(at);
        }
        (app.rail, app.sel) = (false, 0);
        // it is there, and was not drawn yet
        let was = on(&app);
        for key in ["down", "ok"] {
            page.tap_bare(w, &mut app, &format!("{key}#{old}"));
            assert_eq!(on(&app), was, "{place:?}: {key} in the same moment");
        }
        again(&mut app);
        assert!(app.remote.acts(app.now) && app.spots.page() != old);
        let was = on(&app);
        for word in [format!("down#{old}"), "down".into(), format!("ok#{old}"), "ok".into(), format!("back#{old}")] {
            assert!(page.says(w, &mut app, &word).contains(late), "{place:?} {word}");
            rounds(&mut app, 3);
            page.says(w, &mut app, "");
            rounds(&mut app, 3);
            assert_eq!(on(&app), was, "{place:?} {word}");
        }
        page.tap(w, &mut app, "down");
        assert_ne!(on(&app), was, "{place:?}: with its own number it counts");
    }
    // those that are no list of rows
    for place in [Place::Ground, Place::Failed, Place::Stop, Place::PlayAsk, Place::DjiAsk, Place::VtxAsk] {
        let (mut app, mut page) = (on_page(w, Place::General, 0), Page::default());
        let old = app.spots.page();
        page.tap(w, &mut app, &format!("up#{old}"));
        app.place = place;
        app.spots_step(None);
        for word in [format!("ok#{old}"), "ok".into()] {
            assert!(page.says(w, &mut app, &word).contains(late), "{place:?} {word}");
            page.says(w, &mut app, "");
        }
    }
}

/// The question has gone by itself, as the firewall's: its answer, still on its way, is no press on the row that is there now
pub(super) fn a_question_that_has_gone(w: &World) {
    let late = r#""late":true"#;
    let row = |a: &str| ServiceRow { id: format!("ask.7.{a}"), label: a.into(), ..ServiceRow::default() };
    let rows = || ["allow", "once", "block"].map(row);
    let firewall = Service { id: "firewall".into(), name: "Firewall".into(), phase: Phase::On, rows: rows().into(), ..Service::default() };
    let (mut app, mut page) = (on_page(w, Place::Receivers, 0), Page::default());
    let again = |app: &mut App| {
        app.draw();
        app.spots_step(None);
    };
    app.core.now.list = vec![firewall];
    app.enter(Place::Service, 0);
    (app.rail, app.sel) = (false, 0);
    again(&mut app);
    let asked = app.spots.page();
    // the browser acts, and has seen it
    page.tap(w, &mut app, &format!("down#{asked}"));
    assert!(app.remote.acts(app.now));
    app.core.now.list[0].rows = vec![];
    app.leave();
    (app.rail, app.sel) = (false, 0);
    again(&mut app);
    let was = on(&app);
    for word in [format!("down#{asked}"), format!("ok#{asked}")] {
        assert!(page.says(w, &mut app, &word).contains(late), "{word}");
        rounds(&mut app, 3);
        page.says(w, &mut app, "");
        rounds(&mut app, 3);
        assert_eq!(on(&app), was, "{word}");
    }
    let now = format!("down#{}", app.spots.page());
    page.tap(w, &mut app, &now);
    assert_ne!(on(&app), was, "with the number of what is there it counts");
}

/// A word with the page and the time: both have to be right, and what is only said again misses nothing
pub(super) fn the_page_and_the_time(w: &World) {
    let late = r#""late":true"#;
    let start = || {
        let mut app = on_page(w, Place::General, 0);
        app.now += 5000;
        app.spots_step(None);
        let (page, was) = (app.spots.page(), on(&app));
        (app, page, was)
    };
    let say = |app: &mut App, words: &str| {
        let said = ask(w, app, &format!("sure\nkeys\n7\n{words}"));
        rounds(app, 3);
        said
    };
    for (since, off, is_done) in [(0, 0, true), (1500, 0, false), (0, 1000, false)] {
        let (mut app, page, was) = start();
        let word = format!("5,{}\ndown#{}", app.now - since, page - off);
        assert_eq!(say(&mut app, &word).contains(late), !is_done, "{word}");
        assert_eq!(on(&app) != was, is_done, "{word}");
    }
    // each of the words before it, too: and what was pressed after one that missed was meant to come after it
    let (mut app, page, was) = start();
    let word = format!("7,{now}\ndown#{page}\n5,{now} down#{old}\n6,{now} ", now = app.now, old = page - 1000);
    assert!(say(&mut app, &word).contains(late));
    assert!(on(&app) == was, "the second one alone is something else");
    // held, while another page comes
    let (mut app, page, _) = start();
    let word = format!("down#{page}");
    assert!(!ask(w, &mut app, &format!("sure\nkeys\n7\n5\n{word}")).contains(late));
    rounds(&mut app, 1);
    app.enter(Place::Radio, 1);
    app.draw();
    app.spots_step(None);
    for n in 6..9 {
        assert!(!ask(w, &mut app, &format!("sure\nkeys\n7\n{n}\n{word}")).contains(late), "{n}");
    }
}

/// A word is said again until an answer has come: what was refused is not done when the reason has gone
pub(super) fn refused_once(w: &World) {
    for (may, a) in [("read", Air::Nothing), ("change", Air::StateUnknown)] {
        let mut app = shown(w, Air::Nothing);
        w.air(a);
        let was = app.focus.line;
        assert!(!is_free(&ask(w, &mut app, &format!("{may}\nkeys\n7\n1\ndown"))));
        w.air(Air::Nothing);
        app.now += 300;
        assert!(is_free(&ask(w, &mut app, "change\nkeys\n7\n1\ndown")), "{may}");
        rounds(&mut app, 3);
        assert_eq!(app.focus.line, was, "{may}");
        // without an answer to the first one the next was meant for where that leads
        assert!(ask(w, &mut app, "change\nkeys\n7\n3\ndown\n1 down\n2 ").contains("late"));
        rounds(&mut app, 3);
        assert_eq!(app.focus.line, was, "{may}");
        ask(w, &mut app, "change\nkeys\n7\n5\ndown\n4 ");
        rounds(&mut app, 3);
        assert_ne!(app.focus.line, was, "{may}: let go, and pressed again");
    }
}

/// The page says when it was pressed, by the clock that it has from Home
pub(super) fn on_its_way(w: &World) {
    let say = |app: &mut App, n: u64, at: i64, held: &str| ask(w, app, &format!("change\nkeys\n7\n{n},{at}\n{held}"));
    let mut app = shown(w, Air::Nothing);
    let (now, was) = (app.now, app.focus.line);
    assert!(say(&mut app, 1, now, "").contains(&format!("\"at\":{now}")));
    say(&mut app, 2, now - 1500, "down");
    rounds(&mut app, 3);
    assert_eq!(app.focus.line, was, "too old");
    // the wearer has pressed since, and that is long enough ago for a new one
    say(&mut app, 3, now, "");
    let before = app.now;
    by_hand(&mut app, Key::Down);
    app.now += WEARER;
    let was = (app.place, app.focus.line);
    let now = app.now;
    say(&mut app, 4, before, "down");
    rounds(&mut app, 3);
    assert_eq!((app.place, app.focus.line), was, "meant for what was there before");
    // both in one word: only the new one counts, also when they are said again
    ask(w, &mut app, &format!("change\nkeys\n7\n7,{now}\nup\n5,{before} \n6,{before} down"));
    ask(w, &mut app, &format!("change\nkeys\n7\n7,{now}\nup\n5,{before} \n6,{before} down"));
    rounds(&mut app, 3);
    assert_ne!((app.place, app.focus.line), was);
    // a row is not scrolled for it, either
    let mut app = shown(w, Air::Nothing);
    app.open_settings();
    app.section(Place::General, 0);
    app.rail = false;
    app.draw();
    let before = app.now;
    by_hand(&mut app, Key::Down);
    app.draw();
    app.now += WEARER;
    let (row, now, was) = (format!("down@960,540,{}", app.spots.page()), app.now, app.sel);
    say(&mut app, 1, before, &row);
    assert_eq!(app.sel, was);
    say(&mut app, 2, now, &row);
    assert_eq!(app.sel, was + 1);
}

/// Down comes too late, and OK behind it in time: that was meant for what Down leads to
pub(super) fn all_or_nothing(w: &World) {
    let mut app = shown(w, Air::Nothing);
    let was = (app.place, app.focus.line, app.focus.at);
    let (old, now) = (app.now - 1500, app.now);
    let answer = ask(w, &mut app, &format!("change\nkeys\n7\n4,{now}\n\n1,{old} down\n2,{old} \n3,{now} ok"));
    rounds(&mut app, 3);
    assert_eq!((app.place, app.focus.line, app.focus.at), was);
    assert!(answer.contains("\"late\":true"), "{answer}");
    // each in a request of its own: when the page says OK it does not know yet that Down was refused
    let mut app = shown(w, Air::Nothing);
    ask(w, &mut app, &format!("change\nkeys\n7\n1,{old}\ndown"));
    let answer = ask(w, &mut app, &format!("change\nkeys\n7\n3,{now}\nok\n1,{old} down\n2,{now} "));
    assert!(answer.contains("\"late\":true"), "{answer}");
    ask(w, &mut app, &format!("change\nkeys\n7\n5,{now}\nok\n1,{old} down\n2,{now} \n3,{now} ok\n4,{now} "));
    rounds(&mut app, 3);
    assert_eq!((app.place, app.focus.line, app.focus.at), was);
    // held for long, and said again with the time when that began: it is no new press, and not late
    let begun = app.now;
    for n in 6..16 {
        let answer = ask(w, &mut app, &format!("change\nkeys\n7\n{n},{begun}\ndown"));
        assert!(is_free(&answer), "{n}: {answer}");
        rounds(&mut app, 10);
        assert!(app.remote.down().is_some(), "{n}");
    }
    assert_ne!(app.focus.line, was.1);
    // a release alone may be late: it only ends what is held
    let answer = ask(w, &mut app, &format!("change\nkeys\n7\n16,{begun}\n"));
    rounds(&mut app, 2);
    assert!(is_free(&answer) && app.remote.down().is_none(), "{answer}");
}

/// Down was for another page than OK, which comes behind it: that was meant for where Down leads
pub(super) fn nothing_after_one_that_missed(w: &World) {
    let late = r#""late":true"#;
    let say = |app: &mut App, words: &str| {
        let said = ask(w, app, &format!("sure\nkeys\n7\n{words}"));
        rounds(app, 3);
        said
    };
    let start = || {
        let app = on_page(w, Place::Receivers, 0);
        let (now, page, was) = (app.now, app.spots.page(), (app.place, on(&app)));
        (app, now, page, was)
    };
    let (mut app, now, page, was) = start();
    let old = page - 1000;
    assert!(say(&mut app, &format!("4,{now}\n\n1,{now} down#{old}\n2,{now} \n3,{now} ok#{page}")).contains(late));
    assert_eq!((app.place, on(&app)), was, "in one request");
    let (mut app, now, page, was) = start();
    let old = page - 1000;
    assert!(say(&mut app, &format!("1,{now}\ndown#{old}")).contains(late));
    assert!(say(&mut app, &format!("3,{now}\nok#{page}\n1,{now} down#{old}\n2,{now} ")).contains(late));
    assert_eq!((app.place, on(&app)), was, "in a request of its own, on its way already");
    // the page has heard of it, and begins anew
    assert!(!say(&mut app, &format!("5,{now}\ndown#{page}\n4,{now} ")).contains(late));
    assert_ne!((app.place, on(&app)), was);
}
