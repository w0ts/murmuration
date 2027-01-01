//! A receiver may be left out of what is loaded. Its drones are not shown then; they stay in the list, each in its place.

use home_ui::Key;

use crate::channels::Source;
use crate::first::{self, Focus, Line};
use crate::fleet::{parse, Fleet};
use crate::home::{Home, Nav, Place, Wish};
use crate::list;
use crate::list::reach_test::installed;
use crate::web;

const LIST: &str = "craft=fpvos|CH 15|Martin\npaired=1|0|b2\ncraft=analog|R5|quad\ncraft=open_ofdm|L4|whoop\ncraft=none||mini\n\
                    craft=fpvos|CH 23|Merlin\npicture=0123456789abcdef\ncraft=analog|R1|wing\n";
/// What is left out, by its part, and the drones that are seen then
const CASES: [(&[&str], &[usize]); 5] = [
    (&[], &[0, 1, 2, 3, 4, 5]),
    (&["fpvos"], &[1, 2, 3, 5]),
    (&["open_ofdm"], &[0, 1, 3, 4, 5]),
    (&["analog"], &[0, 2, 3, 4]),
    (&["analog", "fpvos", "open_ofdm"], &[3]),
];

fn without(missing: &[&str]) -> Home<'static> {
    let mut h = Home { fleet: parse(LIST), ..installed() };
    h.parts.list.retain(|p| !missing.contains(&&*p.id));
    h
}

fn names(fleet: &Fleet) -> Vec<&str> {
    fleet.crafts.iter().map(|c| &*c.name).collect()
}

fn on(at: usize) -> Focus {
    Focus { line: Line::Craft, at, ..Focus::default() }
}

fn kept(wishes: &[Wish]) -> Fleet {
    wishes.iter().find_map(|w| if let Wish::Keep(f) = w { Some((**f).clone()) } else { None }).unwrap_or_else(|| panic!("{wishes:?}"))
}

/// Those whose receiver is missing are as they were, each in its place
fn assert_untouched(h: &Home, now: &Fleet, seen: &[usize]) {
    for (i, c) in h.fleet.crafts.iter().enumerate().filter(|(i, _)| !seen.contains(i)) {
        assert_eq!(now.crafts.get(i), Some(c), "{:?}", names(now));
    }
}

#[test]
fn on_the_first_page_and_its_web_page() {
    for (missing, seen) in CASES {
        let h = without(missing);
        let all = names(&h.fleet);
        let page = web::show(&h, web::May::Sure, Place::Home, 0, "");
        assert_eq!(first::tells(&h, on(0)).1, seen.len() + 1, "{missing:?}: and the plus");
        for (at, i) in seen.iter().enumerate() {
            assert_eq!(first::tells(&h, on(at)).0, all[*i]);
            assert_eq!(first::open(&h, on(at)), Wish::Start(h.fleet.crafts[*i].clone()));
            // what is behind the tile is about the same one
            assert_eq!(first::held(&h, on(at)), [Wish::Enter(Place::Tile, *i)]);
            assert_eq!(list::page(&h, &Nav { place: Place::Tile, at: *i, ..Nav::default() }).title, all[*i]);
        }
        assert_eq!(first::open(&h, on(seen.len())), Wish::Go(Place::New, 0));
        for (i, name) in all.iter().enumerate() {
            assert_eq!(page.contains(&format!("\"{name}\"")), seen.contains(&i), "{missing:?} {name}: {page}");
        }
    }
}

/// An address that somebody kept, or a page that was open
#[test]
fn no_page_about_one_that_is_not_shown() {
    for (missing, seen) in CASES {
        for i in (0..6).filter(|i| !seen.contains(i)) {
            let h = Home { craft: Some(i), ..without(missing) };
            for place in [Place::Craft, Place::Delete, Place::Picture, Place::Tile] {
                let nav = Nav { place, at: i, ..Nav::default() };
                let page = list::page(&h, &nav);
                assert!(page.rows.is_empty() && page.title == "Not available", "{missing:?} {i} {place:?}: {}", page.title);
                for (id, key) in (0..30).flat_map(|id| [Key::Ok, Key::Left, Key::Right].map(|key| (id, key))) {
                    assert_eq!(list::press(&h, &nav, id, key), [], "{place:?} {id}");
                }
            }
            for place in [Place::Channel, Place::Craft, Place::Tile, Place::Picture, Place::Delete] {
                assert!(!web::show(&h, web::May::Sure, place, i, "").contains(&h.fleet.crafts[i].name), "{place:?}");
            }
        }
    }
}

