//! A page of Settings with one row only is not there: the row is in the page above it

use super::reach_test::installed;
use super::*;
use crate::field::tests::choice;
use crate::field::{Field, Kind, Only};
use crate::home::Typed;
use crate::parts::tests::{part, parts};
use crate::parts::Part;
use crate::services::{Phase, Service, Services};

const GENERAL: Nav = nav(Place::General, 0);

const fn nav(place: Place, at: usize) -> Nav {
    Nav { place, at, sel: 0, held: None, rail: false, fresh: false, over: false, depth: 0, base: 0, root: None }
}

/// As Settings has it after its list of sections
fn in_section(place: Place, at: usize) -> Nav {
    Nav { base: 1, depth: 1, root: sections::can_be(place).then_some((place, at)), ..nav(place, at) }
}

fn names(h: &Home, nav: &Nav) -> Vec<String> {
    page(h, nav).rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect()
}

fn row_id(h: &Home, nav: &Nav, name: &str) -> i32 {
    page(h, nav).rows.iter().find(|r| r.label.as_deref() == Some(name)).unwrap_or_else(|| panic!("{name}: {:?}", names(h, nav))).id
}

fn plugin(name: &str, fields: Vec<Field>) -> Part {
    Part { name: name.into(), ..part(&name.to_lowercase(), fields) }
}

fn two(key: &str) -> Field {
    choice(key, "a", &["a", "b"])
}

fn home(list: Vec<Part>) -> Home<'static> {
    Home { parts: parts(list), ..Home::default() }
}

fn with_services(ids: &[(&str, &str)]) -> Home<'static> {
    let list = ids.iter().map(|(id, name)| Service { id: (*id).into(), name: (*name).into(), phase: Phase::Off, ..Service::default() }).collect();
    Home { services: Services { list, seen: true, there: true, ..Services::default() }, ..Home::default() }
}

#[test]
fn one_none_and_two() {
    let h = home(vec![plugin("Fan", vec![two("Speed")]), plugin("Empty", vec![]), plugin("Lamp", vec![two("Colour"), two("Level")])]);
    let all = names(&h, &GENERAL);
    assert!(all.contains(&"Fan: Speed".into()) && all.contains(&"Lamp".into()), "{all:?}");
    assert!(!all.iter().any(|n| n == "Fan" || n.contains("Empty") || n.contains("Colour")), "{all:?}");
    // it is changed where it stands, in its own plugin
    let id = row_id(&h, &GENERAL, "Fan: Speed");
    let set = vec![Wish::Set(0, vec![("Speed".into(), "b".into())])];
    assert_eq!([Key::Ok, Key::Right, Key::Left].map(|k| press(&h, &GENERAL, id, k)), [set.clone(), set.clone(), set]);
    assert!(page(&h, &GENERAL).rows.iter().any(|r| r.id == id && r.turns && r.value.eq_ignore_ascii_case("a")));
    assert_eq!(press(&h, &GENERAL, row_id(&h, &GENERAL, "Lamp"), Key::Ok), [Wish::OpenPart(2)]);
}

/// It has the place and the number of the row that it takes away, so the joystick stays on it
#[test]
fn it_stands_where_the_page_stood() {
    let list =
        |fields: Vec<Field>| home(vec![plugin("Lamp", vec![two("Colour"), two("Level")]), plugin("Fan", fields), plugin("Zoom", vec![two("x"), two("y")])]);
    let (page_there, row_there) = (list(vec![two("Speed"), two("Noise")]), list(vec![two("Speed")]));
    let ids = |h: &Home| page(h, &GENERAL).rows.iter().map(|r| r.id).collect::<Vec<_>>();
    // the names of Display and Sound are not there: they have nothing
    assert_eq!(ids(&page_there), ids(&row_there));
    let id = row_id(&row_there, &GENERAL, "Fan: Speed");
    let mut cursor = Nav { held: Some((Place::General, id)), ..GENERAL };
    assert_eq!(make(&row_there, &mut cursor).rows[cursor.sel].id, id);
}

/// Display and Sound have no rows without Home's own settings
#[test]
fn our_own_pages_follow_it() {
    let bare = Home::default();
    assert_eq!(names(&bare, &GENERAL), ["Hold Back: stop receiver", "Device", "Logs", "About"]);
    let hold = row_id(&bare, &GENERAL, "Hold Back: stop receiver");
    assert!(matches!(&press(&bare, &GENERAL, hold, Key::Left)[..], [Wish::Keep(f)] if f.hold != bare.fleet.hold));
    // no page "Controls", and no row that swaps Up and Down
    let h = installed();
    assert_eq!(names(&h, &GENERAL), ["Display", "Sound", "Hold Back: stop receiver", "Plugins", "Device", "Logs", "About"]);
}

