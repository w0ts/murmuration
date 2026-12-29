//! The buttons from the web page, over the socket. Whatever is pressed there, on whatever page: nothing is deleted, formatted, turned
//! off or restarted, and nothing at all happens with a drone about.

use home_pages::remote::Point;
use home_pages::spots::{Spot, SECTIONS};
use home_ui::{HEIGHT, WIDTH};

use super::web::ask;
use super::*;

/// 46 of the 375 points that the smallest phone is high, in our own
const ARROW: i32 = 46 * HEIGHT / 375;
/// Of an OSD: Back is above it
const LAST_LINE: i32 = 54;

struct Page {
    n: u64,
}

impl Page {
    fn says(&mut self, w: &World, app: &mut App, held: &str) -> String {
        self.n += 1;
        ask(w, app, &format!("change\nkeys\n7\n{}\n{held}", self.n))
    }

    fn tap(&mut self, w: &World, app: &mut App, key: &str) {
        self.says(w, app, key);
        self.says(w, app, "");
        rounds(app, 3);
    }
}

/// As run.rs does it while Home is on the screen
fn rounds(app: &mut App, n: usize) {
    for _ in 0..n {
        app.now += 20;
        let (key, held) = app.with_remote(None, None);
        match key {
            Some(key) => app.key_down(key),
            None => app.key_held(held),
        }
        app.press_tick(held == Some(Key::Ok));
        app.pressed_tick(held == Some(Key::Ok));
        app.hold_tick();
        app.tick();
    }
}

fn center(s: &Spot) -> (i32, i32) {
    (s.area.x + s.area.w / 2, s.area.y + s.area.h / 2)
}

/// What can be pointed at, as the goggles' screen has it
fn seen(app: &mut App) -> Vec<Spot> {
    app.draw();
    let all = (0..HEIGHT).step_by(12).flat_map(|y| (0..WIDTH).step_by(12).map(move |x| (x, y)));
    let mut found: Vec<Spot> = vec![];
    for spot in all.filter_map(|(x, y)| app.spots.under(x, y)) {
        if !found.contains(&spot) {
            found.push(spot);
        }
    }
    found
}

impl Page {
    /// On what was drawn last
    fn click(&mut self, w: &World, app: &mut App, (x, y): (i32, i32)) {
        let word = format!("ok@{x},{y},{}", app.spots.page());
        self.tap(w, app, &word);
    }

    /// The browser says it again and again
    fn right_click(&mut self, w: &World, app: &mut App, (x, y): (i32, i32)) {
        let word = format!("ok@{x},{y},{}", app.spots.page());
        for _ in 0..5 {
            self.says(w, app, &word);
            rounds(app, 9);
        }
        self.says(w, app, "");
        rounds(app, 3);
    }
}

