//! DJI's own screen from the page that DJI's tile opens (dji_page.rs): always there, with the setting on, off, and switched off while the
//! page is open. That it is there without Home, too, is shown by the joined system.

use super::*;

const PAGES: [Place; 3] = [Place::Dji, Place::DjiPair, Place::DjiSettings];
pub(super) const FILE: &str = "vendor/tinkerglass/current/settings";

const KEPT: &str = "data/tinkerglass/config/home.conf";

/// As on the goggles: off as delivered, and what the user has chosen is kept in another file
pub(super) fn switch(w: &World, on: bool) {
    let text = fs::read_to_string(w.0.join(FILE)).unwrap();
    let others: String = text.lines().filter(|l| !l.contains("dji_receiver")).map(|l| format!("{l}\n")).collect();
    w.put(FILE, &(others + "bool\thome\tdji_receiver\t0\tExtended DJI mode\nlive\thome\tdji_receiver\n"));
    fs::create_dir_all(w.0.join(KEPT).parent().unwrap()).unwrap();
    w.put(KEPT, &format!("dji_receiver={}\n", i32::from(on)));
}

fn at_tile(app: &mut App) {
    app.go(Place::Home, 0);
    app.focus = Focus { line: Line::Receiver, at: 0, ..app.focus };
}

fn is_djis(app: &App, how: &str) {
    assert!(picture(app) && app.receive.running.source == Source::Dji, "{how}: {:?} {}", app.place, app.notice);
}

/// The tile: a linked aircraft's picture, or the page. Held, that one is in its menu
fn tile(w: &World) {
    for (a, held, page) in
        [(Air::Armed, false, false), (Air::StateUnknown, false, false), (Air::Lost, false, false), (Air::Armed, true, true), (Air::Nothing, false, true)]
    {
        let mut app = w.calm(a);
        let was = w.want();
        at_tile(&mut app);
        app.key_down(Key::Ok);
        assert!(app.pressed.is_some() && was == w.want(), "nothing before it is let go");
        for _ in 0..8 {
            app.now += STEP_MS;
            app.pressed_tick(held);
            app.tick();
        }
        if held {
            assert_eq!(app.place, Place::Tile);
            [Key::Down, Key::Ok].into_iter().for_each(|k| app.key(k));
        }
        if page {
            assert_eq!(app.place, Place::Dji, "{a:?}, held {held}");
            app.key(Key::Down);
            app.key(Key::Ok);
        }
        is_djis(&app, &format!("{a:?}, held {held}"));
        assert_eq!(was, w.want());
        if page && !held {
            // DJI's screen was open once, and counts as running: the page comes again, and its button still leads there
            at_tile(&mut app);
            app.key_down(Key::Ok);
            for _ in 0..8 {
                app.now += STEP_MS;
                app.pressed_tick(false);
                app.tick();
            }
            assert_eq!(app.place, Place::Dji, "{a:?}, a second time");
            [Key::Down, Key::Ok].into_iter().for_each(|k| app.key(k));
            is_djis(&app, &format!("{a:?}, a second time"));
            assert_eq!(was, w.want());
        }
    }
}

/// From each of the pages, whatever is in the air. `off`: the setting is switched off meanwhile, and Home knows it
fn from_every_page(w: &World, off: bool) {
    for a in FLIES.into_iter().chain([Air::Nothing]) {
        for place in PAGES {
            switch(w, true);
            let mut app = w.calm(a);
            let was = w.want();
            at_tile(&mut app);
            app.enter(Place::Dji, 0);
            if place != Place::Dji {
                app.enter(place, 0);
            }
            if off {
                switch(w, false);
                app.parts = home_pages::parts::Parts::load();
                later(&mut app, 500);
            }
            let how = format!("{a:?}, {place:?}, off {off}");
            match place {
                Place::Dji => app.key(Key::Down),
                Place::DjiPair => [Key::Right; 3].into_iter().for_each(|k| app.key(k)),
                _ => [Key::Back, Key::Down].into_iter().for_each(|k| app.key(k)),
            }
            app.key(Key::Ok);
            later(&mut app, 200);
            is_djis(&app, &how);
            assert_eq!(was, w.want(), "{how}: the radio was asked for");
        }
    }
}