#[test]
fn moved_past_one_that_is_not_shown() {
    for (missing, seen) in CASES.into_iter().filter(|(_, seen)| seen.len() > 1) {
        let h = without(missing);
        // the first one that is seen, by one place: with the joystick, and on the web page
        let mut f = on(0);
        first::lift(&h, &mut f, seen[0]);
        assert_eq!((f.at, first::key(&h, &mut f, Key::Right)), (0, None));
        let joystick = kept(&first::key(&h, &mut f, Key::Ok).into_iter().collect::<Vec<_>>());
        let by_web = first::moved(&h, seen[0], Key::Right);
        assert_eq!((names(&joystick), by_web.last()), (names(&kept(&by_web)), Some(&Wish::About(seen[1]))));
        assert_untouched(&h, &joystick, seen);
        assert_eq!((&joystick.crafts[seen[0]], &joystick.crafts[seen[1]]), (&h.fleet.crafts[seen[1]], &h.fleet.crafts[seen[0]]));
        // and the last one to the top
        let last = seen[seen.len() - 1];
        let h = Home { craft: Some(last), ..h };
        let nav = Nav { place: Place::Craft, at: last, ..Nav::default() };
        let row = |h: &Home, label: &str| list::page(h, &nav).rows.iter().find(|r| r.label.as_deref() == Some(label)).map(|r| (r.id, r.value.to_string()));
        let (id, value) = row(&h, "Move to top").unwrap();
        let wishes = list::press(&h, &nav, id, Key::Ok);
        let top = kept(&wishes);
        assert_untouched(&h, &top, seen);
        assert_eq!((&*value, &*top.crafts[seen[0]].name, wishes.contains(&Wish::Edit(seen[0]))), ("", names(&h.fleet)[last], true));
        let h = Home { craft: Some(seen[0]), ..h };
        assert_eq!(row(&h, "Move to top").unwrap().1, "First");
    }
}

#[test]
fn changed_removed_and_added_beside_them() {
    for (missing, seen) in CASES {
        let of = |i: usize| Home { craft: Some(i), ..without(missing) };
        let press = |h: &Home, place, label: &str| {
            let nav = Nav { place, at: h.craft.unwrap_or(0), ..Nav::default() };
            let id = list::page(h, &nav).rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label}")).id;
            kept(&list::press(h, &nav, id, Key::Ok))
        };
        for i in seen {
            let h = of(*i);
            assert_untouched(&h, &press(&h, Place::Craft, "Receiver"), seen);
            let gone = press(&h, Place::Delete, "Remove");
            let rest: Vec<_> = h.fleet.crafts.iter().enumerate().filter(|(k, _)| k != i).map(|(_, c)| c.clone()).collect();
            assert_eq!(gone.crafts, rest);
        }
        let added = press(&of(seen[0]), Place::Add, "DJI");
        assert_eq!((added.crafts.len(), &added.crafts[..6]), (7, &parse(LIST).crafts[..]));
        for source in &Source::ALL[1..] {
            let is_missing = missing.contains(&source.about().id);
            let nav = Nav { place: Place::Add, ..Nav::default() };
            assert_eq!(list::press(&of(seen[0]), &nav, *source as i32 + 1, Key::Ok).is_empty(), is_missing, "{source:?}");
        }
    }
}

