//! The ring of the top row: it turns while the front camera or a service starts, only its own place is drawn, and then Home is still again.

use std::os::unix::fs::PermissionsExt;
use std::time::Instant;

use home_pages::behind::ROOM;
use home_ui::{HEIGHT, WIDTH};

use super::redraw::{set, Both};
use super::*;
use crate::room::tests::has_ended;

/// Home's rounds for so long, as in run.rs: the pictures, their parts, and the time that they took
fn goes_on(app: &mut App, ms: i64) -> (usize, Vec<[i32; 4]>, Duration) {
    let (until, mut n, mut parts) = (app.now + ms, 0, vec![]);
    let begun = Instant::now();
    while app.now < until {
        app.ring_step();
        if app.dirty {
            parts.extend(app.draw());
            n += 1;
        }
        app.now += i64::from(app.ring_wait(100));
        app.room_step();
    }
    (n, parts, begun.elapsed())
}

fn keep(app: &mut App, name: &str) {
    let Some(folder) = std::env::var_os("RING_OUT") else { return };
    let rgb = app.screen.as_mut().unwrap().pixels().unwrap().iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect::<Vec<_>>();
    fs::write(Path::new(&folder).join(format!("{name}.ppm")), [format!("P6\n{WIDTH} {HEIGHT}\n255\n").as_bytes(), &rgb].concat()).unwrap();
}

fn word(app: &mut App) -> String {
    app.with_home(|h| h.room_why.clone())
}

