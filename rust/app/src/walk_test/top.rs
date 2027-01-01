//! Up at the upper edge of Home and its pages: the panel with the goggles' own tiles, and those tiles over a receiver.

use std::io::Read;
use std::os::unix::net::UnixListener;

use home_pages::bar::Kind as Panel;
use home_pages::keyboard::Typing;
use home_pages::services::{ServiceRow, SHARE};

use super::remote::{by_hand, rounds, shown, Page};
use super::*;

const WISH: &str = "run/radio/dji_wish";
const HAS: &str = "run/radio/dji_has";
/// Longer than any button repeats itself
const LATER: i64 = 1500;

pub fn all(w: &World) {
    only_from_the_edge(w);
    only_a_new_push(w);
    back_to_the_same_page(w);
    never_there(w);
    djis_part_answers(w);
    sharing(w);
    a_guest_changes_nothing(w);
    over_a_receiver(w);
    w.away(WISH);
    w.away(HAS);
}

/// DJI's part, as far as Home sees it: it has looked at the last wish, and this is what it says now
fn says(w: &World, values: &str) {
    let seq = wish(w).lines().find_map(|l| l.strip_prefix("seq=").map(str::to_owned)).unwrap_or("0".into());
    w.put(HAS, &format!("boot={BOOT}\nseq={seq}\n{values}"));
}

fn wish(w: &World) -> String {
    fs::read_to_string(w.0.join(WISH)).unwrap_or_default()
}

/// What it is about, without its number and time
fn asks(w: &World) -> String {
    wish(w).lines().last().unwrap_or_default().into()
}

fn is_open(app: &App) -> bool {
    app.top.panel.is_some()
}

fn push(app: &mut App, key: Key) {
    app.now += LATER;
    by_hand(app, key);
}

fn on(w: &World, place: Place) -> App {
    let mut app = shown(w, Air::Nothing);
    put_on(&mut app, place, 0);
    app
}

fn only_from_the_edge(w: &World) {
    let mut app = shown(w, Air::Nothing);
    app.focus = Focus { line: Line::Craft, ..Focus::default() };
    for n in 0.. {
        let was = app.focus.line;
        push(&mut app, Key::Up);
        assert_eq!(is_open(&app), was == Line::Top, "{was:?}");
        if is_open(&app) {
            assert!(n > 0);
            break;
        }
    }
    // the list of sections, and the rows beside it
    let mut app = shown(w, Air::Nothing);
    app.open_settings();
    push(&mut app, Key::Down);
    push(&mut app, Key::Up);
    assert_eq!((app.place, app.rail, is_open(&app)), (Place::Status, true, false));
    push(&mut app, Key::Up);
    assert_eq!((app.place, is_open(&app)), (Place::Status, true), "it does not go around");
    let mut app = shown(w, Air::Nothing);
    app.open_settings();
    app.section(Place::General, 0);
    [Key::Right, Key::Down].into_iter().for_each(|k| push(&mut app, k));
    assert_eq!((app.sel, app.rail), (1, false));
    push(&mut app, Key::Up);
    assert_eq!((app.sel, is_open(&app)), (0, false));
    push(&mut app, Key::Up);
    assert!(is_open(&app));
    // the recordings: first their setting
    let mut app = on(w, Place::Clips);
    app.sel = 0;
    push(&mut app, Key::Up);
    assert_eq!((app.sel, is_open(&app)), (gallery::SETTING, false));
    push(&mut app, Key::Up);
    assert!(is_open(&app));
}

