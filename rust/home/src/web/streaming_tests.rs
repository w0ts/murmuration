use super::super::json_tests::is_json;
use super::*;
use crate::field::tests::choice;
use crate::services::{Phase, ServiceRow, Services};

const MODES: [&str; 3] = ["Off", "With password", "Open"];

fn of(id: &str, fields: Vec<crate::field::Field>, rows: &[(&str, &str, &str)]) -> Service {
    let row =
        |(id, label, value): &(&str, &str, &str)| ServiceRow { id: (*id).into(), label: (*label).into(), value: (*value).into(), ..ServiceRow::default() };
    Service { id: id.into(), name: id.into(), phase: Phase::On, fields, rows: rows.iter().map(row).collect(), ..Service::default() }
}

/// 0 another one, 1 the TVs, 2 sharing
fn home() -> Home<'static> {
    let tvs = [("stop", "Stop", ""), ("tv:a", "Den", "Mac"), ("tv:b", "Old", "Not supported"), ("forget", "Forget paired devices", "1")];
    let sharing = Service { follows: true, ..of("share", vec![choice("view", "With password", &MODES)], &[("new", "New link", "")]) };
    let list = vec![of("airplay", vec![choice("size", "a", &["a", "b", "c"])], &[]), of("airplaytv", vec![], &tvs), sharing];
    Home { services: Services { list, seen: true, there: true, ..Services::default() }, ..Home::default() }
}

fn show(h: &Home, place: Place, at: usize, said: &str) -> String {
    super::show(h, May::Change, place, at, said)
}

fn seen<'t>(h: &'t Home, at: usize, label: &'t str) -> Seen<'t> {
    let page = page(h, Place::Service, at);
    let id = page.rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}")).id;
    let value = page.rows.iter().find(|r| r.id == id).map_or(String::new(), |r| r.value.to_string());
    Seen { id, label, value: String::leak(value), mark: None }
}

#[test]
fn one_of_three_at_once() {
    let h = home();
    let choose = |may, at, label, to| chosen(&h, may, Place::Service, at, seen(&h, at, label), to);
    for to in MODES {
        let done = choose(May::Sure, 2, "view", to);
        assert!(matches!(done.as_deref(), Ok([Wish::Ask { what: "set", a, b }]) if a == "view" && b == to), "{done:?}");
    }
    assert_eq!(choose(May::Change, 2, "view", "Open"), Err("Password required"), "as in Settings");
    assert_eq!(choose(May::Read, 2, "view", "Open"), Err("Not now"));
    assert_eq!(choose(May::Sure, 2, "view", "Everybody"), Err("No such choice"));
    assert_eq!(choose(May::Sure, 2, "New link", "Open"), Err("No such choice"));
    let old = Seen { value: "Off", ..seen(&h, 2, "view") };
    assert_eq!(chosen(&h, May::Sure, Place::Service, 2, old, "Open"), Err(CHANGED));
}

#[test]
fn the_request() {
    let place = Place::Service as i32;
    let text = format!("sure\nchoose\n{place}\n2\n10\nview\nOff\nOpen");
    let row = Seen { id: 10, label: "view", value: "Off", mark: None };
    let what = What::Choose { place: Place::Service, at: 2, seen: row, to: "Open" };
    assert_eq!(parse(&text), Some(Request { may: May::Sure, is_guest: false, what }));
    assert_eq!((parse(&format!("{text}\nx")), parse("read\nservice")), (None, None));
    assert_eq!(parse("beside\nservice\nshare"), Some(Request { may: May::Beside, is_guest: false, what: What::Of("share") }));
    // the web server says it, before what the browser wants: said again it is nothing
    assert_eq!(parse("beside\nguest\nservice\nshare"), Some(Request { may: May::Beside, is_guest: true, what: What::Of("share") }));
    assert_eq!(parse("beside\nguest\nguest\nservice\nshare"), None);
    assert_eq!(parse("beside sure\nfirst").unwrap().may, May::BesideSure);
}

#[test]
fn the_pages_of_streaming() {
    let h = home();
    let at = |id| page_of(&h, id);
    assert_eq!((at("share"), at("airplaytv"), at("airplay"), at("x")), (Some((Place::Service, 2)), Some((Place::Service, 1)), None, None));
    // not in this package, then in it
    assert_eq!((at("screencast"), at("airdrop")), (None, None));
    let mut h = home();
    h.services.list.extend(["screencast", "airdrop"].map(|id| of(id, vec![], &[])));
    assert_eq!(["screencast", "airdrop"].map(|id| page_of(&h, id)), [Some((Place::Service, 3)), Some((Place::Service, 4))]);
}

/// The page has their rows with the rights that Settings gives, and no more: a guest changes nothing of the web page without the password
#[test]
fn a_guest_gets_no_more_there_than_in_settings() {
    let mut h = home();
    h.services.list.push(of("airdrop", vec![choice("remote", "Off", &["Off", "On"])], &[]));
    h.is_guest = true;
    let (place, at) = page_of(&h, "airdrop").unwrap();
    for (label, key) in [("remote", Key::Right), ("airdrop", Key::Right)] {
        assert_eq!(wishes(&h, May::Change, place, at, seen(&h, at, label), key), Err("Log in to change"), "{label}");
        assert_eq!(wishes(&h, May::Kept, place, at, seen(&h, at, label), key), Err("Password required"), "{label}");
    }
    let said = show(&h, place, at, "");
    assert!(is_json(&said) && said.matches("\"sure\":1").count() == said.matches("\"turn\":1").count(), "{said}");
}