/// Until when core.display leaves the directions to DJI, from now on
fn djis_turn(w: &World) -> i64 {
    let text = fs::read_to_string(w.0.join("tmp/tinkerglass-panel-dji")).unwrap();
    text.trim().strip_prefix("until=").unwrap().parse::<i64>().map(|at| if at == 0 { 0 } else { at - tg::now() }).unwrap()
}

/// The two tiles, whatever is in the air: nothing is asked of the radio, and the choice holds, also after a crash
fn legacy(w: &World) {
    fs::create_dir_all(w.0.join("tmp")).unwrap();
    for a in FLIES.into_iter().chain([Air::Nothing]) {
        w.away("run/home/dji");
        switch(w, true);
        let mut app = w.calm(a);
        let was = w.want();
        assert!(!app.dji_is_ours() && djis_turn(w) > 2000, "{a:?}: ours before the tile was pressed");
        app.grant(Wish::Start(Craft::default()));
        assert!(app.dji_is_ours() && djis_turn(w) == 0, "{a:?}");
        app.grant(Wish::DjiLegacy);
        later(&mut app, 200);
        is_djis(&app, &format!("{a:?}, legacy"));
        assert!(!app.dji_is_ours() && !app.djis_own.told.is_ours(tg::now()) && djis_turn(w) > 4000, "{a:?}");
        // said again before it is over
        w.away("tmp/tinkerglass-panel-dji");
        app.djis_own_step(tg::now() + 2100);
        assert!(djis_turn(w) > 6000);
        // Home begins again: it stays DJI legacy, whether the one before ended or crashed
        app.djis_own_end();
        assert!(!w.calm(a).dji_is_ours());
        let mut app = w.calm(a);
        app.grant(Wish::Start(Craft::default()));
        assert!(app.dji_is_ours() && djis_turn(w) == 0 && app.djis_own.told.is_ours(tg::now()), "{a:?}");
        app.djis_own_end();
        assert!(w.calm(a).dji_is_ours(), "{a:?}: ended in peace");
        assert!(!w.calm(a).dji_is_ours(), "{a:?}: that one never said that it ended");
        // the choice cannot be written down
        w.away("run/home/dji");
        fs::create_dir(w.0.join("run/home/dji")).unwrap();
        let mut app = w.calm(a);
        app.grant(Wish::Start(Craft::default()));
        assert!(!app.dji_is_ours());
        fs::remove_dir(w.0.join("run/home/dji")).unwrap();
        // the switch is off: DJI legacy
        w.away("run/home/dji");
        switch(w, false);
        let mut app = w.calm(a);
        app.grant(Wish::Start(Craft::default()));
        assert!(!app.dji_is_ours());
        assert_eq!(was, w.want(), "{a:?}: the radio was asked for");
    }
    w.away("run/home/dji");
}

pub fn screen(w: &World) {
    let before = fs::read_to_string(w.0.join(FILE)).unwrap();
    legacy(w);
    switch(w, true);
    tile(w);
    from_every_page(w, false);
    from_every_page(w, true);
    switch(w, true);
    // an aircraft of ours is armed: its receiver is not stopped, and the page says why
    let (mut app, _lock) = w.analog();
    w.air(Air::Armed);
    later(&mut app, 1000);
    let was = w.want();
    app.enter(Place::Dji, 0);
    app.key(Key::Down);
    app.key(Key::Ok);
    assert!(app.receive.running.source == Source::Analog && was == w.want() && !app.notice.is_empty(), "switched away from a receiver that runs");
    w.put(FILE, &before);
    w.away(KEPT);
}