/// Up more than one page: DJI's page has only the list of aircraft, and that only one model
#[test]
fn one_in_one() {
    let models =
        |n: usize| (0..n).map(|i| Field { kind: Kind::Switch, value: "on".into(), label: format!("Model {i}"), ..two(&format!("show_{i}")) }).collect();
    let receivers = nav(Place::Receivers, 0);
    let h = home(vec![Part { name: "Aircraft list filter".into(), ..part("aircraft_list", models(1)) }]);
    let name = "Aircraft list filter: Model 0";
    assert!(names(&h, &receivers).contains(&name.into()), "{:?}", names(&h, &receivers));
    let id = row_id(&h, &receivers, name);
    assert_eq!(press(&h, &receivers, id, Key::Right), [Wish::Set(0, vec![("show_0".into(), "off".into())])]);
    for gone in [(Place::DjiSettings, 0), (Place::Part, 0)] {
        assert_eq!(stands(&h, gone), Some(((Place::Receivers, 0), Some(id))), "{gone:?}");
    }
    // two models: one page is left, and one gone
    let h = home(vec![Part { name: "Aircraft list filter".into(), ..part("aircraft_list", models(2)) }]);
    let id = row_id(&h, &receivers, "Aircraft list filter");
    assert_eq!(press(&h, &receivers, id, Key::Ok), [Wish::OpenPart(0)]);
    assert_eq!((stands(&h, (Place::Part, 0)), stands(&h, (Place::DjiSettings, 0))), (None, Some(((Place::Receivers, 0), Some(id)))));
}

/// What a page can hold decides, not what it shows now
#[test]
fn nothing_moves_while_a_row_waits() {
    let level = Field { only: vec![Only { key: "Colour".into(), values: "b".into() }], ..two("Level") };
    let lamp = |value: &str| home(vec![plugin("Lamp", vec![Field { value: value.into(), ..two("Colour") }, level.clone()])]);
    for (value, rows) in [("a", 1), ("b", 2)] {
        let h = lamp(value);
        assert_eq!((page(&h, &nav(Place::Part, 0)).rows.len(), stands(&h, (Place::Part, 0))), (rows, None));
        assert_eq!(press(&h, &GENERAL, row_id(&h, &GENERAL, "Lamp"), Key::Ok), [Wish::OpenPart(0)]);
    }
    // the core is not up yet, or has just stopped
    let mut h = with_services(&[("network", "Wi-Fi")]);
    h.services.there = false;
    assert!(names(&h, &GENERAL).contains(&"Device".into()));
    assert!(sections::of(&h).iter().any(|s| s.0 == "Network"));
}

#[test]
fn a_text_is_typed_for_its_own_plugin() {
    let text = Field { kind: Kind::Text, value: "x".into(), ..two("Callsign") };
    let h = home(vec![plugin("Lamp", vec![two("Colour"), two("Level")]), plugin("Radio", vec![text])]);
    let id = row_id(&h, &GENERAL, "Radio: Callsign");
    assert!(matches!(&press(&h, &GENERAL, id, Key::Ok)[..], [Wish::Type { typed: Typed::Part(1), key, .. }] if key == "Callsign"));
}

