//! DJI's pages from the web page: every press does there what the goggles' own does. And DJI legacy: Home is hidden then, and the
//! buttons are DJI's, and whoever sits at the page must get back to it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use home_ui::pad::{self, Devices, Said, Watch};

use super::remote::{by_hand, rounds, shown, Page};
use super::web::ask;
use super::*;

const STAYS: [Place; 3] = [Place::Dji, Place::DjiPair, Place::DjiSettings];

/// The setting is on: the tiles DJI and DJI legacy are both there
fn on(w: &World, a: Air, place: Place, sel: i32) -> App {
    super::dji::switch(w, true);
    let mut app = shown(w, a);
    match place {
        Place::Tile => app.enter(place, 0),
        Place::Home => {}
        _ => {
            app.enter(Place::Dji, 0);
            if place != Place::Dji {
                app.enter(place, 0);
            }
        }
    }
    (app.sel, app.rail) = (sel, false);
    app.draw();
    app
}

fn is(app: &App) -> (Place, usize, i32, String, String, bool, bool) {
    (app.place, app.at, app.sel, app.notice.clone(), app.fleet.text(), app.is_busy(), app.dji_is_ours())
}

/// Each tile, row and answer, with each button
fn as_by_hand(w: &World) {
    let kept = draws::kept(w);
    let mut led = 0;
    for place in STAYS.into_iter().chain([Place::Tile]) {
        for sel in 0..12 {
            for (name, key) in [("ok", Key::Ok), ("left", Key::Left), ("right", Key::Right), ("up", Key::Up), ("down", Key::Down), ("back", Key::Back)] {
                let mut app = on(w, Air::Nothing, place, sel);
                let was = is(&app);
                Page::default().tap(w, &mut app, name);
                let afar = is(&app);
                drop(app);
                draws::put_back(w, &kept);
                let mut app = on(w, Air::Nothing, place, sel);
                by_hand(&mut app, key);
                assert_eq!(afar, is(&app), "{place:?} {sel} {name}");
                drop(app);
                draws::put_back(w, &kept);
                assert!(!afar.3.contains("goggles only"), "{place:?} {sel} {name}: {}", afar.3);
                led += usize::from(afar != was);
            }
        }
    }
    assert!(led > 60, "{led}");
}

/// The tiles by their names, as somebody sees them
fn where_they_lead(w: &World) {
    let ok = |place, sel| {
        let mut app = on(w, Air::Nothing, place, sel);
        Page::default().tap(w, &mut app, "ok");
        (app.place, app.receive.running.source)
    };
    // the drones of the list that are DJI's come first
    let app = on(w, Air::Nothing, Place::Dji, 0);
    let n = app.fleet.crafts.iter().filter(|c| c.source == Source::Dji).count() as i32;
    drop(app);
    (0..n).for_each(|i| assert_eq!(ok(Place::Dji, i), (Place::Live, Source::Dji), "a drone"));
    assert_eq!(ok(Place::Dji, n).0, Place::DjiPair);
    assert_eq!(ok(Place::Dji, n + 1), (Place::Live, Source::Dji), "DJI screen");
    assert_eq!(ok(Place::Dji, n + 2).0, Place::DjiSettings);
    assert_eq!(ok(Place::DjiPair, 1), (Place::Live, Source::Dji), "the drone's model");
    assert_eq!(ok(Place::DjiPair, 3), (Place::Live, Source::Dji), "the last step");
}

/// As run.rs does it while Home may be hidden; the window is made up
fn hidden(app: &mut App, n: usize) {
    for _ in 0..n {
        app.next.screen = i64::MAX;
        app.frame = app.frame();
        app.screen_step();
        if app.screen.is_none() && app.place != Place::Live {
            app.screen = Screen::unseen(c"home");
        }
        if app.screen.is_some() {
            rounds(app, 1);
        } else {
            app.now += 50;
            app.tick();
        }
    }
}

/// In place of the program that taps: at once, into the devices, as the real one
struct Taps {
    root: PathBuf,
    done: Rc<RefCell<Vec<Key>>>,
    said: Rc<Cell<Option<Said>>>,
    waits: bool,
}