#[test]
fn it_turns_while_something_starts() {
    let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let w = World::new();
    crate::receiver::STANDS.set(Some(crate::receiver::wall()));
    std::env::set_var("TG_ROOT", &w.0);
    std::env::set_var("TG_UI_FONTS", Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
    fs::create_dir_all(w.0.join("run/display")).unwrap();
    let program = w.0.join("home_over");
    fs::write(&program, "#!/bin/sh\nexec sleep 60\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let mut both = Both::new(&w);
    let mut app = w.calm(Air::Nothing);
    app.core.now.list.clear();
    both.open(&mut app, true);
    app.go(Place::Home, 0);
    set(&mut app, ROOM, "off");
    // after 3 s it is known that there is no room
    goes_on(&mut app, 4000);
    assert_eq!(goes_on(&mut app, 5000).0, 0, "nothing starts, and nothing is drawn");

    // the camera, from the moment it is wanted
    w.put("run/display/cameras", "open\n");
    set(&mut app, ROOM, "on");
    app.focus = Focus { line: Line::Top, at: 1, ..Focus::default() };
    goes_on(&mut app, 200);
    both.draw(&mut app, "it starts");
    let (n, parts, took) = goes_on(&mut app, 3000);
    assert!((45..=60).contains(&n), "{n} pictures in 3 s");
    assert!(parts.iter().all(|b| b[2] - b[0] <= 76 && b[3] - b[1] <= 76), "{parts:?}");
    println!("ring: {n} pictures in 3 s, {} us each with the rounds, {:.2} % of one processor", took.as_micros() / n as u128, took.as_secs_f64() / 3.0 * 100.0);
    for step in 0..25 {
        app.now += 60;
        app.ring_step();
        both.draw(&mut app, "it turns");
        if step == 3 {
            keep(&mut app, "ring-camera");
        }
    }

    // it is not seen: still
    app.search.opened(true, app.now);
    goes_on(&mut app, 100);
    assert_eq!(goes_on(&mut app, 1000).0, 0, "a question lies over it");
    app.search.put_away();
    w.put("run/display/popup.off", "off\n");
    // meanwhile the plain ground for the camera gives way to the usual background
    goes_on(&mut app, 1000);
    assert_eq!(goes_on(&mut app, 1000).0, 0, "tapped away");
    w.away("run/display/popup.off");
    assert!(goes_on(&mut app, 500).0 >= 7);
    app.go(Place::Receivers, 0);
    goes_on(&mut app, 100);
    assert_eq!(goes_on(&mut app, 300).0, 0, "another page");
    app.go(Place::Home, 0);

    // nobody wears the goggles: it waits
    w.put("run/display/cameras.why", "not worn\n");
    goes_on(&mut app, 200);
    assert!(goes_on(&mut app, 5000).0 <= 1);
    assert_eq!(word(&mut app), "goggles not worn");
    w.away("run/display/cameras.why");
    assert!(goes_on(&mut app, 1000).0 >= 15, "put on");

    // only core.display knows what it waits for: no ring, and no fault
    app.notice.clear();
    for (says, why) in [("aircraft", "DJI link unknown"), ("screen", "screen in use")] {
        w.put("run/display/cameras.why", &format!("{says}\n"));
        goes_on(&mut app, 8000);
        assert_eq!((goes_on(&mut app, 12_000).0, &*word(&mut app), &*app.notice), (0, why, ""));
        w.away("run/display/cameras.why");
        assert!(goes_on(&mut app, 1000).0 >= 15, "{says} no more");
    }

    // it does not come, and nobody knows why
    goes_on(&mut app, 15_000);
    assert_eq!((goes_on(&mut app, 5000).0, &*word(&mut app)), (0, "waiting"));

    // DJI does not open it: that is a fault. Not while core.display waits for something
    for (says, why) in [("", "error, retrying"), ("aircraft\n", "DJI link unknown")] {
        set(&mut app, ROOM, "off");
        goes_on(&mut app, 4000);
        has_ended(&mut app.room);
        w.away("run/display/cameras");
        if !says.is_empty() {
            w.put("run/display/cameras.why", says);
        }
        app.notice.clear();
        set(&mut app, ROOM, "on");
        goes_on(&mut app, 7000);
        assert_eq!((&*word(&mut app), app.notice.is_empty()), (why, !says.is_empty()));
    }
    // it waits no more, and DJI still does not open it: said now
    w.away("run/display/cameras.why");
    goes_on(&mut app, 4000);
    assert!(app.notice.is_empty() && word(&mut app).is_empty());
    goes_on(&mut app, 2000);
    assert_eq!((&*word(&mut app), &*app.notice), ("error, retrying", "Front camera error. Retrying"));
    w.put("run/display/cameras", "open\n");

    // it is there. Its layer is locked by a program of its own, as on the goggles
    set(&mut app, ROOM, "off");
    goes_on(&mut app, 3000);
    has_ended(&mut app.room);
    set(&mut app, ROOM, "on");
    assert!(goes_on(&mut app, 1000).0 >= 15);
    fs::create_dir_all(w.0.join("data/tinkerglass/run/display")).unwrap();
    let lock = File::create(w.0.join("data/tinkerglass/run/display/over.lock")).unwrap();
    lock.try_lock().unwrap();
    goes_on(&mut app, 200);
    assert!(app.room.is_shown());
    assert_eq!((goes_on(&mut app, 5000).0, &*word(&mut app)), (0, ""));
    // a double tap: core.display says so, and then takes the view from Home, which still wants it
    w.put("run/display/cameras.why", "aside\n");
    w.away("run/display/cameras");
    drop(lock);
    // the usual background is back after 6 s
    goes_on(&mut app, 7000);
    assert_eq!((goes_on(&mut app, 15_000).0, &*word(&mut app)), (0, "waiting"), "tapped aside");
    // back, and it does not come, and nobody knows why
    w.away("run/display/cameras.why");
    assert!(goes_on(&mut app, 1000).0 >= 15, "tapped back");
    goes_on(&mut app, 15_000);
    assert_eq!((goes_on(&mut app, 5000).0, &*word(&mut app)), (0, "waiting"));
    set(&mut app, ROOM, "off");
    goes_on(&mut app, 4000);

    // a service, the same ring
    let service = |id: &str, phase| Service { id: id.into(), name: id.into(), phase, ..Service::default() };
    app.core.now.list =
        vec![service("network", Phase::On), service("airdrop", Phase::Starting), service("smbshare", Phase::On), service("airplaytv", Phase::Off)];
    app.focus = Focus::default();
    goes_on(&mut app, 200);
    let (n, parts, _) = goes_on(&mut app, 3000);
    assert!((45..=60).contains(&n) && parts.iter().all(|b| b[2] - b[0] <= 76), "{n}");
    both.draw(&mut app, "a service");
    keep(&mut app, "ring-service");
    // one that hangs does not keep Home busy for ever
    goes_on(&mut app, 60_000);
    assert_eq!(goes_on(&mut app, 5000).0, 0);
    // and the next one has its own time
    app.core.now.list[3].phase = Phase::Starting;
    let (n, parts, _) = goes_on(&mut app, 3000);
    assert!((45..=60).contains(&n) && parts.iter().skip(1).all(|b| b[2] - b[0] <= 76), "{n} {parts:?}");
    both.draw(&mut app, "one of two");
    app.core.now.list[3].phase = Phase::Off;
    app.core.now.list[1].phase = Phase::On;
    app.dirty = true;
    goes_on(&mut app, 200);
    both.draw(&mut app, "it is on");
    assert_eq!(goes_on(&mut app, 5000).0, 0);
}
