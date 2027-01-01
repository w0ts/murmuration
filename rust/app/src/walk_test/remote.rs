//! The buttons from the web page, over the socket. They do on every page what the goggles' own do. A guest's do nothing at all with a
//! drone about; those of who is logged in always.

use std::io::Read;
use std::os::unix::net::UnixListener;

use home_pages::field::{Field, Kind};
use home_pages::fleet::parse;
use home_pages::remote::Point;
use home_pages::services::ServiceRow;
use home_pages::spots::{Spot, SECTIONS, SETTING};
use home_ui::{HEIGHT, WIDTH};

use super::web::ask;
use super::*;

#[path = "remote_asks.rs"]
mod asks;

/// 46 of the 375 points that the smallest phone is high, in our own
const ARROW: i32 = 46 * HEIGHT / 375;
/// So long after the wearer's button the page's count again
const WEARER: i64 = 800;

#[derive(Default)]
pub(super) struct Page {
    pub(super) n: u64,
    /// In a trusted network, without the login
    pub(super) is_guest: bool,
}

impl Page {
    pub(super) fn says(&mut self, w: &World, app: &mut App, held: &str) -> String {
        self.n += 1;
        let may = if self.is_guest { "change" } else { "sure" };
        ask(w, app, &format!("{may}\nkeys\n7\n{}\n{held}", self.n))
    }

    /// With the page that is in its picture, as the browser says it
    pub(super) fn tap(&mut self, w: &World, app: &mut App, key: &str) {
        app.spots_step(None);
        let is_bare = !key.is_empty() && !key.contains(['#', '@']);
        let word = if is_bare { format!("{key}#{}", app.spots.page()) } else { key.into() };
        self.tap_bare(w, app, &word);
    }

    /// Exactly this
    fn tap_bare(&mut self, w: &World, app: &mut App, word: &str) {
        self.says(w, app, word);
        self.says(w, app, "");
        rounds(app, 3);
    }
}

