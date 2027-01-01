use home_ui::Key;

use super::*;
use crate::field::{Field, Kind};
use crate::home::Nav;
use crate::list::{page, press};
use crate::sections;
use crate::services::{Login, Phase};

fn row(id: &str, label: &str, state: &str, value: &str) -> ServiceRow {
    ServiceRow { id: id.into(), label: label.into(), state: state.into(), value: value.into(), ..ServiceRow::default() }
}

fn of(id: &str, name: &str, rows: Vec<ServiceRow>) -> Service {
    Service { id: id.into(), name: name.into(), phase: Phase::On, rows, ..Service::default() }
}

fn home() -> Home<'static> {
    let access = |key: &str, label: &str| Field { kind: Kind::Choice, key: key.into(), label: label.into(), value: "With password".into(), ..Field::default() };
    let sharing = Service { follows: true, fields: vec![access("view", "Goggles view"), access("feed", "Drone view")], ..of(SHARE, "Sharing", vec![]) };
    let web = vec![
        row("address0", "Wi-Fi address", "", "http://192.0.2.9"),
        row("state-view", "Goggles view", "1 viewer", ""),
        row("state-feed", "Drone view", "No receiver", ""),
        row("viewer.7", "Browser", "Goggles view, 192.0.2.7", "3 min"),
    ];
    let list = vec![
        of("network", "Wi-Fi", vec![]),
        of(BROWSER, "Web page", web),
        of(TV, "Screen mirroring to TV", vec![]),
        sharing,
        of("smbshare", "SMB share", vec![]),
    ];
    Home { services: Services { list, seen: true, there: true, ..Services::default() }, ..Home::default() }
}

fn at(place: Place, at: usize) -> Nav {
    Nav { place, at, ..Nav::default() }
}

fn labels(h: &Home, nav: &Nav) -> Vec<String> {
    page(h, nav).rows.iter().map(|r| r.label.as_deref().unwrap_or("").to_owned()).collect()
}

#[test]
fn all_about_sharing_is_one_section_and_nothing_twice() {
    let h = home();
    let all = sections::of(&h);
    let i = all.iter().position(|s| s.0 == TITLE).expect("a section");
    assert_eq!((&*all[i - 1].0, all[i].1, all[i].2), ("Network", Place::Service, 3));
    let shown = page(&h, &at(Place::Service, 3));
    assert_eq!(shown.title, TITLE);
    assert_eq!(labels(&h, &at(Place::Service, 3)), ["Goggles view", "Drone view", "Browser", "Web page", "Screen mirroring to TV"]);
    let states: Vec<_> = shown.rows.iter().take(3).map(|r| (&*r.state, &*r.value)).collect();
    assert_eq!(states, [("1 viewer", "With password"), ("No receiver", "With password"), ("Goggles view, 192.0.2.7", "3 min")]);
    assert_eq!(labels(&h, &at(Place::Sharing, 0)), ["Wi-Fi", "SMB share"], "no longer in Network");
    assert_eq!(labels(&h, &at(Place::Service, 1)), ["Web page", "Wi-Fi address"], "who watches is said here only");
}

#[test]
fn a_press_ends_a_viewer_or_opens_the_page() {
    let h = home();
    let nav = at(Place::Service, 3);
    let id = |label: &str| page(&h, &nav).rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap().id;
    assert_eq!(press(&h, &nav, id("Browser"), Key::Ok), [Wish::Unwatch("viewer.7".into())]);
    assert_eq!(press(&h, &nav, id("Browser"), Key::Right), []);
    assert_eq!(press(&h, &nav, id("Web page"), Key::Ok), [Wish::Enter(Place::Service, 1)]);
    assert_eq!(press(&h, &nav, id("Screen mirroring to TV"), Key::Ok), [Wish::Enter(Place::Service, 2)]);
}

#[test]
fn who_may_download_is_said_here_too() {
    let mut h = home();
    let said = |h: &Home| page(h, &at(Place::Service, 3)).rows.iter().find(|r| r.label.as_deref() == Some("Web page")).unwrap().state.to_string();
    assert_eq!(said(&h), "");
    h.services.list[1].rows.push(row(downloads::OPEN, "Recordings", "No password", ""));
    assert_eq!(said(&h), "No password, GPS included", "nobody has looked");
    h.card.no_positions = true;
    assert_eq!(said(&h), "No password");
}

#[test]
fn without_a_password_the_page_says_so() {
    let mut h = home();
    let note = |h: &Home| page(h, &at(Place::Service, 3)).note.to_string();
    h.services.login = Some(Login { has_password: true, ..Login::default() });
    assert_ne!(note(&h), NO_PASSWORD);
    h.services.login = Some(Login::default());
    assert_eq!(note(&h), NO_PASSWORD);
}

/// Without "Sharing" there is no such page: the others stay in Network
#[test]
fn a_package_without_it() {
    let mut h = home();
    h.services.list.remove(3);
    assert!(sections::of(&h).iter().all(|s| s.0 != TITLE));
    assert_eq!(labels(&h, &at(Place::Sharing, 0)), ["Wi-Fi", "Web page", "Screen mirroring to TV", "SMB share"]);
}

/// In a browser a guest sees that somebody watches, but nobody's address, and types the password to end one
#[test]
fn a_guest_sees_no_address_and_ends_nobody_without_the_password() {
    use crate::web::{show, May};
    let of = |is_guest| show(&Home { is_guest, ..home() }, May::Change, Place::Service, 3, "");
    let (known, guest) = (of(false), of(true));
    assert!(known.contains("192.0.2.7") && known.contains("\"press\":\"End\""), "{known}");
    assert!(!guest.contains("192.0.2.7") && guest.contains("\"sure\":1,\"press\":\"End\"") && guest.contains("Browser"), "{guest}");
}

/// Two presses, or one just when somebody leaves by himself: nobody else is ended
#[test]
fn a_press_never_ends_the_next_one() {
    let mut h = home();
    h.services.list[1].rows.push(row("viewer.9", "Player", "Goggles view, 192.0.2.9", "< 1 min"));
    let id = WATCHES + 7;
    let mut nav = Nav { sel: 2, held: Some((Place::Service, id)), ..at(Place::Service, 3) };
    assert_eq!(crate::list::key(&h, &mut nav, Key::Ok), [Wish::Unwatch("viewer.7".into())]);
    h.services.list[1].rows.retain(|r| r.id != "viewer.7");
    // not drawn yet
    let mut now = Nav { sel: 2, held: Some((Place::Service, id)), ..at(Place::Service, 3) };
    assert_eq!(crate::list::key(&h, &mut now, Key::Ok), []);
    // and drawn
    assert_eq!(crate::list::tells(&h, &Nav { sel: 2, held: Some((Place::Service, id)), ..at(Place::Service, 3) }).1, "Web page");
}