const JOYSTICK: &str = "dev/event3";
const GOGGLES: &str = "dev/event0";

fn put(root: &Path, device: &str, code: u16, value: i32) {
    put_at(root, device, (code, value), 0);
}

/// `at`: 0 is now
fn put_at(root: &Path, device: &str, (code, value): (u16, i32), at: i64) {
    let mut event = [0; 24];
    event[..8].copy_from_slice(&(at / 1000).to_ne_bytes());
    event[8..16].copy_from_slice(&(at % 1000 * 1000).to_ne_bytes());
    event[16] = 1;
    event[18..20].copy_from_slice(&code.to_ne_bytes());
    event[20..].copy_from_slice(&value.to_ne_bytes());
    let mut file = File::options().append(true).open(root.join(device)).unwrap();
    std::io::Write::write_all(&mut file, &event).unwrap();
}

impl pad::Taps for Taps {
    fn ready(&mut self) -> std::io::Result<()> {
        Ok(())
    }
    fn tap(&mut self, key: Key) -> std::io::Result<()> {
        assert!(!self.waits, "two at once");
        self.done.borrow_mut().push(key);
        if self.said.get().is_none() {
            let (device, code) = match key {
                Key::Up => (JOYSTICK, 108),
                Key::Down => (JOYSTICK, 103),
                Key::Left => (JOYSTICK, 106),
                Key::Right => (JOYSTICK, 105),
                Key::Ok => (GOGGLES, 28),
                _ => (GOGGLES, 158),
            };
            [1, 0].iter().for_each(|value| put(&self.root, device, code, *value));
        }
        self.waits = true;
        Ok(())
    }
    fn is_busy(&self) -> bool {
        self.waits
    }
    fn heard(&mut self) -> Option<Said> {
        std::mem::take(&mut self.waits).then(|| self.said.get().unwrap_or(Said::Done))
    }
    fn rest(&mut self) {
        self.waits = false;
    }
}

struct Dji<'w> {
    w: &'w World,
    app: App,
    page: Page,
    done: Rc<RefCell<Vec<Key>>>,
    said: Rc<Cell<Option<Said>>>,
}

impl Dji<'_> {
    /// The answer without our clock in it
    fn says(&mut self, key: &str) -> String {
        timeless(&self.page.says(self.w, &mut self.app, key))
    }

    fn round(&mut self, n: usize) {
        hidden(&mut self.app, n);
    }

    /// What the page says every 200 ms, for so long
    fn holds(&mut self, key: &str, ms: usize) {
        for _ in 0..ms / 200 {
            self.says(key);
            self.round(4);
        }
    }

    /// What was tapped since the last time
    fn tapped(&mut self) -> Vec<Key> {
        std::mem::take(&mut self.done.borrow_mut())
    }

    fn is_djis(&self) -> bool {
        self.app.place == Place::Live && self.app.screen.is_none()
    }

    fn press(&mut self, key: &str) -> String {
        let said = self.says(key);
        self.says("");
        self.round(4);
        said
    }
}

/// From the tile on the first page to DJI's own screen
fn behind(w: &World, is_guest: bool) -> Dji<'_> {
    let mut app = on(w, Air::Nothing, Place::Home, 0);
    app.places.hides = true;
    fs::create_dir_all(w.0.join("dev")).unwrap();
    for (device, name) in [(GOGGLES, "gpio_keys"), (JOYSTICK, "omc_keys")] {
        w.put(device, "");
        w.put(&format!("{device}.name"), name);
    }
    let (done, said) = (Rc::default(), Rc::default());
    app.djis_keys.taps = Box::new(Taps { root: w.0.clone(), done: Rc::clone(&done), said: Rc::clone(&said), waits: false });
    app.djis_keys.watch = Watch::new(Devices::at(&w.0.join("dev")));
    let tiles = 0..app.with_home(|h| h.receivers().len() + 1);
    let at = tiles.into_iter().find(|at| {
        let focus = Focus { line: Line::Receiver, at: *at, ..Focus::default() };
        app.with_home(|h| home_pages::first::tells(h, focus)).0.contains("legacy")
    });
    app.focus = Focus { line: Line::Receiver, at: at.expect("no tile DJI legacy"), ..Focus::default() };
    app.draw();
    let mut dji = Dji { w, app, page: Page { is_guest, ..Page::default() }, done, said };
    dji.page.says(w, &mut dji.app, "ok");
    dji.round(2);
    dji.page.says(w, &mut dji.app, "");
    dji.round(60);
    // the page says every second that it is there
    dji.says("");
    dji.round(20);
    assert!(dji.is_djis() && !dji.app.dji_is_ours(), "{:?} {}", dji.app.place, dji.app.notice);
    assert_eq!(dji.app.receive.running.source, Source::Dji);
    dji
}

