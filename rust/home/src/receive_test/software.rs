//! What the pages and the tiles call the receiver, and what they say of it.

use home_ui::{Canvas, Edge, Font};

use super::*;
use crate::first::{self, Focus};
use crate::home::{Home, Receiver};
use crate::parts::{Part, Parts};

/// What is written. Each letter is 14 wide
#[derive(Default)]
struct Words(Vec<String>);

impl Canvas for Words {
    fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
    fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
    fn text(&mut self, _: Font, _: i32, _: i32, text: &str, _: u32) {
        self.0.push(text.into());
    }
    fn text_width(&mut self, _: Font, text: &str) -> i32 {
        14 * text.chars().count() as i32
    }
    fn line_height(&mut self, _: Font) -> i32 {
        30
    }
    fn wipe(&mut self, _: [i32; 4]) {}
    fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
}

impl Words {
    fn has(&self, text: &str) -> bool {
        self.0.iter().any(|w| w == text)
    }
}

const ANALOG_R8: &str = "source=analog\nchannel=R8\nvideo=1\n";

fn analog_starts() -> World {
    let mut w = World::new("software");
    w.fleet = fleet::parse("craft=analog|R8|\nreceiver=analog|R8|used\n");
    let craft = Craft { source: Source::Analog, channel: "R8".into(), ..Craft::default() };
    w.turn(|r, _, t, _| r.start(t, craft));
    w.wait(200);
    w
}

fn page(w: &mut World) -> Words {
    w.turn(|r, _, t, sel| {
        let mut c = Words::default();
        run_page::draw(&mut c, r, t, *sel);
        c
    })
}

fn home(w: &World) -> Home<'static> {
    let of = |id: &str| Part { id: id.into(), ..Part::default() };
    let parts = Parts { known: true, list: vec![of("analog")], ..Parts::default() };
    let running = (w.r.doing == Doing::Running).then(|| w.r.running.clone());
    Home { parts, fleet: w.fleet.clone(), receiver: Receiver { running, picture: Some(true), ..Receiver::default() }, ..Home::default() }
}

/// The words of the question of DJI's menu
pub(super) fn dji_question(w: &World) -> Vec<String> {
    let mut c = Words::default();
    w.r.dji_ask_draw(&mut c, 0);
    c.0
}

fn first_page(h: &Home) -> Words {
    let mut c = Words::default();
    first::draw(&mut c, h, Focus::default(), "", None);
    c
}

#[test]
fn the_start_the_picture_and_the_questions_name_it() {
    let mut w = analog_starts();
    assert_eq!((w.wants(), w.place), ("analog R8 0".into(), Place::Starting));
    let starts = page(&mut w);
    assert!(starts.has("Analog") && starts.has("Starting Analog"), "{:?}", starts.0);

    w.comes("data/analog", "service.lock", ANALOG_R8);
    w.wait(300);
    assert_eq!((w.r.doing, w.place), (Doing::Running, Place::Live));
    let live = page(&mut w);
    assert!(live.has("Analog") && live.has("Analog, R8"), "{:?}", live.0);

    let mut c = Words::default();
    w.r.stop_ask_draw(&mut c, 0, "Drone armed");
    w.r.dji_ask_draw(&mut c, 0);
    assert!(c.0.iter().filter(|w| *w == "Stop Analog?").count() == 2, "{:?}", c.0);
    let tile = first_page(&home(&w));
    assert!(tile.has("Analog") && tile.has("R8, video"), "{:?}", tile.0);

    w.turn(|r, _, t, _| r.stop(t));
    assert_eq!(w.said, "Stopping Analog");
    w.lock = None;
    w.wait(500);
    assert_eq!(w.said, "Analog has stopped");
    assert!(first_page(&home(&w)).has("Last: R8"));
}

#[test]
fn the_tiles_name_what_would_start() {
    let mut w = World::new("software_tiles");
    w.fleet = fleet::parse("craft=analog|R5|quad\n");
    let tiles = |w: &World| first_page(&home(w));
    let c = tiles(&w);
    assert!(c.has("Analog") && c.has("Analog, R5") && c.has("Choose a channel"), "{:?}", c.0);
    w.fleet.used[Source::Analog as usize] = true;
    assert!(tiles(&w).has("Last: R5"));
    w.fleet.scans[Source::Analog as usize] = true;
    assert!(tiles(&w).has("Scan, last: R5"), "{:?}", tiles(&w).0);
}

/// A drone without a name has its receiver's. The one that is received now can be added
#[test]
fn a_nameless_drone_and_the_current_one() {
    let mut w = analog_starts();
    let heard = Craft { source: Source::Analog, channel: "R8".into(), ..Craft::default() };
    let mut h = home(&w);
    h.found.tiles = vec![heard];
    let c = first_page(&h);
    // the receiver's tile, too
    assert!(c.0.iter().filter(|w| *w == "Analog").count() == 2, "{:?}", c.0);
    w.comes("data/analog", "service.lock", ANALOG_R8);
    w.wait(300);
    assert_eq!(crate::adding::page(&home(&w)).rows[0].state, "Analog, R8");
}

#[test]
fn a_fault_of_the_package_names_it() {
    let bad = [crate::receivers::Brought { engine: "analog", what: Err("bad line".into()) }];
    let said = crate::receivers::refusal(&bad, "analog", Source::Analog, "R5").unwrap();
    assert_eq!(said, "Analog not available: package error: bad line");
}

/// The line below "Stop Analog?": what is surely armed, else that nobody knows of DJI's drone, when a browser asks
#[test]
fn why_it_is_asked() {
    use crate::auto_record::Backpack;
    let mut w = World::new("rx-why");
    w.analog_runs();
    let link = |linked, armed| crate::link::DjiLink { linked, armed, lost: Some(0), ..Default::default() };
    let up = Backpack::On(Some(true));
    for (page, backpack, dji, why) in [
        (false, up, link(Some(false), Some(false)), "Drone armed"),
        (true, up, link(None, None), "Drone armed"),
        (true, Backpack::On(None), link(Some(true), Some(true)), "Drone armed"),
        (true, Backpack::Off, link(None, None), "DJI drone status unknown"),
        (true, Backpack::Off, link(Some(true), None), "DJI drone status unknown"),
        (false, Backpack::Off, link(None, None), ""),
        // disarmed since
        (true, Backpack::On(Some(false)), link(Some(false), Some(false)), ""),
    ] {
        (w.r.page_asks, w.r.armed.backpack, w.r.dji) = (page, backpack, dji.clone());
        assert_eq!(w.r.why_it_asks(false, w.now), why, "{page} {backpack:?} {dji:?}");
    }
    w.r.dji = link(None, None);
    assert_eq!(w.r.why_it_asks(true, w.now), "Drone armed");
}