/// They count, as the list holds no more: the text says why it is full with fewer to be seen
#[test]
fn a_full_list_names_the_missing_receivers() {
    let list = format!("{}craft=none||a\n", LIST.replace("craft=none||mini\n", "")).repeat(2);
    for (missing, said) in [
        (&[][..], "List full"),
        (&["fpvos"], "List full, 4 hidden: fpvOS not loaded"),
        (&["open_ofdm", "fpvos"], "List full, 6 hidden: fpvOS, HDZero not loaded"),
    ] {
        let mut h = Home { fleet: parse(&list), ..without(missing) };
        assert_eq!(h.fleet.crafts.len(), 12);
        let nav = Nav { place: Place::New, ..Nav::default() };
        let state = |h: &Home, nav: &Nav, label: &str| {
            let page = list::page(h, nav);
            let row = page.rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("{label}"));
            (row.is_off, row.state.to_string())
        };
        assert_eq!(state(&h, &nav, "Manual setup"), (true, said.into()));
        // and of one that is received now
        h.receiver.running = Some(crate::fleet::Craft { source: Source::Analog, channel: "F4".into(), ..Default::default() });
        h.receiver.picture = Some(true);
        assert_eq!(state(&h, &nav, "Current drone"), (true, said.into()));
        h.draft = h.receiver.running.clone();
        assert_eq!(state(&h, &Nav { place: Place::Current, ..Nav::default() }, "Save"), (true, said.into()));
    }
}

/// Two drones with one name on the radio, and one of them is not shown: the page of the other says nothing of it
#[test]
fn a_name_on_the_radio_that_a_hidden_one_has_too() {
    let list = "craft=fpvos|CH 15|Martin\nradio=77686f6f700000000000\ncraft=analog|R5|quad\nradio=77686f6f700000000000\n";
    for (missing, said) in [(&[][..], "Same name: Martin"), (&["fpvos"], "")] {
        let h = Home { fleet: parse(list), craft: Some(1), radios: vec![1], ..without(missing) };
        let page = list::page(&h, &Nav { place: Place::Craft, ..Nav::default() });
        assert_eq!(page.rows.iter().find(|r| r.label.as_deref() == Some("Name on radio")).unwrap().state, said);
    }
}

/// Nor about the receiver itself: its tile, its channels, its OSD
#[test]
fn no_page_about_a_missing_receiver() {
    for (part, source, osd) in [("analog", Source::Analog, 1), ("open_ofdm", Source::Hdzero, 2), ("fpvos", Source::Fpvos, 3)] {
        let (there, h) = (without(&[]), without(&[part]));
        for (place, at) in [(Place::Tile, crate::tile::number(source)), (Place::Osd, osd)] {
            let nav = Nav { place, at, ..Nav::default() };
            assert!(!list::page(&there, &nav).rows.is_empty(), "{part} {place:?}");
            let page = list::page(&h, &nav);
            assert!(page.rows.is_empty() && page.title == "Not available", "{part} {place:?}: {}", page.title);
        }
        let nav = Nav { place: Place::Tile, at: crate::tile::number(source), ..Nav::default() };
        assert!((0..10).all(|id| list::press(&h, &nav, id, Key::Ok).is_empty()), "{part}");
    }
}

/// Nobody has said yet what is in the load: then none is missing. And one with a fault in its package is there
#[test]
fn not_known_or_broken_is_not_missing() {
    let mut h = without(&["fpvos", "open_ofdm", "analog"]);
    h.parts.known = false;
    assert_eq!(first::tells(&h, on(0)).1, 7);
    let mut h = without(&[]);
    // its settings could not be read
    h.parts.list.iter_mut().filter(|p| p.id == "fpvos").for_each(|p| (p.fields, p.entries) = (vec![], vec![]));
    assert_eq!(first::tells(&h, on(0)), ("Martin".into(), 7));
}

/// No page names a receiver that is not in the load, but for what the user has called something
#[test]
fn no_text_about_a_missing_receiver() {
    for (part, name) in [("fpvos", "fpvOS"), ("open_ofdm", "HDZero"), ("analog", "Analog")] {
        for backpack in [crate::auto_record::Backpack::Off, crate::auto_record::Backpack::On(None)] {
            for when in crate::auto_record::When::ALL {
                let mut h = Home { backpack, ..without(&[part]) };
                h.fleet.record.all = when;
                for (place, at) in
                    [(Place::Receivers, 0), (Place::Osd, 0), (Place::Group, 2), (Place::Add, 0), (Place::New, 0), (Place::General, 0), (Place::Home, 0)]
                {
                    let page = web::show(&h, web::May::Sure, place, at, "");
                    assert!(!page.contains(name), "{name} {place:?} {when:?}: {page}");
                }
            }
        }
    }
}
