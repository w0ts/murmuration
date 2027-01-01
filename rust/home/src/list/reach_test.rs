//! Every setting of what is installed is on one page of Settings, and on one only. It goes through the pages as the joystick does:
//! from each section into every row, and notes which setting a row changes.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::*;
use crate::channels::Source;
use crate::field::{Field, Kind};
use crate::fpvos::power::tests::linked;
use crate::home::Typed;
use crate::parts::{Part, Parts};
use crate::readings::{Reading, What};
use crate::receiver_pages::source_of;
use crate::rows::Row;
use crate::settings::is_left_out;

/// As it is installed in the simulator: with the settings of the real parts
pub(crate) fn installed() -> Home<'static> {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/home/sim/installed");
    let text = |name: &str| std::fs::read_to_string(folder.join(name)).unwrap();
    let mut parts = Parts::read(&text("index"), &text("settings"), &text("menu"), |_| true);
    // a session of fpvOS runs: without one its two rows have nothing to choose
    let fpvos = parts.list.iter_mut().find(|p| p.id == "fpvos").unwrap();
    fpvos.holds(linked("0a1b2c3d", 201, 20));
    Home { parts, plugins: crate::plugins::tests::some(), ..Home::default() }
}

/// The page and the row
type Rows = BTreeSet<(i32, usize, i32)>;

/// Every page that the joystick comes to from the sections, once
pub(crate) fn walk(h: &Home, mut on_row: impl FnMut(&Nav, &Row, &[Wish])) {
    let mut seen = BTreeSet::new();
    let mut next: VecDeque<(Place, usize)> = sections::of(h).into_iter().map(|(_, place, at)| (place, at)).collect();
    while let Some((place, at)) = next.pop_front() {
        if !seen.insert((place as i32, at)) {
            continue;
        }
        let nav = Nav { place, at, ..Nav::default() };
        for row in page(h, &nav).rows {
            for key in [Key::Right, Key::Ok] {
                let wishes = press(h, &nav, row.id, key);
                match &wishes[..] {
                    [Wish::Enter(place, at)] => next.push_back((*place, *at)),
                    [Wish::OpenPart(i)] => next.push_back((Place::Part, *i)),
                    _ => {}
                }
                on_row(&nav, &row, &wishes);
            }
        }
    }
}

/// Which rows change it, by part and key
fn found(h: &Home) -> BTreeMap<(usize, String), Rows> {
    let mut all = BTreeMap::<_, Rows>::new();
    walk(h, |nav, row, wishes| {
        let here = (nav.place as i32, nav.at, row.id);
        match wishes {
            [Wish::Set(part, values)] => values.iter().for_each(|(key, _)| _ = all.entry((*part, key.clone())).or_default().insert(here)),
            [Wish::Type { key, typed: Typed::Part(part), .. }] => _ = all.entry((*part, key.clone())).or_default().insert(here),
            _ => {}
        }
    });
    all
}

fn assert_once(h: &Home) {
    let found = found(h);
    for (at, p) in h.parts.list.iter().enumerate() {
        for f in &p.fields {
            // one that waits for another setting has no row while that one is not so
            let only = f.only.iter().filter(|o| o.key != "ui_mode").cloned().collect();
            let waits = !Field { only, ..f.clone() }.is_shown(&p.fields);
            let rows = found.get(&(at, f.key.clone())).map_or(0, BTreeSet::len);
            let wanted = usize::from(!is_left_out(p, f) && !waits);
            assert_eq!(rows, wanted, "{} {}: {:?}", p.id, f.key, found.get(&(at, f.key.clone())));
        }
    }
}

#[test]
fn every_setting_is_there_once() {
    let h = installed();
    let sources: Vec<_> = h.parts.list.iter().filter_map(source_of).collect();
    assert_eq!(sources, [Source::Analog, Source::Fpvos, Source::Hdzero]);
    assert_once(&h);
}

/// Left is the way back to the sections. As the first key it is that on every row, also on one that it changes later
#[test]
fn left_on_the_way_in_changes_nothing() {
    let h = installed();
    let mut turn = vec![];
    for (name, place, at) in sections::of(&h) {
        for way_in in [Key::Right, Key::Ok] {
            let list = Nav { place, at, rail: true, ..Nav::default() };
            let mut nav = list.clone();
            assert_eq!((key(&h, &mut nav, way_in), nav.rail), (vec![], false), "{name}");
            let turns = page(&h, &nav).rows.first().is_some_and(|r| r.turns);
            assert_eq!(make(&h, &mut nav).hint.starts_with("Right: change. Left or Back"), turns, "{name}");
            let mut other = nav.clone();
            assert_eq!((key(&h, &mut nav, Key::Left), &nav), (vec![], &list), "{name}");
            if !turns {
                continue;
            }
            turn.push(name.clone());
            // after any other key it changes the row, on the same row, too
            assert_eq!((key(&h, &mut other, Key::Up), other.sel), (vec![], 0), "{name}");
            assert!(make(&h, &mut other).hint.starts_with("Left, Right: change."), "{name}");
            assert!(!key(&h, &mut other, Key::Left).is_empty() && !other.rail, "{name}");
        }
    }
    assert_eq!(turn, ["Recordings", "Recordings"]);
}