/// A section with one page only is that page
#[test]
fn a_section_can_be_a_page() {
    let of = |h: &Home| sections::of(h).into_iter().map(|(name, place, at)| (name.into_owned(), place, at)).collect::<Vec<_>>();
    let h = with_services(&[("network", "Wi-Fi"), ("airplay", "AirPlay"), ("betaflight", "Betaflight setup")]);
    let all = of(&h);
    assert_eq!((all[2].0.as_str(), &all[4]), ("Network", &("Betaflight setup".into(), Place::Service, 2)));
    // the joystick goes through the list, into the page, and back to the list
    let mut at = Nav { rail: true, ..in_section(Place::General, 0) };
    assert_eq!(key(&h, &mut at, Key::Up), [Wish::Section(Place::Service, 2)]);
    // Up ends at the first one: from there it opens the panel. Down goes around
    let mut first = Nav { rail: true, ..in_section(Place::Status, 0) };
    assert_eq!((key(&h, &mut first, Key::Up), is_at_top(&h, &first), is_at_top(&h, &at)), (vec![], true, false));
    let mut last = Nav { rail: true, ..in_section(Place::Power, 0) };
    assert_eq!(key(&h, &mut last, Key::Down), [Wish::Section(Place::Status, 0)]);
    let row = |sel| Nav { sel, ..in_section(Place::General, 0) };
    assert_eq!([0, 1].map(|sel| is_at_top(&h, &row(sel))), [true, false]);
    let asks = Nav { place: Place::Sure, at: 1, ..Nav::default() };
    assert!(!is_at_top(&h, &asks), "never over a question");
    let mut at = Nav { rail: true, ..in_section(Place::Service, 2) };
    assert_eq!(
        (key(&h, &mut at.clone(), Key::Up), key(&h, &mut at.clone(), Key::Down)),
        (vec![Wish::Section(Place::Group, 2)], vec![Wish::Section(Place::General, 0)])
    );
    assert_eq!((key(&h, &mut at, Key::Right), at.rail), (vec![], false));
    assert_eq!((key(&h, &mut at, Key::Back), at.rail), (vec![], true));
    // opened from a row of Status it is a page as before
    let mut below = Nav { depth: 2, ..in_section(Place::Service, 2) };
    assert_eq!((key(&h, &mut below, Key::Back), sections::is_one(&below)), (vec![Wish::Leave], false));
    // old addresses, and a service that has gone
    let moved = |h: &Home, place, at| sections::moved(h, &in_section(place, at));
    assert_eq!((moved(&h, Place::Drone, 0), moved(&h, Place::Service, 2)), (Some((Place::Service, 2)), None));
    assert_eq!(moved(&Home::default(), Place::Service, 2), Some((Place::Sharing, 0)));
    assert_eq!(moved(&Home::default(), Place::Drone, 0), Some((Place::Receivers, 0)));
    // Wi-Fi alone, as in a bare load
    let bare = with_services(&[("network", "Wi-Fi")]);
    assert_eq!(of(&bare)[2], ("Wi-Fi".into(), Place::Service, 0));
    assert_eq!(moved(&bare, Place::Sharing, 0), Some((Place::Service, 0)));
}

/// What is more than a list stays, whatever it holds
#[test]
fn what_stays_a_page() {
    let mut h = with_services(&[("network", "Wi-Fi"), ("airplay", "AirPlay")]);
    assert_eq!(page(&h, &nav(Place::Service, 1)).rows.len(), 1);
    assert_eq!(press(&h, &nav(Place::Sharing, 0), row_id(&h, &nav(Place::Sharing, 0), "AirPlay"), Key::Ok), [Wish::Enter(Place::Service, 1)]);
    assert_eq!(stands(&h, (Place::Service, 1)), None);
    // Display with nothing but the background: the row to its picture page moves up
    h.parts = parts(vec![part("home", vec![choice("background", "Plain", &["Plain", "Dusk"])])]);
    assert_eq!(press(&h, &GENERAL, row_id(&h, &GENERAL, "Background"), Key::Ok), [Wish::Enter(Place::Background, 0)]);
    assert_eq!(stands(&h, (Place::Background, 0)), None);
}

/// All that the simulator has, less and less of it: no page with a single row is left, none is empty, and no link leads to one that is gone
#[test]
fn every_page_in_every_load() {
    let services = with_services(&[("network", "Wi-Fi"), ("airplay", "AirPlay"), ("backpack", "ELRS Backpack"), ("betaflight", "Betaflight setup")]).services;
    let loads: [&[&str]; 5] =
        [&[], &["open_ofdm"], &["analog", "fpvos", "open_ofdm"], &["home"], &["home", "analog", "fpvos", "open_ofdm", "qol", "bfconfig", "backpack"]];
    for without in loads {
        for services in [Services::default(), services.clone(), Services { list: services.list[..1].to_vec(), ..services.clone() }] {
            let mut h = Home { services, ..installed() };
            h.parts.list.retain(|p| !without.contains(&&*p.id));
            let mut next: Vec<_> = sections::of(&h).into_iter().map(|(_, place, at)| (place, at)).collect();
            let mut done = vec![];
            while let Some((place, at)) = next.pop().filter(|_| done.len() < 200) {
                if done.contains(&(place, at)) {
                    continue;
                }
                done.push((place, at));
                assert_eq!(stands(&h, (place, at)), None, "without {without:?}: {place:?} {at}");
                let page = page(&h, &nav(place, at));
                let is_short = page.rows.len() < 2 && !page.waits;
                let is_list = ![Place::Service, Place::Background, Place::Status, Place::About, Place::Power, Place::Drone, Place::Sharing].contains(&place);
                assert!(!(is_short && is_list), "without {without:?}: {place:?} {at} has {} rows", page.rows.len());
                for row in &page.rows {
                    match press(&h, &nav(place, at), row.id, Key::Ok)[..] {
                        [Wish::Enter(place, at)] => next.push((place, at)),
                        [Wish::OpenPart(i)] => next.push((Place::Part, i)),
                        _ => {}
                    }
                }
            }
            assert!(done.len() > 6 && done.len() < 200, "{}", done.len());
        }
    }
}