/// A receiver locks no page. What was not settled counts for nothing
#[test]
fn beside_a_receiver() {
    let h = home();
    let all = [May::Read, May::Beside, May::BesideSure, May::BesideKept, May::BesideProven, May::Change, May::Sure, May::Kept, May::Proven];
    let on_the_ground = [May::Read, May::Change, May::Sure, May::Kept, May::Proven, May::Change, May::Sure, May::Kept, May::Proven];
    assert_eq!(all.map(settled), on_the_ground);
    assert_eq!(parse("beside kept\nfirst").unwrap().may, May::BesideKept);
    assert_eq!(parse("beside proven\nfirst").unwrap().may, May::BesideProven);
    let says = |may| super::show(&h, may, Place::Service, 0, "").contains("\"beside\":true");
    assert_eq!([May::Read, May::Change, May::Sure].map(says), [false, true, true]);
    for may in [May::Beside, May::BesideSure, May::BesideKept, May::BesideProven] {
        assert_eq!(chosen(&h, may, Place::Service, 2, seen(&h, 2, "view"), "Open"), Err("Not now"), "{may:?}");
    }
}

#[test]
fn a_tv_is_chosen_and_stopped() {
    let h = home();
    let press = |label| wishes(&h, May::Sure, Place::Service, 1, seen(&h, 1, label), Key::Ok);
    assert_eq!(wishes(&h, May::Change, Place::Service, 1, seen(&h, 1, "Den"), Key::Ok), Err("Password required"));
    for (label, id) in [("Den", "tv:a"), ("Stop", "stop")] {
        let done = press(label);
        assert!(matches!(done.as_deref(), Ok([Wish::Ask { what: "press", a, .. }]) if a == id), "{done:?}");
    }
    assert_eq!((press("Old"), press("Forget paired devices").is_ok()), (Err(CHANGED), true));
    let said = show(&h, Place::Service, 1, "");
    assert!(is_json(&said) && said.contains("\"press\":\"Stop\"") && said.matches("\"press\":\"Select\"").count() == 2, "{said}");
}

/// Nothing of the TVs without the password, which is typed for each change. All else is as before
#[test]
fn a_guest_types_the_password_for_a_tv() {
    let mut h = home();
    h.services.list[1].fields = vec![choice("picture", "Video feed", &["Whole goggles view", "Video feed"])];
    let press = |h: &Home, at, label, key| wishes(h, May::Sure, Place::Service, at, seen(h, at, label), key);
    let choose = |h: &Home| chosen(h, May::Sure, Place::Service, 1, seen(h, 1, "picture"), "Goggles view");
    let all = [("Den", Key::Ok), ("Stop", Key::Ok), ("picture", Key::Right), ("airplaytv", Key::Right)];
    assert!(all.iter().all(|(label, key)| press(&h, 1, label, *key).is_ok()) && choose(&h).is_ok());
    h.is_guest = true;
    for (label, key) in all {
        assert_eq!(press(&h, 1, label, key), Err("Log in to change"), "{label}");
        let with = |may| wishes(&h, may, Place::Service, 1, seen(&h, 1, label), key);
        assert!(with(May::Kept) == Err("Password required") && with(May::Proven).is_ok(), "{label}");
    }
    assert_eq!(choose(&h), Err("Log in to change"));
    assert!(chosen(&h, May::Proven, Place::Service, 1, seen(&h, 1, "picture"), "Goggles view").is_ok());
    let said = show(&h, Place::Service, 1, "");
    let count = |what: &str| said.matches(what).count();
    assert!(is_json(&said) && count("\"sure\":1") == count("\"press\":") + count("\"turn\":") && count("\"turn\":") == 2, "{said}");
    assert_eq!((count("\"once\""), count("\"off\"")), (0, 0), "{said}");
    assert!(press(&h, 2, "view", Key::Right).is_err() && press(&h, 0, "size", Key::Right).is_ok());
}

/// 2: an option is chosen by the word that is shown, and stored as ever
#[test]
fn a_choice_with_another_word() {
    let mut h = home();
    h.services.list[1].fields = vec![choice("picture", "Video feed", &["Whole goggles view", "Video feed"])];
    let said = show(&h, Place::Service, 1, "");
    assert!(said.contains("\"value\":\"Drone view\"") && said.contains("\"choices\":[\"Goggles view\",\"Drone view\"]"), "{said}");
    let done = chosen(&h, May::Sure, Place::Service, 1, seen(&h, 1, "picture"), "Goggles view");
    assert!(matches!(done.as_deref(), Ok([Wish::Ask { what: "set", b, .. }]) if b == "Whole goggles view"), "{done:?}");
}

#[test]
fn the_choices_are_said() {
    let said = show(&home(), Place::Service, 2, "");
    assert!(is_json(&said) && said.contains("\"choices\":[\"Off\",\"With password\",\"Open\"]"), "{said}");
}