fn timeless(answer: &str) -> String {
    let (before, after) = answer.split_once(",\"at\":").unwrap_or_else(|| panic!("no clock in {answer}"));
    format!("{before}{}", after.trim_start_matches(|c: char| c.is_ascii_digit()))
}

const FINE: &str = "{\"off\":\"\"}";

fn no(why: &str) -> String {
    format!("{{\"off\":\"\",\"no\":\"{why}\"}}")
}

/// Each button is one tap of the goggles' own, and Home stays away. Back, too: whether Home comes is core.display's to say, which knows
/// whether a menu of DJI's is open
fn legacy(w: &World) {
    let mut d = behind(w, false);
    let wanted = w.want();
    for (name, key) in [("up", Key::Up), ("down", Key::Down), ("left", Key::Left), ("right", Key::Right), ("ok", Key::Ok), ("back", Key::Back)] {
        assert_eq!(d.press(name), FINE, "{name}");
        d.round(30);
        assert_eq!(d.tapped(), [key], "{name}");
        assert!(d.is_djis() && d.app.remote_asks.is_none(), "{name}: {:?}", d.app.place);
    }
    // one after the other, none is lost
    ["down", "ok"].iter().for_each(|k| drop((d.says(k), d.says(""))));
    d.round(10);
    assert_eq!(d.tapped(), [Key::Down, Key::Ok]);
    // no menu was open: core.display has Home called
    d.press("back");
    assert_eq!(d.tapped(), [Key::Back]);
    fs::write(d.app.places.show(), "").unwrap();
    d.round(60);
    assert!(d.app.place == Place::Home && d.app.screen.is_some(), "{:?}", d.app.place);
    assert_eq!(wanted, w.want(), "the radio was asked for");
    // and the page goes on there
    let was = (d.app.focus.line, d.app.focus.at);
    d.page.tap(w, &mut d.app, "up");
    d.page.tap(w, &mut d.app, "left");
    assert_ne!(was, (d.app.focus.line, d.app.focus.at));
    assert!(d.tapped().is_empty(), "tapped while Home is on the screen");
}

/// Home comes without the button: Back held, and whenever it cannot be tapped
fn home_comes(w: &World) {
    let is_home = |d: &Dji, how: &str| assert!(d.app.place == Place::Home && d.app.screen.is_some(), "{how}: {:?}", d.app.place);
    let mut d = behind(w, false);
    d.holds("back", 4000);
    is_home(&d, "held");
    assert!(d.tapped().is_empty(), "held: a menu of DJI's got it");
    // the tap fails
    let mut d = behind(w, false);
    d.said.set(Some(Said::Failed));
    d.press("back");
    d.round(10);
    is_home(&d, "failed");
    // no devices
    let mut d = behind(w, false);
    ["dev/event0.name", "dev/event3.name"].iter().for_each(|f| w.away(f));
    d.app.djis_keys.watch = Watch::new(Devices::at(&w.0.join("dev")));
    d.press("ok");
    assert_eq!(d.says(""), no("Button input unavailable"));
    assert!(d.is_djis());
    d.press("back");
    d.round(10);
    is_home(&d, "no devices");
    assert!(d.tapped().is_empty());
}

