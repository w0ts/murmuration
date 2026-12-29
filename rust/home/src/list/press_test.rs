//! The foot names the press of every row that does something: on every page of rows, with everything on it.

use std::collections::BTreeSet;

use super::reach_test::installed;
use super::*;
use crate::cable_card::Shown;
use crate::clips::Clip;
use crate::field::{Field, Kind};
use crate::fleet::parse;
use crate::home::Search;
use crate::recordings::Card;
use crate::rows::Row;
use crate::services::{Phase, Service, ServiceRow, Services};

fn service(id: &str, fields: Vec<Field>, rows: &[(&str, &str, &str)]) -> Service {
    let row = |(id, label, value): &(&str, &str, &str)| ServiceRow {
        note: id.is_empty(),
        id: (*id).into(),
        label: (*label).into(),
        value: (*value).into(),
        // as the plugin has it: only on those that can be joined
        help: if *value == "Known" { "Press: connect. Order unchanged".into() } else { String::new() },
        ..ServiceRow::default()
    };
    Service { id: id.into(), name: id.into(), phase: Phase::On, power_on: Some(true), fields, rows: rows.iter().map(row).collect(), ..Service::default() }
}

/// Only said, though the core takes a press on them
const SAID: [&str; 8] = ["1  Attic", "3  Shed", "Old TV", "Signal", "Address", "Allow AirPlay for", "Quad, STM32F405", "P Roll"];

fn full<'a>(clips: &'a [Clip]) -> Home<'a> {
    let phrase = Field { kind: Kind::Secret, key: "bind_phrase".into(), label: "Bind phrase".into(), live: true, ..Field::default() };
    let list = vec![
        service(
            "network",
            vec![],
            &[
                ("use-1", "1  Attic", "Connected"),
                ("use-2", "2  Zed Net", "Known"),
                ("use-3", "3  Shed", "Not usable"),
                ("up", "Move Zed Net up", ""),
                ("signal", "Signal", "-50 dBm"),
            ],
        ),
        service("airdrop", vec![], &[("address0", "Address", "http://zed.local")]),
        service(
            "airplaytv",
            vec![],
            &[
                ("tv:1", "Attic TV", "Showing"),
                ("tv:2", "Old TV", "Not supported"),
                ("stop", "Stop", ""),
                ("forget", "Forget paired devices", "2"),
                ("Allow AirPlay for", "Allow AirPlay for", "Anyone"),
            ],
        ),
        service("firewall", vec![], &[("place.3", "ntpd > 10.0.0.1", "Allowed"), ("clear", "Clear the list", "")]),
        service("backpack", vec![phrase], &[("recenter", "Recenter", "")]),
        service("betaflight", vec![], &[("about", "Quad, STM32F405", "16.20 V"), ("vtx", "VTX", "R5"), ("item.0", "P Roll", "45 > 50"), ("yes", "Write", "")]),
    ];
    let mut h = Home {
        fleet: parse("craft=analog|R5|robin 6\ncraft=none||mini\n"),
        craft: Some(1),
        services: Services { list, seen: true, there: true, ..Services::default() },
        card: Card { clips, total: 1, ..Card::default() },
        cable_card: Shown { can_give: true, ..Shown::default() },
        radios: vec![1],
        search: Search { able: true, possible: true, ..Search::default() },
        ..installed()
    };
    h.draft = h.fleet.crafts.first().cloned();
    h
}

/// Every row of every page of rows: where, the row, what the foot says of it
fn on_all(h: &Home, mut each: impl FnMut(&Nav, &Row, &str)) {
    for place in Place::LISTS {
        for at in 0..h.parts.list.len().max(12) {
            let nav = Nav { place, at, ..Nav::default() };
            for (sel, row) in page(h, &nav).rows.iter().enumerate() {
                let made = make(h, &mut Nav { sel, ..nav.clone() });
                each(&nav, row, &made.hint);
            }
        }
    }
}

#[test]
fn every_press_is_named() {
    let clips = [Clip { name: "OFDM_1.cells".into(), when: 1, bytes: 1, parts: 1 }];
    let h = full(&clips);
    let (mut named, mut silent) = (BTreeSet::new(), BTreeSet::new());
    on_all(&h, |nav, row, hint| {
        let label = row.label.as_deref().unwrap_or_default();
        let does = !press(&h, nav, row.id, Key::Ok).is_empty();
        let says = [hint, &row.help, &row.state].iter().any(|text| text.contains("Press: ")) || row.turns && hint.contains("hange. ");
        if says {
            named.insert((nav.place as i32, label.to_owned()));
        } else if does && !SAID.contains(&label) {
            silent.insert((nav.place as i32, label.to_owned()));
        }
        assert!(does || !hint.contains("Press: "), "{label}: {hint}");
        assert!(!SAID.contains(&label) || !says, "{label}: {hint}");
    });
    // the one on top cannot go higher
    assert_eq!(silent.into_iter().collect::<Vec<_>>(), [], "a press without its name");
    assert!(named.len() > 90, "{}", named.len());
}

#[test]
fn in_the_words_of_the_other_rows() {
    let clips = [Clip { name: "OFDM_1.cells".into(), when: 1, bytes: 1, parts: 1 }];
    let h = full(&clips);
    let mut all = BTreeSet::new();
    on_all(&h, |_, row, hint| _ = all.insert((row.label.as_deref().unwrap_or_default().to_owned(), hint.to_owned())));
    for (label, hint) in [
        ("Search for fpvOS", "Press: search. Back: return."),
        ("Bind phrase", "Press: edit. Back: return."),
        ("Pair", "Press: open. Back: return."),
        ("Pair radio", "Press: pair. Back: return."),
        ("New key", "Press: replace. Back: return."),
        ("Recordings", "Press: open. Back: return."),
        ("Attic TV", "Press: select. Back: return."),
        ("Move to top", "Press: move. Back: return."),
        ("Name", "Press: edit. Back: return."),
        ("Cancel", "Press: cancel. Back: return."),
        ("Display", "Press: open. Left or Back: sections."),
        ("Restart", "Press: select. Left or Back: sections."),
    ] {
        assert!(all.contains(&(label.to_owned(), hint.to_owned())), "{label}: {:?}", all.iter().filter(|(l, _)| l == label).collect::<Vec<_>>());
    }
}

/// A background is chosen on a page of its own, and Right changes it, too
#[test]
fn a_row_with_two_ways() {
    let h = installed();
    let nav = Nav { place: Place::Group, at: 0, ..Nav::default() };
    let sel = page(&h, &nav).rows.iter().position(|r| press(&h, &nav, r.id, Key::Ok) == [Wish::Enter(Place::Background, 0)]).unwrap();
    assert_eq!(make(&h, &mut Nav { sel, ..nav }).hint, "Left, Right: change. Press: open. Back: return.");
}