/// A direction that is held ends at the edge
fn only_a_new_push(w: &World) {
    let at_top = |app: &mut App| {
        app.focus = Focus { line: Line::Top, ..Focus::default() };
        app.now += LATER;
    };
    let mut app = shown(w, Air::Nothing);
    app.focus = Focus { line: Line::Clip, ..Focus::default() };
    by_hand(&mut app, Key::Right); // these goggles tell that it was let go
    app.now += LATER;
    app.key_down(Key::Up);
    for _ in 0..300 {
        app.now += 10;
        app.key_held(Some(Key::Up));
    }
    assert_eq!((app.focus.line, is_open(&app)), (Line::Top, false), "held");
    // the driver sends it again while it is down
    app.now += LATER;
    app.key_down(Key::Up);
    assert!(!is_open(&app), "it was never let go");
    app.key_held(None);
    app.now += 100;
    app.key_down(Key::Up);
    assert!(!is_open(&app), "too soon after it");
    app.key_held(None);
    push(&mut app, Key::Up);
    assert!(is_open(&app));
    // goggles that never tell it: only the time does
    let mut app = shown(w, Air::Nothing);
    at_top(&mut app);
    app.key_down(Key::Up);
    assert!(is_open(&app));
    says(w, "brightness=3\nenhanced=0\ndefog=0\n");
    w.air(Air::Nothing);
    let was = wish(w);
    for _ in 0..20 {
        app.now += 100;
        app.key_down(Key::Up);
        app.key_held(None);
    }
    assert_eq!(wish(w), was, "the push that opened it has changed something");
    // while a tile is pressed Up lets it go, as ever
    let mut app = shown(w, Air::Nothing);
    app.focus = Focus { line: Line::Receiver, at: 1, ..Focus::default() };
    app.key_down(Key::Ok);
    assert!(app.pressed.is_some() && !app.top_would_open());
}

/// The page below is not touched, and Back, 15 s, or whatever leads elsewhere closes it
fn back_to_the_same_page(w: &World) {
    let mut n = 0;
    for place in PAGES {
        let mut app = on(w, place);
        if place == Place::Home {
            app.focus.line = Line::Top;
        }
        if place == Place::Clips {
            app.sel = gallery::SETTING;
        }
        app.draw(); // puts the joystick on a row that is there
        push(&mut app, Key::Up);
        if !is_open(&app) {
            continue;
        }
        n += 1;
        let is = |app: &App| (app.place, app.at, app.sel, app.trail.len(), app.rail, app.focus, w.want());
        let was = is(&app);
        for key in [Key::Right, Key::Down, Key::Ok, Key::Left] {
            push(&mut app, key);
            assert!(is_open(&app) && is(&app) == was, "{place:?}, {key:?}");
        }
        app.draw();
        assert!((0..4).all(|i| app.spots.under(500 + i * 244, 120).is_some_and(|s| s.at == i as usize)), "{place:?}: its tiles for the mouse");
        assert!(app.spots.under(200, 900).is_none(), "{place:?}: the page below can be pressed");
        push(&mut app, Key::Back);
        assert!(!is_open(&app), "{place:?}: Back");
        assert_eq!(is(&app), was, "{place:?}: Back");
        push(&mut app, Key::Up);
        assert!(is_open(&app), "{place:?}: once more");
        later(&mut app, 16_000);
        assert!(!is_open(&app) && app.place == was.0, "{place:?}: by itself");
    }
    assert!(n > 20, "only on {n} pages");
    let mut app = on(w, Place::General);
    app.open_top();
    app.go(Place::Home, 0);
    assert!(!is_open(&app));
    app.open_top();
    app.search.opened(true, app.now);
    app.top_tick(); // nobody is lost here: a whole round would close the question first
    assert!(!is_open(&app) && app.search.is_open(), "a question comes");
    // the firewall asks on its own page, below
    let mut app = on(w, Place::General);
    app.core.now.list = vec![Service { id: "firewall".into(), name: "Firewall".into(), ..Service::default() }];
    app.enter(Place::Service, 0);
    (app.rail, app.sel) = (false, 0);
    app.open_top();
    app.top_tick();
    assert!(is_open(&app));
    app.core.now.list[0].rows = vec![ServiceRow { id: "ask.7.allow".into(), label: "allow".into(), ..ServiceRow::default() }];
    app.top_tick();
    assert!(!is_open(&app) && !app.top_would_open(), "it asks");
    let mut app = on(w, Place::General);
    app.open_top();
    app.key(Key::Exit);
    assert_eq!((app.place, is_open(&app)), (Place::Home, false), "Back held");
    let mut app = on(w, Place::General);
    app.open_top();
    app.hide();
    assert!(!is_open(&app));
}