/// Held, it is tapped again and again: until the page lets go, is gone, or a few seconds are over
fn held(w: &World) {
    let mut d = behind(w, false);
    d.holds("down", 1600);
    let many = d.tapped();
    assert!((3..=6).contains(&many.len()) && many.iter().all(|k| *k == Key::Down), "{many:?}");
    d.says("");
    d.round(40);
    assert!(d.tapped().is_empty(), "let go");
    // the page is closed, or the network is gone: no word more
    d.says("up");
    d.round(60);
    let many = d.tapped().len();
    assert!((1..=2).contains(&many), "{many}");
    d.round(60);
    assert!(d.tapped().is_empty(), "the page is gone");
    // it is back, and the finger was never lifted: that is no new press
    d.holds("up", 1000);
    assert!(d.tapped().is_empty(), "the page is back");
    d.says("");
    d.holds("up", 9000);
    let many = d.tapped().len();
    assert!((6..=11).contains(&many), "{many}");
    d.holds("up", 1000);
    assert!(d.tapped().is_empty(), "held for long");
    d.says("");
    // OK is pressed once however long it is held, and Back that nobody lets go is none
    d.holds("ok", 3000);
    assert_eq!(d.tapped(), [Key::Ok]);
    d.says("");
    d.says("back");
    d.round(60);
    assert!(d.is_djis() && d.tapped().is_empty(), "the page has gone with Back down");
}

/// Why not, and nothing is tapped then or later. Back leads out of there all the same
fn refused(w: &World) {
    let mut d = behind(w, true);
    for key in ["up", "down", "left", "right", "ok"] {
        assert_eq!(d.press(key), no("Log in to change"), "{key}");
    }
    // pressed and let go in one word of the page
    d.page.n += 2;
    let word = format!("change\nkeys\n7\n{}\n\n{} right", d.page.n, d.page.n - 1);
    assert_eq!(timeless(&ask(w, &mut d.app, &word)), no("Log in to change"));
    d.round(4);
    assert!(d.tapped().is_empty() && d.is_djis());
    assert_eq!(d.press("back"), FINE);
    d.round(10);
    assert!(d.app.place == Place::Home && d.tapped().is_empty(), "a guest: {:?}", d.app.place);

    let mut d = behind(w, false);
    let page = d.app.spots.page();
    assert_eq!(d.press(&format!("ok@960,540,{page}")), no("Buttons only"));
    assert!(d.press(&format!("ok#{}", page - 5000)).contains("\"late\":true"));
    assert!(d.tapped().is_empty());
    assert_eq!(d.press(&format!("ok#{page}")), FINE);
    assert_eq!(d.tapped(), [Key::Ok]);
    // another button was down
    d.said.set(Some(Said::Not));
    d.press("ok");
    assert_eq!(d.says(""), no("Not pressed"));
    assert_eq!(d.says(""), FINE, "said once");
    d.said.set(None);
    d.tapped();
    // Remote control off, or a receiver: the web server asks only to look
    d.page.n += 1;
    let word = format!("read\nkeys\n7\n{}\nok", d.page.n);
    assert!(ask(w, &mut d.app, &word).contains("not now"));
    d.round(10);
    assert!(d.tapped().is_empty());
    d.says("");
    // another program has the picture and the buttons
    let hide = w.0.join("data/tinkerglass/run/display/gui_hide");
    fs::create_dir_all(hide.parent().unwrap()).unwrap();
    let other = File::create(&hide).unwrap();
    other.try_lock().unwrap();
    assert_eq!(d.press("ok"), no("another app on screen"));
    assert!(d.tapped().is_empty());
    drop(other);
    fs::remove_file(hide).unwrap();
    // our left panel over DJI's picture: not DJI legacy
    d.app.choose_dji(true);
    assert!(d.app.dji_is_ours());
    assert_eq!(d.press("ok"), no("DJI legacy only"));
    assert!(d.tapped().is_empty());
}

/// A drone comes: who is logged in goes on pressing, whatever flies
fn a_drone_comes(w: &World) {
    for a in FLIES {
        for (key, tap) in [("ok", Key::Ok), ("back", Key::Back), ("down", Key::Down)] {
            let mut d = behind(w, false);
            d.says(key);
            w.air(a);
            d.round(1);
            d.says("");
            d.round(2);
            assert_eq!(d.tapped(), [tap], "{a:?} {key}");
            assert_eq!(d.press(key), FINE, "{a:?} {key}");
            assert_eq!(d.tapped(), [tap], "{a:?} {key}");
        }
        w.air(Air::Nothing);
    }
}