/// As run.rs does it while Home is on the screen
pub(super) fn rounds(app: &mut App, n: usize) {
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

pub(super) fn center(s: &Spot) -> (i32, i32) {
    (s.area.x + s.area.w / 2, s.area.y + s.area.h / 2)
}

/// What can be pointed at, as the goggles' screen has it
pub(super) fn seen(app: &mut App) -> Vec<Spot> {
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
    pub(super) fn click(&mut self, w: &World, app: &mut App, (x, y): (i32, i32)) {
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
        let (mut app, page) = (shown(w, Air::Nothing), Page::default());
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
    // letting go has overtaken the click: that comes with it, and once. Its own word is no other page's afterwards
    let (mut app, _, tile) = start();
    let ((x, y), number) = (center(&tile), app.spots.page());
    let click = format!("ok@{x},{y},{number}");
    assert!(!ask(w, &mut app, &format!("change\nkeys\n7\n2\n\n1 {click}")).contains("late"));
    rounds(&mut app, 3);
    assert_eq!(by_mouse, (app.place, app.at, app.receive.wanted.clone()));
    app.draw();
    assert!(!ask(w, &mut app, &format!("change\nkeys\n7\n1\n{click}")).contains("late"));
    let other = format!("ok@{x},{y},{}", number + 9999);
    assert!(ask(w, &mut app, &format!("change\nkeys\n7\n4\n\n3 {other}")).contains(r#""late":true"#));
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
    app.enter(Place::Service, 0);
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
    // a drone has come, and it is a guest
    let (mut app, mut page, tile) = start();
    page.is_guest = true;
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
        // there the web page has the arrow for its tabs when the picture fills the window (os/plugins/airdrop/src/screen.js)
        let is_free = |s: &Spot| s.area.x >= ARROW || s.area.y >= ARROW;
        assert!(all.iter().all(is_free), "{place:?}: something is below the arrow");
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
                _ if spot.line == SETTING => {
                    assert_eq!(app.sel, home_pages::gallery::SETTING);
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
        let (mut app, page) = (shown(w, Air::Nothing), Page::default());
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
    assert!(is_free(&page.scroll(w, &mut app, "up", first)));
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
    page.scroll(w, &mut app, "down", first);
    assert_eq!(app.sel, 2);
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
    let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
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
    let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
    put_on(&mut app, Place::Failed, 0);
    app.draw();
    let now = app.spots.page();
    page.scroll(w, &mut app, "down", now);
    assert!(!app.remote.acts(app.now));
    // a drone has come, at the last moment, and it is a guest
    let (mut app, mut page) = start();
    page.is_guest = true;
    let (now, was) = (app.spots.page(), on(&app));
    page.says(w, &mut app, "");
    w.air(Air::StateUnknown);
    assert!(page.scroll(w, &mut app, "down", now).contains("drone"));
    assert_eq!(on(&app), was);
}

/// It moves along what is there, and does nothing else: no channel, no number, no other recording, no answer
fn scrolls_on_every_page(w: &World) {
    const STILL: [Place; 9] = [Place::Live, Place::Hold, Place::Name, Place::Bar, Place::Play, Place::PlayAsk, Place::Stop, Place::Ground, Place::Failed];
    // the wearer's next press is the answer there
    const ASKS: [Place; 6] = [Place::Delete, Place::ClipDelete, Place::Sure, Place::RadioDelete, Place::RadioKey, Place::VtxAsk];
    let mut moved = 0;
    for place in PAGES.into_iter().chain([Place::Bar, Place::Live, Place::Hold]) {
        // some go by themselves: as this one that nobody scrolls
        let after = |key: Option<&str>| {
            let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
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
            let is_still = STILL.contains(&kept.0) || ASKS.contains(&kept.0);
            assert!(!is_still || is_on == was, "{place:?} moved: from {was:?} to {is_on:?}");
            moved += usize::from(is_on != was);
        }
    }
    assert!(moved > 10, "{moved}");
    no_answer_of_the_firewall(w);
}

/// Its question has no "Cancel", and stands on a service's page: the wearer's highlight stays on the answer that it is on
fn no_answer_of_the_firewall(w: &World) {
    let row = |id: &str, label: &str| ServiceRow { id: id.into(), label: label.into(), ..ServiceRow::default() };
    for (asks, is_still) in [("ask.7", true), ("place.7", false)] {
        let rows = ["allow", "once", "block"].map(|a| row(&format!("{asks}.{a}"), a)).into();
        let firewall = Service { id: "firewall".into(), name: "Firewall".into(), phase: Phase::On, rows, ..Service::default() };
        let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
        app.core.now.list = vec![firewall];
        app.enter(Place::Service, 0);
        app.draw();
        let was = on(&app);
        for key in ["down", "down", "up"] {
            let now = app.spots.page();
            page.scroll(w, &mut app, key, now);
            rounds(&mut app, 1);
        }
        assert_eq!(on(&app) == was, is_still, "{asks}");
    }
}

pub(super) fn shown(w: &World, a: Air) -> App {
    let mut app = w.calm(a);
    app.go(Place::Home, 0);
    app.screen = Screen::unseen(c"home");
    app
}

pub(super) fn all(w: &World) {
    presses(w);
    no_drone(w);
    answers(w);
    the_login(w);
    the_region(w);
    right_after_the_wearer(w);
    asks::the_page_that_was_meant(w);
    asks::a_question_that_was_seen(w);
    asks::a_question_that_has_gone(w);
    asks::the_page_and_the_time(w);
    asks::refused_once(w);
    asks::on_its_way(w);
    asks::all_or_nothing(w);
    asks::nothing_after_one_that_missed(w);
    services(w);
    lost_while_held(w);
    starts_with_a_scan(w);
    clicks(w);
    clicks_on_every_page(w);
    scrolls(w);
    scrolls_on_every_page(w);
    everywhere(w);
    nowhere_with_a_drone(w);
    whatever_flies(w);
    each_with_its_own_right(w);
    a_guest_beside_who_is_known(w);
    back::from_the_page(w);
}

/// Nothing is wrong, and it is not late
pub(super) fn is_free(answer: &str) -> bool {
    answer.contains("\"off\":\"\"") && !answer.contains("late")
}

fn presses(w: &World) {
    let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
    let before = app.focus.line;
    assert!(is_free(&page.says(w, &mut app, "down")));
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
        let (mut app, mut page) = (shown(w, a), Page { is_guest: true, ..Page::default() });
        let was = (app.place, app.focus.line);
        assert!(page.says(w, &mut app, "down").contains("drone"), "{a:?}");
        rounds(&mut app, 3);
        assert_eq!((app.place, app.focus.line), was, "{a:?}: it pressed");
    }
    // it comes between the page's word and the press
    let (mut app, mut page) = (shown(w, Air::Nothing), Page { is_guest: true, ..Page::default() });
    let was = app.focus.line;
    page.says(w, &mut app, "down");
    w.air(Air::StateUnknown);
    rounds(&mut app, 3);
    assert_eq!(app.focus.line, was, "a drone was linked before the press counted");
}

/// Who is logged in, or on the cable: every press counts, whatever flies
fn whatever_flies(w: &World) {
    for a in FLIES {
        let (mut app, mut page) = (shown(w, a), Page::default());
        let was = app.focus.line;
        assert!(is_free(&page.says(w, &mut app, "down")), "{a:?}");
        rounds(&mut app, 3);
        assert_ne!(app.focus.line, was, "{a:?}: it does not press");
        // and it comes between the word and the press
        w.air(Air::Nothing);
        let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
        page.says(w, &mut app, "down");
        w.air(a);
        rounds(&mut app, 3);
        assert_ne!(app.focus.line, was, "{a:?}: it came meanwhile");
        w.air(Air::Nothing);
    }
}

/// A word of one of two browsers: "sure" is who is logged in
fn word(w: &World, app: &mut App, may: &str, n: u64, held: &str) -> String {
    ask(w, app, &format!("{may}\nkeys\n{}\n{n}\n{held}", if may == "sure" { 7 } else { 8 }))
}

/// Two browsers press in turn, in every order. What happens is done with the right of who has pressed it, also when the other one speaks
/// between the press and its round, or says an old word again
fn each_with_its_own_right(w: &World) {
    const GUEST: &str = "change\nguest";
    for order in 0..64_u32 {
        let mut app = shown(w, Air::Nothing);
        let (mut n, mut last) = ([0, 0], None);
        for turn in 0..6 {
            let is_known = order >> turn & 1 == 1;
            let (may, other) = if is_known { ("sure", GUEST) } else { (GUEST, "sure") };
            let key = if turn % 2 == 0 { "down" } else { "up" };
            n[usize::from(is_known)] += 1;
            word(w, &mut app, may, n[usize::from(is_known)], key);
            let old = n[usize::from(!is_known)];
            if old > 0 {
                word(w, &mut app, other, old, "down");
            }
            word(w, &mut app, other, old + 100, "");
            assert!(app.remote.is_due(), "{order:b} {turn}: the other one only looks");
            rounds(&mut app, 1);
            assert_eq!((app.is_of_the_known(), app.is_of_a_guest()), (is_known, !is_known), "{order:b} {turn}, after {last:?}");
            last = Some(is_known);
            // a request for a page goes by its own right
            (app.web.is_asked, app.web.is_guest) = (true, is_known);
            assert_eq!(app.is_of_the_known(), !is_known);
            (app.web.is_asked, app.web.is_guest) = (false, false);
        }
    }
}

/// With a drone about a guest gets nothing, also right after who is logged in has pressed, or while that one holds a button. And he takes
/// nothing away
fn a_guest_beside_who_is_known(w: &World) {
    for a in FLIES {
        for may in ["read\nguest", "change\nguest"] {
            let mut app = shown(w, a);
            word(w, &mut app, "sure", 1, "down");
            word(w, &mut app, may, 1, "");
            rounds(&mut app, 1);
            assert_eq!(app.remote.down(), Some(Key::Down), "{a:?} {may}: who only looks ends no press");
            word(w, &mut app, "sure", 2, "");
            rounds(&mut app, 2);
            let was = (app.place, app.focus.line, app.focus.at);
            for (n, key) in (2..).zip(["down", "", "right", "", "ok", "", "back", ""]) {
                assert!(!is_free(&word(w, &mut app, may, n, key)), "{a:?} {may} {key}");
                // the other browser says its last word again
                word(w, &mut app, "sure", 2, "");
                rounds(&mut app, 2);
                assert_eq!((app.place, app.focus.line, app.focus.at), was, "{a:?} {may} {key}");
            }
            word(w, &mut app, "sure", 3, "up");
            rounds(&mut app, 2);
            assert_ne!(app.focus.line, was.1, "{a:?} {may}: who is logged in goes on");
        }
        w.air(Air::Nothing);
    }
}

/// As the hand on the goggles does it
pub(super) fn by_hand(app: &mut App, key: Key) {
    let mut key = Some(key);
    for held in [key, None, None] {
        app.now += 20;
        let (key, held) = app.with_remote(key.take(), held);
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

fn on_page(w: &World, place: Place, at: usize) -> App {
    let mut app = shown(w, Air::Nothing);
    put_on(&mut app, place, at);
    // on the page's rows, not on the list of sections
    (app.craft, app.rail) = (Some(at), false);
    app.draw();
    app
}

/// What only a real button could do before
fn answers(w: &World) {
    // Power, and its question
    let (mut app, mut page) = (on_page(w, Place::Power, 0), Page::default());
    page.tap(w, &mut app, "ok");
    assert_eq!((app.place, app.at), (Place::Sure, Do::Restart as usize), "{}", app.notice);
    page.tap(w, &mut app, "down");
    page.tap(w, &mut app, "ok");
    assert_eq!((app.place, &*app.notice), (Place::Home, "Restart failed"), "nobody restarts the made-up goggles");
    // armed since: not even then
    let (mut app, mut page) = (on_page(w, Place::Power, 0), Page::default());
    page.tap(w, &mut app, "ok");
    w.air(Air::Armed);
    page.tap(w, &mut app, "down");
    page.tap(w, &mut app, "ok");
    assert!(app.place == Place::Live && !app.notice.contains("Restart"), "its picture comes: {:?} {}", app.place, app.notice);
    // a drone goes from the list, after its question
    let (mut app, mut page) = (on_page(w, Place::Delete, 1), Page::default());
    let n = app.fleet.crafts.len();
    page.tap(w, &mut app, "down");
    assert_eq!(app.fleet.crafts.len(), n);
    page.tap(w, &mut app, "ok");
    assert_eq!((app.place, app.fleet.crafts.len()), (Place::Home, n - 1), "{}", app.notice);
}

/// The login is changed by who has it, or holds the goggles
fn the_login(w: &World) {
    let wish = |typed| Wish::Type { title: "Made up".into(), text: String::new(), key: "password".into(), most: 63, typed };
    for typed in [Typed::Password, Typed::User] {
        let (mut app, mut page) = (on_page(w, Place::System, 0), Page::default());
        app.grant(wish(typed));
        let was = app.typing.at;
        page.tap(w, &mut app, "down");
        page.tap(w, &mut app, "ok");
        assert!(app.typing.at != was && app.typing.text.len() == 1, "{}", app.notice);
        // a guest does not type into what the wearer has opened, but may leave it
        let (mut app, mut page) = (on_page(w, Place::System, 0), Page { is_guest: true, ..Page::default() });
        app.grant(wish(typed));
        let was = app.typing.clone();
        for key in ["down", "ok", "right", "ok"] {
            page.tap(w, &mut app, key);
            assert_eq!((app.place, &app.typing.text, app.typing.at, app.typing.why), (Place::Name, &was.text, was.at, "Log in to change"));
        }
        // nor does the mouse move what the wearer types with
        app.draw();
        let other = seen(&mut app).into_iter().find(|s| s.at != was.at).unwrap();
        page.click(w, &mut app, center(&other));
        assert_eq!((app.typing.at, &app.typing.text, app.typing.why), (was.at, &was.text, "Log in to change"));
        by_hand(&mut app, Key::Ok);
        assert_eq!((app.typing.text.len(), app.typing.why), (1, ""), "the wearer types");
        page.tap(w, &mut app, "back");
        app.now += 1000;
        page.tap(w, &mut app, "back");
        assert_eq!(app.place, Place::System);
        // nor does it open one
        for (is_guest, place, said) in [(true, Place::System, "Log in to change"), (false, Place::Name, "")] {
            let (mut app, mut page) = (on_page(w, Place::System, 0), Page { is_guest, ..Page::default() });
            page.tap(w, &mut app, "right");
            app.grant(wish(typed));
            assert_eq!((app.place, &*app.notice), (place, said));
        }
    }
}

/// The warning is open on the goggles, and who has logged in sees it in the picture. A guest of a trusted network chooses no region
fn the_region(w: &World) {
    let start = |is_guest, place, at| (on_page(w, place, at), Page { is_guest, ..Page::default() });
    let file = tg::path(home_pages::region::CHOSEN);
    for is_guest in [true, false] {
        let (mut app, mut page) = start(is_guest, Place::RegionAsk, 1);
        page.tap(w, &mut app, "down");
        page.tap(w, &mut app, "ok");
        assert_eq!((file.exists(), app.notice == "Log in to change"), (!is_guest, is_guest), "{}", app.notice);
    }
    // back to DJI's, neither
    for is_guest in [true, false] {
        let (mut app, mut page) = start(is_guest, Place::Region, 0);
        page.tap(w, &mut app, "ok");
        assert_eq!((file.exists(), app.notice == "Log in to change"), (is_guest, is_guest), "{}", app.notice);
    }
}

/// The page's press was meant for what was there before the wearer's
fn right_after_the_wearer(w: &World) {
    let (mut app, mut page) = (on_page(w, Place::Clip, 0), Page::default());
    app.enter(Place::ClipDelete, 0);
    app.draw();
    let n = app.recordings.clips.list.len();
    by_hand(&mut app, Key::Down);
    let was = on(&app);
    page.tap(w, &mut app, "ok");
    page.tap(w, &mut app, "back");
    assert_eq!((on(&app), app.recordings.clips.list.len()), (was, n), "{}", app.notice);
    // held on until long after, it is still that press
    page.says(w, &mut app, "back");
    for _ in 0..60 {
        page.says(w, &mut app, "back");
        rounds(&mut app, 1);
    }
    assert_eq!(on(&app), was);
    page.says(w, &mut app, "");
    page.tap(w, &mut app, "back");
    assert_eq!(app.place, Place::Clip);
}

/// Auto-start of ELRS Backpack: free to who is logged in
fn services(w: &World) {
    let core = UnixListener::bind(w.0.join("run/no-core")).unwrap();
    let mut app = shown(w, Air::Nothing);
    later(&mut app, 1500);
    let (mut line, _) = core.accept().unwrap();
    line.set_nonblocking(true).unwrap();
    let mut asked = || {
        let mut bytes = [0; 4096];
        let n = line.read(&mut bytes).unwrap_or(0);
        String::from_utf8_lossy(&bytes[..n]).lines().filter_map(|l| Some(l.split_once('\t')?.1.to_owned())).collect::<Vec<_>>()
    };
    let service = |id: &str| Service { id: id.into(), name: id.into(), phase: Phase::On, power_on: Some(true), ..Service::default() };
    let all: Vec<_> = ["backpack", "betaflight", "network", "airdrop"].map(service).into();
    let open = |app: &mut App, at: usize| {
        app.core.now.list.clone_from(&all);
        // the way back is only so long
        app.go(Place::Home, 0);
        app.open_settings();
        app.enter(Place::Service, at);
        app.draw();
    };
    asked();
    let mut page = Page::default();
    open(&mut app, 0);
    page.tap(w, &mut app, "down");
    page.tap(w, &mut app, "right");
    assert_eq!(asked(), ["power_on\tbackpack\t0"], "{}", app.notice);
    open(&mut app, 1);
    page.tap(w, &mut app, "ok");
    assert_eq!(asked(), ["off\tbetaflight"], "{}", app.notice);
    // what cuts the page off itself: once more
    for (at, name) in [(2, "network"), (3, "airdrop")] {
        open(&mut app, at);
        page.tap(w, &mut app, "ok");
        assert_eq!((asked(), &*app.notice), (vec![], "Connection may close. Press again"), "{name}");
        page.tap(w, &mut app, "ok");
        assert_eq!(asked(), [format!("off\t{name}")], "{}", app.notice);
        // much later it is asked again, and another row's answer does not count
        open(&mut app, at);
        page.tap(w, &mut app, "ok");
        later(&mut app, 6000);
        page.tap(w, &mut app, "ok");
        assert_eq!(asked(), Vec::<String>::new(), "{name}: that was long ago");
        // the wearer's own button is not asked
        app.now += 6000;
        open(&mut app, at);
        by_hand(&mut app, Key::Ok);
        assert_eq!(asked(), [format!("off\t{name}")], "{}", app.notice);
        app.now += 1000;
    }
    // held, it is one press, however often it repeats
    let mut speed = service("network");
    speed.fields = vec![Field { kind: Kind::Number, live: true, step: 1, max: 90, key: "speed".into(), value: "40".into(), ..Field::default() }];
    app.now += 6000;
    open(&mut app, 2);
    app.core.now.list[2] = speed;
    app.draw();
    page.tap(w, &mut app, "down");
    page.tap(w, &mut app, "down");
    // it is told when a button is let go
    app.lets_go[0].pressed(Key::Up);
    app.lets_go[0].look(None);
    app.draw();
    for n in 0..30 {
        page.says(w, &mut app, "right");
        rounds(&mut app, 5);
        assert_eq!(asked(), Vec::<String>::new(), "{n}: {}", app.notice);
    }
    page.says(w, &mut app, "");
    rounds(&mut app, 1);
    for n in 0..30 {
        page.says(w, &mut app, "right");
        rounds(&mut app, 5);
        if n == 0 {
            assert_eq!(asked(), ["set\tnetwork\tspeed\t41"], "{}", app.notice);
        }
    }
    assert!(asked().len() > 1, "then it goes on");
    page.says(w, &mut app, "");
    // what is typed for it, too
    for (typed, key, said) in [
        (Typed::Service, "psk_2", "set\tnetwork\tpsk_2\tmade up"),
        (Typed::Goggles, "name", "set\tnetwork\tname\tmade up"),
        (Typed::User, "user", "set\tgoggles\tuser\tmade up"),
    ] {
        app.now += 6000;
        open(&mut app, 2);
        app.grant(Wish::Type { title: "Made up".into(), text: "made up".into(), key: key.into(), most: 63, typed });
        app.typing.at = 43;
        page.says(w, &mut app, "ok");
        rounds(&mut app, 30);
        assert_eq!((app.place, app.typing.why, asked()), (Place::Name, "Connection may close. Press again", vec![]), "{key}");
        page.says(w, &mut app, "");
        page.tap(w, &mut app, "ok");
        assert_eq!((app.place, asked()), (Place::Service, vec![said.to_owned()]), "{key}: {}", app.notice);
    }
    drop((core, line, app));
    w.away("run/no-core");
}

/// A tile that is held does not open when the page is gone
fn lost_while_held(w: &World) {
    let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    page.says(w, &mut app, "ok");
    rounds(&mut app, 1);
    assert!(app.pressed.is_some(), "{:?}", app.place);
    app.now += 750; // before it counts as held for long
    rounds(&mut app, 5);
    assert!(app.pressed.is_none() && app.place == Place::Home && !app.is_busy(), "{:?}", app.place);
    // nor when the login ends: the web server says so at once, without a number (os/plugins/airdrop/src/serve.rs)
    page.says(w, &mut app, "");
    page.says(w, &mut app, "ok");
    rounds(&mut app, 1);
    assert!(app.pressed.is_some());
    ask(w, &mut app, "read\nkeys\n7\n0\n");
    rounds(&mut app, 1);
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
    later(&mut app, 800);
    assert!(app.pressed.is_none() && app.place == Place::Home && !app.is_running(), "{:?}", app.place);
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    page.says(w, &mut app, "");
    // said in time it opens
    page.tap(w, &mut app, "ok");
    assert!(app.place != Place::Home || app.is_busy(), "{}", app.notice);
}

/// Where a press has led, and what it has changed
fn state(w: &World, app: &App) -> impl PartialEq + std::fmt::Debug {
    let what = |(name, (mut text, n, _)): (PathBuf, (Vec<u8>, u64, SystemTime))| {
        // below the region are the file's own number and the time
        if name.ends_with("fpvos/region") {
            text.truncate(text.iter().position(|b| *b == b'\n').unwrap_or(0));
            return (name, text, 0);
        }
        (name, text, n)
    };
    let files: Vec<_> = draws::kept(w).into_iter().filter(|(name, _)| !name.starts_with(w.0.join("run"))).map(what).collect();
    let typed = (app.typing.at, app.typing.text.clone());
    let kept = (app.fleet.text(), app.craft, app.receive.wanted.clone(), app.recordings.favourites.clears(), app.recordings.clips.list.len());
    ((app.place, app.at, app.sel, app.rail, app.notice.clone()), typed, kept, (app.is_busy(), app.program.is_some(), app.quit), files)
}

/// "Start on: Scan": the tile and Back do from the page what they do on the goggles
fn starts_with_a_scan(w: &World) {
    let (mut app, mut page) = (shown(w, Air::Nothing), Page::default());
    app.fleet = parse("receiver=analog|E2|used\nstart.analog=scan\n");
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    page.tap(w, &mut app, "ok");
    rounds(&mut app, 15);
    assert!(app.place == Place::Channel && w.want().contains("channel=scan\n"), "{:?} {} {}", app.place, app.notice, w.want());
    page.tap(w, &mut app, "back");
    rounds(&mut app, 15);
    assert!(app.place == Place::Starting && w.want().contains("channel=E2\n"), "{:?} {}", app.place, w.want());
}

/// From every page: these presses, by the page and by hand, do the same
fn everywhere(w: &World) {
    const KEYS: [(&str, Key); 9] = [
        ("up", Key::Up),
        ("down", Key::Down),
        ("down", Key::Down),
        ("left", Key::Left),
        ("right", Key::Right),
        ("ok", Key::Ok),
        ("ok", Key::Ok),
        ("ok", Key::Ok),
        ("back", Key::Back),
    ];
    let (before, mut dice) = (draws::kept(w), Dice(number("WALK_SEED", 3)));
    let mut changed = 0;
    for place in PAGES {
        for at in 0..2 {
            let keys: Vec<_> = (0..12).map(|_| KEYS[dice.below(KEYS.len())]).collect();
            let after = |presses: &mut dyn FnMut(&mut App, (&str, Key))| {
                let mut app = on_page(w, place, at);
                for key in &keys {
                    presses(&mut app, *key);
                    // what has the screen now has the buttons, too
                    if app.screen.is_none() || app.program.is_some() {
                        break;
                    }
                }
                let end = state(w, &app);
                drop(app);
                draws::put_back(w, &before);
                end
            };
            let mut page = Page::default();
            let afar = after(&mut |app, (name, _)| page.tap(w, app, name));
            let by_hand = after(&mut |app, (_, key)| by_hand(app, key));
            let is_same = afar == by_hand;
            assert!(is_same, "{place:?} {at} {keys:?}:\n{:.900}\nby hand:\n{:.900}", format!("{afar:?}"), format!("{by_hand:?}"));
            changed += usize::from(afar != after(&mut |_, _| {}));
        }
    }
    assert!(changed > 60, "{changed}");
}

/// The same with a drone about, by a guest: nothing
fn nowhere_with_a_drone(w: &World) {
    for a in FLIES {
        for place in PAGES {
            let start = || {
                let mut app = shown(w, a);
                put_on(&mut app, place, 1);
                app
            };
            let (mut app, mut page) = (start(), Page { is_guest: true, ..Page::default() });
            let was = on(&app);
            assert!(page.says(w, &mut app, "ok").contains("drone"), "{a:?} {place:?}");
            assert_eq!(on(&app), was);
            // not one that was heard before, either
            app.remote.hear(home_pages::remote::Said { who: 8, n: 1, held: Some(Key::Ok), point: None, page: None, at: None, known: false }, app.now);
            app.now += 20;
            assert_eq!(app.with_remote(None, None), (None, None), "{a:?} {place:?}");
        }
    }
}