fn never_there(w: &World) {
    let none = [Place::Name, Place::Play, Place::PlayAsk, Place::Crop, Place::Shoot, Place::Ground, Place::Failed, Place::Starting, Place::Stop, Place::VtxAsk]
        .into_iter()
        .chain([Place::DjiAsk, Place::Hold, Place::Live, Place::Delete, Place::ClipDelete, Place::RegionAsk]);
    for place in none {
        let mut app = shown(w, Air::Nothing);
        (app.place, app.sel, app.rail, app.typing) = (place, 0, false, Typing::default());
        assert!(!app.top_would_open(), "{place:?}");
    }
    let mut app = shown(w, Air::Nothing);
    app.focus.line = Line::Top;
    assert!(app.top_would_open());
    app.focus.line = Line::Craft;
    app.grant(Wish::Lift(0));
    app.focus.line = Line::Top;
    assert!(app.focus.lifted.is_some() && !app.top_would_open(), "a tile is moved");
    let mut app = shown(w, Air::Nothing);
    app.focus.line = Line::Top;
    app.search.opened(true, app.now);
    assert!(!app.top_would_open(), "a question");
}

/// Also armed
fn djis_part_answers(w: &World) {
    for a in [Air::Nothing, Air::Armed] {
        w.away(WISH);
        says(w, "brightness=3\nenhanced=0\ndefog=0\n");
        let mut app = shown(w, a);
        app.focus.line = Line::Top;
        let was = w.want();
        push(&mut app, Key::Up);
        push(&mut app, Key::Up);
        assert_eq!(asks(w), "brightness=4", "{a:?}");
        // the next one waits for its turn
        by_hand(&mut app, Key::Right);
        by_hand(&mut app, Key::Ok);
        assert_eq!(asks(w), "brightness=4", "{a:?}: two on their way");
        says(w, "brightness=4\nenhanced=0\ndefog=0\n");
        later(&mut app, 300);
        assert_eq!(asks(w), "enhanced=1", "{a:?}");
        // DJI sets the brightness, too: it is shown at once. Closed, it is over
        push(&mut app, Key::Back);
        says(w, "brightness=6\nenhanced=1\ndefog=0\n");
        later(&mut app, 300);
        assert!(!app.display.is_waiting() && app.display.find(0).is_some_and(|c| c.row == Some(6)), "{a:?}");
        assert_eq!((was == w.want(), &*app.notice), (true, ""), "{a:?}");
    }
    // it does not take it
    let mut app = shown(w, Air::Nothing);
    app.focus.line = Line::Top;
    push(&mut app, Key::Up);
    push(&mut app, Key::Down);
    later(&mut app, 3500);
    assert_eq!((&*app.notice, app.display.is_waiting()), ("Rejected by goggles", false));
    // it has stopped, or was never there: nothing hangs, and nothing is asked of it
    w.away("run/radio/dji");
    let was = wish(w);
    let mut app = shown(w, Air::ArmedUnknown);
    app.focus.line = Line::Top;
    push(&mut app, Key::Up);
    assert!(app.display.choices.is_empty());
    for key in [Key::Up, Key::Ok, Key::Right, Key::Ok, Key::Down] {
        push(&mut app, key);
    }
    assert!(is_open(&app) && was == wish(w) && !app.display.is_waiting());
}

fn share(view: &str) -> Vec<Service> {
    let fields = vec![Field { key: "view".into(), label: "Goggles view".into(), value: view.into(), ..Field::default() }];
    vec![Service { id: SHARE.into(), fields, ..Service::default() }]
}

/// The last word that the core got
fn told(line: &mut std::os::unix::net::UnixStream) -> String {
    let mut bytes = [0; 4096];
    let n = line.read(&mut bytes).unwrap_or(0);
    String::from_utf8_lossy(&bytes[..n]).lines().last().and_then(|l| l.split_once('\t')).map_or(String::new(), |(_, l)| l.into())
}

fn sharing(w: &World) {
    let core = UnixListener::bind(w.0.join("run/no-core")).unwrap();
    let mut app = shown(w, Air::Nothing);
    app.focus.line = Line::Top;
    later(&mut app, 1500);
    let (mut line, _) = core.accept().unwrap();
    line.set_nonblocking(true).unwrap();
    told(&mut line);
    push(&mut app, Key::Up);
    (0..3).for_each(|_| push(&mut app, Key::Right));
    // of each: what it is, and what a press makes of it
    for (view, to) in [("Off", "With password"), ("Open", "Off"), ("Off", "With password"), ("With password", "Off"), ("Off", "With password")] {
        app.core.now.list = share(view);
        app.note_view();
        push(&mut app, Key::Ok);
        assert_eq!(told(&mut line), format!("set\tshare\tview\t{to}"), "{view}");
        assert!(is_open(&app));
    }
    // nobody says it
    app.core.now.list = vec![];
    push(&mut app, Key::Ok);
    assert_eq!(told(&mut line), "");
    // the page's guest, and who has logged in
    for is_guest in [true, false] {
        app.core.now.list = share("Off");
        let mut page = Page { is_guest, n: if is_guest { 100 } else { 200 }, ..Page::default() };
        app.now += LATER;
        page.tap(w, &mut app, "ok");
        let said = if is_guest { "" } else { "set\tshare\tview\tWith password" };
        assert_eq!((&*told(&mut line), app.notice == "Log in to change"), (said, is_guest));
    }
    drop((line, core));
    w.away("run/no-core");
}