/// The wearer's press ends what the page holds, and nothing is tapped for a while. Our own presses, which come back, are not the wearer's
fn the_wearer(w: &World) {
    let mut d = behind(w, false);
    let own = |d: &mut Dji| {
        d.says("down");
        d.round(1);
        assert_eq!(d.tapped(), [Key::Down]);
        d.says("");
        d.round(2);
    };
    own(&mut d);
    own(&mut d);
    for (device, code) in [(JOYSTICK, 105), (GOGGLES, 28)] {
        d.holds("up", 400);
        d.tapped();
        put(&w.0, device, code, 1);
        d.round(1);
        assert_eq!(d.says("up"), no("Goggles in use"), "{code}");
        d.round(4);
        assert!(d.tapped().is_empty(), "{code}");
        // let go: that counts, too
        put(&w.0, device, code, 0);
        d.round(1);
        d.says("");
        assert_eq!(d.press("ok"), no("Goggles in use"), "{code}");
        d.round(20);
        assert!(d.tapped().is_empty(), "{code}: pressed later");
        assert_eq!(d.press("ok"), FINE, "{code}");
        assert_eq!(d.tapped(), [Key::Ok]);
    }
}

/// The goggles' buttons are read only for a few seconds after the page's
fn it_rests(w: &World) {
    let mut d = behind(w, false);
    let reads = |d: &Dji| d.app.djis_keys.watch.reads();
    let before = reads(&d);
    for _ in 0..5 {
        d.says("");
        d.round(20);
    }
    assert_eq!(reads(&d), before, "the page is open, and nobody presses");
    d.press("ok");
    assert!(reads(&d) > before);
    d.round(120);
    let before = reads(&d);
    d.round(60);
    assert_eq!(reads(&d), before, "long after the press");
    // the wearer has pressed meanwhile, long ago: that counts no more
    let at = d.app.now;
    [(1, at), (0, at + 100)].iter().for_each(|(value, at)| put_at(&w.0, JOYSTICK, (105, *value), *at));
    d.round(40);
    d.tapped();
    assert_eq!((d.press("ok"), d.tapped()), (FINE.into(), vec![Key::Ok]), "an old press");
    d.round(120);
    put_at(&w.0, JOYSTICK, (105, 1), d.app.now);
    d.round(4);
    assert_eq!((d.press("ok"), d.tapped()), (no("Goggles in use"), vec![]), "one from just now");
}

/// With a drone about no press of a guest counts, on none of them and over its picture
fn not_with_a_drone(w: &World) {
    for a in FLIES {
        for place in STAYS.into_iter().chain([Place::DjiAsk, Place::VtxAsk, Place::Ground, Place::Live]) {
            for key in ["ok", "back", "right"] {
                let mut app = on(w, a, Place::Dji, 0);
                (app.place, app.sel) = (place, 1);
                app.places.hides = place == Place::Live;
                let was = is(&app);
                let mut page = Page { is_guest: true, ..Page::default() };
                assert!(page.says(w, &mut app, key).contains("drone"), "{a:?} {place:?} {key}");
                app.now += 20;
                assert_eq!(app.with_remote(None, None), (None, None), "{a:?} {place:?} {key}");
                assert_eq!(is(&app), was, "{a:?} {place:?} {key}");
            }
        }
    }
}

pub(super) fn all(w: &World) {
    let before = fs::read_to_string(w.0.join(super::dji::FILE)).unwrap();
    as_by_hand(w);
    where_they_lead(w);
    legacy(w);
    home_comes(w);
    held(w);
    refused(w);
    a_drone_comes(w);
    the_wearer(w);
    it_rests(w);
    not_with_a_drone(w);
    ["data/tinkerglass/config/home.conf", "run/home/dji"].iter().for_each(|f| w.away(f));
    w.put(super::dji::FILE, &before);
}