/// What Home keeps itself is no part's setting: each has one page, too. And the OSD is a page of Receivers, no section
#[test]
fn what_home_keeps_is_there_once() {
    let h = installed();
    let (mut hold, mut record, mut signs) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    walk(&h, |nav, row, wishes| match wishes {
        [Wish::Keep(f)] if f.hold != h.fleet.hold => _ = hold.insert((nav.place as i32, row.label.as_deref().unwrap_or_default().to_owned())),
        [Wish::Keep(f)] if f.record.all != h.fleet.record.all => _ = record.insert((nav.place as i32, row.label.as_deref().unwrap_or_default().to_owned())),
        [Wish::KeepOsd(set)] if set.all != h.osd.all => _ = signs.insert((nav.place as i32, nav.at)),
        _ => {}
    });
    assert_eq!(hold.into_iter().collect::<Vec<_>>(), [(Place::General as i32, "Hold Back: stop receiver".to_owned())]);
    assert_eq!(
        record.into_iter().collect::<Vec<_>>(),
        [Place::Receivers, Place::Group].map(|place| (place as i32, "Auto-record, all receivers".to_owned())),
        "one value, in two places"
    );
    assert_eq!(signs.into_iter().collect::<Vec<_>>(), [(Place::Osd as i32, 0)]);
    let names: Vec<_> = sections::of(&h).into_iter().map(|s| s.0).collect();
    // with something for a drone installed, or without
    let drone = crate::settings::has_drone(&h.parts, &h.services).then_some("Drone Setup");
    let wanted: Vec<_> = ["Status", "Receivers", "Network", "Recordings"].into_iter().chain(drone).chain(["General", "Power"]).collect();
    assert_eq!(names, wanted);
    assert!([Place::Osd, Place::New].iter().all(|place| !sections::is_one(&Nav { place: *place, base: 1, depth: 1, ..Nav::default() })));
}

/// Every page below the sections has a row that leads to it, and the logs have one whether there is an error or not
#[test]
fn every_page_has_its_way() {
    let h = installed();
    let (mut found, mut logs) = (BTreeSet::new(), BTreeSet::new());
    walk(&h, |nav, row, wishes| {
        found.insert(nav.place as i32);
        match wishes {
            [Wish::Enter(place, _)] => _ = found.insert(*place as i32),
            [Wish::OpenLog { .. }] => _ = logs.insert((nav.place as i32, row.label.as_deref().unwrap_or_default().to_owned())),
            _ => {}
        }
    });
    let wanted = [Place::Receivers, Place::Sharing, Place::Group, Place::General, Place::Power, Place::Osd, Place::Background, Place::Part];
    for place in wanted.into_iter().chain([Place::System, Place::About, Place::Advanced, Place::Plugins]) {
        assert!(found.contains(&(place as i32)), "nothing leads to {place:?}");
    }
    assert!(logs.contains(&(Place::General as i32, "Logs".to_owned())), "{logs:?}");
}

/// Of a plugin that Home was never told about, and one that a known part has from now on
#[test]
fn what_is_new_does_not_vanish() {
    let mut h = installed();
    let new = |key: &str| Field { kind: Kind::Switch, key: key.into(), label: key.into(), value: "on".into(), live: true, ..Field::default() };
    h.parts.list.iter_mut().for_each(|p| p.fields.push(new("brand_new")));
    h.parts.list.push(Part { id: "stranger".into(), name: "Stranger".into(), fields: vec![new("a"), new("b")], ..Part::default() });
    assert_once(&h);
}

/// Status says each reading, that of the system's storage once it is nearly full; and no other page says it again
#[test]
fn every_reading_is_on_status_once() {
    let value = |what: What| format!("<{}>", what as usize);
    let percent = |what: What| match what {
        What::Swap => Some(77),
        What::Vendor => Some(80),
        _ => None,
    };
    let of = |what: &What| Reading { value: value(*what), percent: percent(*what), fills: *what == What::Vendor, ..Reading::default() };
    let mut h = Home { readings: What::ALL.iter().map(of).collect(), ..installed() };
    (h.parts.known, h.parts.version, h.health.boot) = (true, "<version>".into(), "<boot>".into());
    let (mut status, mut elsewhere) = (BTreeSet::new(), BTreeSet::new());
    walk(&h, |nav, row, _| {
        let text = format!("{} {} {}", row.label.as_deref().unwrap_or_default(), row.help, row.value);
        if nav.place == Place::Status {
            status.insert(text)
        } else {
            elsewhere.insert(text)
        };
    });
    let status: Vec<String> = status.into_iter().chain(crate::board::texts(&h)).collect();
    let elsewhere: Vec<String> = elsewhere.into_iter().collect();
    let times = |all: &[String], what: &str| all.iter().filter(|text| text.contains(what)).count();
    let swap = "77%".to_string();
    let wanted = What::ALL.map(|what| if what == What::Swap { swap.clone() } else { value(what) });
    for what in wanted.iter().map(String::as_str).chain(["<version>", "<boot>"]) {
        assert_eq!((times(&status, what), times(&elsewhere, what)), (1, 0), "{what}: {status:#?}");
    }
    for label in ["CPU", "Radio temp", "Uptime", "Version", "Fan ", "Memory", "Storage", "Last boot", "Battery temp"] {
        let again: Vec<_> = elsewhere.iter().filter(|text| text.starts_with(label)).collect();
        assert!(again.is_empty(), "{again:#?}");
    }
}

#[test]
fn a_row_that_turns_says_so_on_every_page() {
    let h = installed();
    let mut seen = [0, 0];
    walk(&h, |nav, row, _| {
        let mut nav = Nav { rail: false, ..nav.clone() };
        let sel = page(&h, &nav).rows.iter().position(|r| r.id == row.id).unwrap_or(0);
        nav.sel = sel;
        let made = make(&h, &mut nav);
        if made.rows.get(sel).is_some_and(|r| r.id == row.id) {
            seen[usize::from(row.turns)] += 1;
            assert_eq!(made.hint.starts_with("Left, Right: change. "), row.turns, "{:?}: {:?}", nav.place, row.label);
        }
    });
    assert!(seen.iter().all(|n| *n > 9), "{seen:?}");
}