/// He sees the panel, and that is all
fn a_guest_changes_nothing(w: &World) {
    for is_guest in [true, false] {
        says(w, "brightness=3\nenhanced=0\ndefog=0\n");
        let mut app = shown(w, Air::Nothing);
        app.focus.line = Line::Top;
        app.now += LATER;
        let (was, mut page) = (wish(w), Page { is_guest, ..Page::default() });
        page.tap(w, &mut app, "up");
        assert!(is_open(&app), "{}", app.notice);
        app.now += LATER;
        page.tap(w, &mut app, "up");
        page.tap(w, &mut app, "right");
        page.tap(w, &mut app, "ok");
        assert_eq!((was == wish(w), app.notice == "Log in to change"), (is_guest, is_guest), "{}", app.notice);
        // with the mouse: the tile that is pointed at. First the two before it are done
        for _ in 0..2 {
            says(w, "brightness=4\nenhanced=1\ndefog=0\n");
            later(&mut app, 300);
        }
        app.notice.clear();
        app.draw();
        let (was, defog) = (wish(w), app.spots.under(1000, 120).filter(|s| s.at == 2).unwrap());
        app.now += LATER;
        page.click(w, &mut app, (defog.area.x + defog.area.w / 2, defog.area.y + defog.area.h / 2));
        assert_eq!((was == wish(w), app.notice == "Log in to change"), (is_guest, is_guest), "{}", app.notice);
        assert!(is_guest || asks(w) == "defog=1", "{}", asks(w));
        page.tap(w, &mut app, "back");
        assert!(!is_open(&app));
        rounds(&mut app, 3);
    }
}

/// The same tiles behind the recorder's. Sharing shows no receiver's picture yet: it is not there, nor over Settings on that picture
fn over_a_receiver(w: &World) {
    let (mut app, _lock) = w.analog();
    w.away(WISH);
    says(w, "brightness=3\nenhanced=0\ndefog=0\n");
    w.air(Air::Nothing);
    app.open_bar(Key::Up);
    assert_eq!((app.place, app.bar.kind, is_open(&app)), (Place::Bar, Panel::Recorder, false));
    later(&mut app, 1000);
    (0..2).for_each(|_| app.key(Key::Right));
    app.key(Key::Up);
    assert_eq!(asks(w), "brightness=4");
    app.key(Key::Right);
    app.key(Key::Ok);
    says(w, "brightness=4\nenhanced=0\ndefog=0\n");
    later(&mut app, 300);
    assert_eq!((asks(w), app.place), ("enhanced=1".into(), Place::Bar));
    says(w, "brightness=4\nenhanced=1\ndefog=0\n");
    (0..5).for_each(|_| app.key(Key::Right));
    assert_eq!(app.bar.at, 4, "defog is the last one");
    app.key(Key::Back);
    later(&mut app, 300);
    assert_eq!((app.place, app.display.is_waiting()), (Place::Live, false));
    app.open_bar(Key::Left);
    app.screen = Screen::unseen(c"home");
    push(&mut app, Key::Up);
    assert!(is_open(&app) && app.is_over_picture(), "{:?}", app.place);
    app.draw();
    let tiles = (0..2000).step_by(60).filter_map(|x| app.spots.under(x, 120)).map(|s| s.at).max();
    assert_eq!((tiles, app.frame()), (Some(2), Some(home_pages::bar::LEFT)));
    let was = w.want();
    push(&mut app, Key::Back);
    push(&mut app, Key::Back);
    assert_eq!((app.place, was == w.want()), (Place::Live, true));
}