fn clicks(w: &World) {
    let start = || {
        let (mut app, page) = (shown(w, Air::Nothing), Page { n: 0 });
        app.focus = Focus { line: Line::Receiver, at: 0, ..Focus::default() };
        let all = seen(&mut app);
        let tile = *all.iter().find(|s| s.line == Line::Receiver as u8 && s.at == 1).unwrap();
        (app, page, tile)
    };
    // the tile that is pointed at, not the one that was in focus: as its own button does
    let (mut app, mut page, tile) = start();
    page.click(w, &mut app, center(&tile));
    let by_mouse = (app.place, app.at, app.receive.wanted.clone());
    let (mut app, mut page, _) = start();
    app.focus.at = 1;
    page.tap(w, &mut app, "ok");
    assert_eq!(by_mouse, (app.place, app.at, app.receive.wanted.clone()));
    assert!(app.place != Place::Home || app.is_busy());
    // held: the menu of that tile
    let (mut app, mut page, tile) = start();
    page.right_click(w, &mut app, center(&tile));
    assert_eq!((app.place, app.focus.at), (Place::Tile, 1), "{}", app.notice);
    // nothing lies there
    let (mut app, mut page, tile) = start();
    let empty = (0..HEIGHT).map(|y| (1, y)).find(|(x, y)| app.spots.under(*x, *y).is_none()).unwrap();
    page.click(w, &mut app, empty);
    page.right_click(w, &mut app, empty);
    assert_eq!((app.place, app.focus.at, app.is_busy()), (Place::Home, 0, false));
    // another page has come since
    let old = format!("ok@{},{},{}", center(&tile).0, center(&tile).1, app.spots.page());
    app.open_settings();
    app.draw();
    let was = (app.place, app.sel, app.rail);
    assert!(page.says(w, &mut app, &old).contains(r#""late":true"#));
    page.tap(w, &mut app, &old);
    assert_eq!((app.place, app.sel, app.rail), was);
    let now = format!("ok@1,1,{}", app.spots.page());
    assert!(!page.says(w, &mut app, &now).contains("late"));
    page.tap(w, &mut app, "");
    // a service's page has a file for the service, and none takes the other's
    fs::create_dir_all(app.places.root.join("run/home")).unwrap();
    app.core.now.list = vec![Service { id: "airplaytv".into(), ..Service::default() }];
    (app.place, app.at) = (Place::Service, 0);
    app.draw();
    app.open_page_step();
    let file = |name: &str| fs::read_to_string(app.places.root.join("run/home").join(name)).unwrap();
    assert_eq!(file("page"), "airplaytv\n");
    assert_eq!(file("shown"), app.spots.page().to_string());
    app.open_settings();
    app.draw();
    // the next one counts again
    let section = *seen(&mut app).iter().find(|s| s.line == SECTIONS && s.at == 1).unwrap();
    page.click(w, &mut app, center(&section));
    assert_eq!((app.place, app.rail), (Place::Receivers, false), "in the section that was clicked");
    // the browser is gone while the mouse is down
    let (mut app, mut page, tile) = start();
    let (x, y) = center(&tile);
    let word = format!("ok@{x},{y},{}", app.spots.page());
    page.says(w, &mut app, &word);
    rounds(&mut app, 1);
    assert!(app.pressed.is_some());
    app.now += 750;
    rounds(&mut app, 5);
    assert!(app.pressed.is_none() && app.place == Place::Home && !app.is_busy());
    // a drone has come
    let (mut app, mut page, tile) = start();
    w.air(Air::StateUnknown);
    page.click(w, &mut app, center(&tile));
    assert_eq!((app.place, app.focus.at, app.is_busy()), (Place::Home, 0, false));
}

/// It goes where the mouse is, on each page
fn clicks_on_every_page(w: &World) {
    let mut with_spots = 0;
    for place in PAGES {
        let mut app = shown(w, Air::Nothing);
        put_on(&mut app, place, 0);
        let all = seen(&mut app);
        with_spots += usize::from(!all.is_empty());
        // there the web page has the arrow for its tabs, and Back, when the picture fills the window (os/plugins/airdrop/src/screen.js)
        let is_free = |s: &Spot| s.area.x >= ARROW || s.area.y >= ARROW;
        let is_free_of_back = |s: &Spot| s.area.x + s.area.w <= WIDTH - ARROW || s.area.y + s.area.h <= HEIGHT - ARROW - LAST_LINE;
        assert!(all.iter().all(is_free), "{place:?}: something is below the arrow");
        assert!(all.iter().all(is_free_of_back), "{place:?}: something is below Back");
        for spot in all {
            let mut app = shown(w, Air::Nothing);
            put_on(&mut app, place, 0);
            app.draw();
            let page = app.spots.page();
            let (x, y) = center(&spot);
            let point = Point { x, y, page };
            assert!(!app.point_at(Point { page: page - 1, ..point }));
            let Some(now) = app.spots.under(x, y) else { panic!("{place:?}: {spot:?} is gone") };
            assert!(app.point_at(point), "{place:?} {spot:?}");
            let at = match app.place {
                Place::Home => app.focus.at,
                Place::Bar => app.bar.at,
                Place::Name => app.typing.at,
                _ if spot.line == SECTIONS => {
                    assert!(app.rail);
                    now.at
                }
                _ => usize::try_from(app.sel).unwrap(),
            };
            assert_eq!(at, now.at, "{place:?} {spot:?}");
        }
    }
    assert!(with_spots > 20, "{with_spots}");
}

/// What it is on
fn on(app: &App) -> (Place, usize, usize, usize, i32, bool, bool) {
    (app.place, app.at, app.focus.line as usize, app.focus.at, app.sel, app.rail, app.is_busy())
}

impl Page {
    fn scroll(&mut self, w: &World, app: &mut App, key: &str, page: i64) -> String {
        let said = self.says(w, app, &format!("{key}@1000,500,{page}"));
        app.draw();
        said
    }
}

fn scrolls(w: &World) {
    let start = || {
        let (mut app, page) = (shown(w, Air::Nothing), Page { n: 0 });
        app.open_settings();
        app.section(Place::General, 0);
        app.draw();
        (app, page)
    };
    // from the list of sections into the page, to its end and back, and never around or out of it
    let (mut app, mut page) = start();
    app.rail = true;
    app.draw();
    let first = app.spots.page();
    assert_eq!(page.scroll(w, &mut app, "up", first), "{\"off\":\"\"}");
    assert!(app.rail && app.sel == 0, "it was at the top");
    page.scroll(w, &mut app, "down", first);
    assert_eq!((app.place, app.rail, app.sel), (Place::General, false, 1), "with the first page's number");
    assert!(app.fresh, "Left leads back to the list");
    (0..60).for_each(|_| drop(page.scroll(w, &mut app, "down", first)));
    let end = app.sel;
    assert!(end > 1 && app.place == Place::General);
    page.scroll(w, &mut app, "down", first);
    assert_eq!(app.sel, end);
    (0..60).for_each(|_| drop(page.scroll(w, &mut app, "up", first)));
    assert_eq!((app.place, app.rail, app.sel), (Place::General, false, 0));
    // nothing goes on by itself
    page.scroll(w, &mut app, "down", first);
    rounds(&mut app, 90);
    assert_eq!(app.sel, 1);
    // over the list of sections
    let section = *seen(&mut app).iter().find(|s| s.line == SECTIONS && s.at == 1).unwrap();
    let (x, y) = center(&section);
    page.says(w, &mut app, &format!("down@{x},{y},{first}"));
    assert_eq!((app.place, app.sel), (Place::General, 1));
    // the joystick the other way round: the page still follows the hand
    app.set(app.parts.place(home_pages::parts::HOME).unwrap(), home_pages::up_down::KEY, "Swapped in menus");
    app.parts.list.iter_mut().for_each(|p| p.look_at_settings());
    assert_eq!(app.meant(home_pages::up_down::Where::Menus, Key::Up), Key::Down);
    page.scroll(w, &mut app, "down", first);
    assert_eq!(app.sel, 2);
    app.set(app.parts.place(home_pages::parts::HOME).unwrap(), home_pages::up_down::KEY, "As drawn");
    // another page has come since, and the same one again
    app.section(Place::Receivers, 0);
    app.draw();
    app.spots_step(None);
    let was = on(&app);
    assert!(page.scroll(w, &mut app, "down", first).contains(r#""late":true"#));
    app.section(Place::General, 0);
    app.draw();
    app.spots_step(None);
    assert!(page.scroll(w, &mut app, "down", first).contains("late") && on(&app) != was);
    assert_eq!(app.sel, 0);
    // a tile that is held by the wearer is not let go by it
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    app.draw();
    app.key_down(Key::Ok);
    let was = on(&app);
    assert!(app.pressed.is_some());
    let now = app.spots.page();
    page.scroll(w, &mut app, "down", now);
    app.now += 20;
    let (key, held) = app.with_remote(None, Some(Key::Ok));
    assert!(key.is_none() && held == Some(Key::Ok));
    assert!(app.pressed.is_some() && on(&app) == was);
    // nor is the row moved that the wearer is about to press
    let (mut app, mut page) = start();
    app.rail = false;
    app.with_remote(None, Some(Key::Down));
    let now = app.spots.page();
    page.scroll(w, &mut app, "down", now);
    assert_eq!(app.sel, 0);
    app.now += 800;
    page.scroll(w, &mut app, "down", now);
    assert_eq!(app.sel, 1);
    // what does not scroll leaves the wearer's own presses alone
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
    put_on(&mut app, Place::Power, 0);
    app.draw();
    let now = app.spots.page();
    page.scroll(w, &mut app, "down", now);
    assert!(!app.remote.acts(app.now));
    // a drone has come, at the last moment
    let (mut app, mut page) = start();
    let (now, was) = (app.spots.page(), on(&app));
    page.says(w, &mut app, "");
    w.air(Air::StateUnknown);
    assert!(page.scroll(w, &mut app, "down", now).contains("drone"));
    assert_eq!(on(&app), was);
}

/// It moves along what is there, and does nothing else: no channel, no number, no other recording, no answer
fn scrolls_on_every_page(w: &World) {
    const STILL: [Place; 14] = [
        Place::Live,
        Place::Hold,
        Place::Name,
        Place::Bar,
        Place::Play,
        Place::PlayAsk,
        Place::Crop,
        Place::Stop,
        Place::Ground,
        Place::Sure,
        Place::Power,
        Place::Dji,
        Place::DjiPair,
        Place::Failed,
    ];
    let mut moved = 0;
    for place in PAGES.into_iter().chain([Place::Bar, Place::Live, Place::Hold]) {
        // some go by themselves: as this one that nobody scrolls
        let after = |key: Option<&str>| {
            let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
            put_on(&mut app, place, 0);
            app.draw();
            for _ in 0..9 {
                let now = app.spots.page();
                if let Some(key) = key {
                    page.scroll(w, &mut app, key, now);
                }
                rounds(&mut app, 1);
            }
            let kept = (app.place, app.at, app.is_busy(), app.receive.wanted.clone(), app.typing.at, app.fleet.crafts.len(), app.bar.at);
            (kept, on(&app))
        };
        let (kept, was) = after(None);
        for key in ["down", "up"] {
            let (now, is_on) = after(Some(key));
            assert_eq!(now, kept, "{place:?} {key}");
            assert!(!STILL.contains(&kept.0) || is_on == was, "{place:?} moved");
            moved += usize::from(is_on != was);
        }
    }
    assert!(moved > 10, "{moved}");
}

fn shown(w: &World, a: Air) -> App {
    let mut app = w.calm(a);
    app.go(Place::Home, 0);
    app.screen = Screen::unseen(c"home");
    app
}

fn recordings(w: &World) -> usize {
    fs::read_dir(w.0.join("DCIM/100MEDIA")).unwrap().count()
}

pub(super) fn all(w: &World) {
    presses(w);
    no_drone(w);
    not_the_real_ones(w);
    lost_while_held(w);
    clicks(w);
    clicks_on_every_page(w);
    scrolls(w);
    scrolls_on_every_page(w);
    everywhere(w);
    back::from_the_page(w);
}

fn presses(w: &World) {
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
    let before = app.focus.line;
    assert_eq!(page.says(w, &mut app, "down"), "{\"off\":\"\"}");
    rounds(&mut app, 1);
    assert_ne!(app.focus.line, before, "it does not press");
    page.says(w, &mut app, "");
    page.tap(w, &mut app, "back");
    app.open_settings();
    let was = app.place;
    page.tap(w, &mut app, "back");
    assert_ne!(app.place, was);
    // read only: the web server says that a drone is there
    let was = app.focus.line;
    assert!(ask(w, &mut app, "read\nkeys\n7\n99\ndown").contains("not now"));
    rounds(&mut app, 3);
    assert_eq!(app.focus.line, was);
}

fn no_drone(w: &World) {
    for a in FLIES {
        let (mut app, mut page) = (shown(w, a), Page { n: 0 });
        let was = (app.place, app.focus.line);
        assert!(page.says(w, &mut app, "down").contains("drone"), "{a:?}");
        rounds(&mut app, 3);
        assert_eq!((app.place, app.focus.line), was, "{a:?}: it pressed");
    }
    // it comes between the page's word and the press
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
    let was = app.focus.line;
    page.says(w, &mut app, "down");
    w.air(Air::StateUnknown);
    rounds(&mut app, 3);
    assert_eq!(app.focus.line, was, "a drone was linked before the press counted");
}

/// What is asked for in front of the goggles is not granted to the page, and is granted to the real buttons
fn not_the_real_ones(w: &World) {
    let forbidden = || {
        vec![
            Wish::Power(Do::Restart),
            Wish::Power(Do::Off),
            Wish::PowerYes(Do::Rescue),
            Wish::Clear(true),
            Wish::DjiLegacy,
            Wish::Pair,
            Wish::PlayOn,
            Wish::Make,
            Wish::Start(Craft::default()),
            Wish::Press(0, 0),
            Wish::Program(0, 0),
            Wish::Ask { what: "press", a: "format".into(), b: String::new() },
        ]
    };
    for wish in forbidden() {
        let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
        page.says(w, &mut app, "up");
        rounds(&mut app, 1);
        let was = (app.place, app.is_busy());
        assert!(!app.remote_may(&wish), "{wish:?}");
        app.grant(wish.clone());
        assert_eq!((app.place, app.is_busy(), &*app.notice), (was.0, was.1, "On goggles only"), "{wish:?}");
        app.with_remote(Some(Key::Down), None);
        assert!(app.remote_may(&wish), "{wish:?}: a real button was pressed");
    }
}

/// A tile that is held does not open when the page is gone
fn lost_while_held(w: &World) {
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    page.says(w, &mut app, "ok");
    rounds(&mut app, 1);
    assert!(app.pressed.is_some(), "{:?}", app.place);
    app.now += 750; // before it counts as held for long
    rounds(&mut app, 5);
    assert!(app.pressed.is_none() && app.place == Place::Home && !app.is_busy(), "{:?}", app.place);
    // nor by a real button
    app.focus = Focus { line: Line::Receiver, at: 0, ..Focus::default() };
    page.says(w, &mut app, "ok");
    rounds(&mut app, 1);
    assert!(app.pressed.is_none(), "it was held all the time");
    page.says(w, &mut app, "");
    page.says(w, &mut app, "ok");
    rounds(&mut app, 1);
    assert!(app.pressed.is_some());
    let (key, _) = app.with_remote(Some(Key::Down), None);
    app.key_down(key.unwrap());
    later(&mut app, 200);
    assert!(app.pressed.is_none() && app.place == Place::Home && !app.is_running(), "{:?}", app.place);
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    page.says(w, &mut app, "");
    // said in time it opens
    page.tap(w, &mut app, "ok");
    assert!(app.place != Place::Home || app.is_busy(), "{}", app.notice);
}

/// Anything, from every page
fn everywhere(w: &World) {
    const KEYS: [&str; 9] = ["up", "down", "down", "left", "right", "ok", "ok", "ok", "back"];
    let (files, mut dice) = (recordings(w), Dice(number("WALK_SEED", 3)));
    for place in PAGES {
        for at in 0..2 {
            let (mut app, mut page) = (shown(w, Air::Nothing), Page { n: 0 });
            put_on(&mut app, place, at);
            let (crafts, cleared) = (app.fleet.crafts.len(), app.recordings.favourites.clears());
            for _ in 0..60 {
                app.program = None;
                if app.screen.is_none() {
                    app.screen = Screen::unseen(c"home");
                }
                if dice.below(2) == 0 {
                    app.draw();
                    let mut spot = || (dice.below(WIDTH as usize) as i32, dice.below(HEIGHT as usize) as i32);
                    let mut to = spot();
                    // most of them on something
                    for _ in 0..9 {
                        to = if app.spots.under(to.0, to.1).is_some() { to } else { spot() };
                    }
                    if dice.below(4) == 0 {
                        page.right_click(w, &mut app, to);
                    } else {
                        page.click(w, &mut app, to);
                    }
                } else {
                    page.tap(w, &mut app, KEYS[dice.below(KEYS.len())]);
                }
                assert!(app.program.is_none(), "{place:?}: another program was given the screen");
                assert!(app.place != Place::Sure || place == Place::Sure, "{place:?}: Power was asked for");
                assert!(app.fleet.crafts.len() >= crafts, "{place:?}: a drone is gone from the list");
                assert_eq!(app.recordings.favourites.clears(), cleared, "{place:?}");
                assert_eq!(recordings(w), files, "{place:?}: one is deleted");
                assert!(app.receive.running.source != Source::Dji || !app.is_running(), "{place:?}: DJI's radio was asked for");
            }
        }
    }
}
