//! Who may do what from a browser: what nobody is offered, what no guest does, and which drone was meant.

use super::rights::KEEPS;
use super::tests::{home, of_core, row, with_remote};
use super::*;
use crate::afresh::File;
use crate::fleet::Craft;
use crate::home::Nav;
use crate::list::reach_test::installed;

/// Only a computer brings Home back from it, and nobody is offered it: neither its question nor its yes, whoever asks
#[test]
fn dji_for_ever_is_no_page() {
    let h = with_remote(home(), "on");
    let press = |at: usize| crate::list::press(&h, &Nav { place: Place::Sure, at, ..Nav::default() }, 2, Key::Ok);
    for at in [0, 5, 6, 99] {
        assert!(page(&h, Place::Sure, at).rows.is_empty(), "{at}");
        assert_eq!(press(at), vec![], "{at}");
        assert!(ask_id(&h, May::Proven, Place::Sure, at, 2, "Turn off").is_err(), "{at}");
    }
    assert_eq!(crate::power::press(5, Key::Ok), vec![]);
    for at in 1..=4 {
        assert!(matches!(press(at)[..], [Wish::PowerYes(what)] if what as usize == at), "{at}");
    }
}

/// Without looking for the row first: whoever sends it says what it likes
fn ask_id(h: &Home, may: May, place: Place, at: usize, id: i32, label: &str) -> Result<Vec<Wish>, &'static str> {
    wishes(h, may, place, at, Seen { id, label, value: "", mark: pages::mark(h, place, at) }, Key::Ok)
}

/// They want a login or the cable by themselves, whatever else is asked before them
#[test]
fn what_no_guest_does() {
    use crate::power::Do;
    use crate::recordings::Wish as OfClip;
    let mut h = with_remote(home(), "on");
    for id in ["backpack", "airplaytv", "smbshare"] {
        h.services.list.push(of_core(id, vec![], &[]));
    }
    let set = |a: &str| Wish::Ask { what: "set", a: a.into(), b: "1".into() };
    let press = |a: &str| Wish::Ask { what: "press", a: a.into(), b: String::new() };
    let typed = |typed| Wish::Type { title: String::new(), text: String::new(), key: String::new(), most: 9, typed };
    let all = [
        (Place::Power, 0, Wish::Power(Do::Rescue)),
        (Place::Sure, 1, Wish::PowerYes(Do::Restart)),
        (Place::Sure, 7, Wish::PowerYes(Do::Plugins)),
        (Place::Plugins, 0, Wish::Plugin("analog".into(), false)),
        (Place::ClipDelete, 0, Wish::Card(OfClip::Delete(0))),
        (Place::Delete, 0, Wish::Keep(Box::default())),
        (Place::Craft, 0, Wish::Keep(Box::default())),
        (Place::Tile, 0, Wish::Keep(Box::default())),
        (Place::Craft, 0, typed(Typed::Name)),
        (Place::Craft, 0, typed(Typed::RadioName)),
        (Place::RadioDelete, 1, Wish::DropRadio(1)),
        (Place::RadioKey, 1, Wish::KeepKey),
        (Place::Service, 4, Wish::MakeKey(1)),
        (Place::Service, 4, set("bind_phrase")),
        (Place::Service, 4, typed(Typed::Service)),
        (Place::Tile, 0, Wish::Pair),
        (Place::Group, 2, Wish::Clear(true)),
        (Place::Region, 0, Wish::Region(None)),
        (Place::Afresh, 0, Wish::Afresh(File::Drones)),
        (Place::Service, 5, set("power_on")),
        (Place::Service, 5, press("tv:1")),
        (Place::Service, 5, press("stop")),
        (Place::Service, 5, press("forget")),
        (Place::Service, 6, set("changes")),
    ];
    for (place, at, wish) in all {
        assert!(rights::need(&h, place, at, &wish) >= May::Sure, "{place:?} {at}: {wish:?}");
    }
    // the other settings of the share, and what is none of these
    for (place, at, wish) in [(Place::Service, 6, set("power_on")), (Place::Service, 2, set("quality")), (Place::General, 0, Wish::Keep(Box::default()))] {
        assert_eq!(rights::need(&h, place, at, &wish), May::Change, "{place:?} {at}: {wish:?}");
    }
}

/// What lets others in, or locks out: a guest types the password each time, the kept one is not enough. Who is logged in needs none
#[test]
fn a_kept_password_opens_no_door() {
    let mut h = with_remote(home(), "on");
    for id in ["firewall", "share", "smbshare", "screencast"] {
        h.services.list.push(of_core(id, vec![], &[]));
    }
    let at = |id: &str| h.services.list.iter().position(|s| s.id == id).unwrap();
    let ask = |what, id, a: &str| (Place::Service, at(id), Wish::Ask { what, a: a.into(), b: "1".into() });
    let typed = |place, at, typed| (place, at, Wish::Type { title: String::new(), text: String::new(), key: "ssid_2".into(), most: 9, typed });
    let doors = [
        ask("set", "share", "view"),
        ask("set", "share", "before"),
        ask("press", "share", "new"),
        ask("press", "share", "new-feed"),
        ask("set", "firewall", "block_dji"),
        ask("set", "firewall", "other"),
        ask("off", "firewall", ""),
        ask("off", "network", ""),
        ask("off", "airdrop", ""),
        ask("set", "network", "ap_open"),
        ask("set", "network", "mode"),
        ask("press", "network", "use-2"),
        ask("press", "network", "up"),
        ask("set", "airdrop", "usb"),
        ask("power_on", "airdrop", "0"),
        ask("set", "smbshare", "changes"),
        ask("set", "airplay", "code"),
        ask("on", "smbshare", ""),
        ask("on", "screencast", ""),
        ask("on", "airplay", ""),
        ask("power_on", "smbshare", "1"),
        ask("power_on", "screencast", "1"),
        ask("power_on", "airplay", "1"),
        typed(Place::Service, at("network"), Typed::Service),
        typed(Place::Service, at("network"), Typed::Goggles),
        typed(Place::System, 0, Typed::User),
    ];
    let plain = [
        ask("off", "smbshare", ""),
        ask("off", "airplay", ""),
        ask("set", "smbshare", "quality"),
        ask("set", "airplay", "quality"),
        (Place::General, 0, Wish::Keep(Box::default())),
        typed(Place::General, 0, Typed::Part(0)),
    ];
    let needs = |h: &Home, (place, at, wish): &(Place, usize, Wish)| rights::needs(h, *place, *at, std::slice::from_ref(wish));
    for one in &doors {
        assert!(needs(&h, one) < May::Kept, "logged in: {one:?}");
    }
    h.is_guest = true;
    for (all, least) in [(&doors[..], May::Proven), (&plain[..], May::Sure)] {
        for one in all {
            assert_eq!(needs(&h, one), least, "{one:?}");
        }
    }
}

/// The right password is as good as a login for its change; without one, nobody is known by being called no guest
#[test]
fn who_acts_as_a_guest() {
    for (is_guest, may, is) in [
        (false, May::Sure, false),
        (false, May::BesideSure, false),
        (false, May::Change, true),
        (true, May::Sure, true),
        (true, May::Kept, false),
        (true, May::BesideProven, false),
    ] {
        assert_eq!(acts_as_guest(is_guest, may), is, "{is_guest} {may:?}");
    }
}

/// Two that nobody can tell apart: the first one is gone, and the second has its number now
#[test]
fn of_two_drones_that_are_alike_the_one_that_was_seen() {
    let of = |list: &str| with_remote(Home { fleet: crate::fleet::parse(list), craft: Some(0), ..installed() }, "on");
    let one = "craft=fpvos|CH 15|mini\n";
    let (two, later) = (of(&one.repeat(2)), of(one));
    let old = pages::mark(&two, Place::Delete, 0);
    let press = |h: &Home| {
        let page = page(h, Place::Delete, 0);
        let r = row(&page, "Remove");
        wishes(h, May::Sure, Place::Delete, 0, Seen { id: r.id, label: "Remove", value: &r.value, mark: old }, Key::Ok).is_ok()
    };
    assert_eq!((press(&two), press(&later)), (true, false));
    // and which of the two it is
    assert_ne!(old, pages::mark(&two, Place::Delete, 1));
}

/// Its answer is on the goggles' own screen
#[test]
fn a_search_opens_on_the_goggles() {
    assert!(needs_screen(&[Wish::Look]));
}

/// A single row stands on the page above its own (list/flat.rs), but no row of a service does: whose it is, and so who may change it, is
/// known by its page. And what is kept on these pages is about no drone
#[test]
fn a_service_keeps_its_rows() {
    let mut h = installed();
    h.fleet.crafts = vec![Craft::default(); 2];
    for id in ["network", "goggles", "browser", "smbshare", "share", "airplaytv", "backpack", "betaflight"] {
        h.services.list = vec![of_core(id, vec![crate::field::tests::choice("one", "a", &["a", "b"])], &[])];
        let mut keeps = 0;
        for place in Place::LISTS.into_iter().filter(|p| *p != Place::Service && (KEEPS.contains(p) || !pages::is_of_a_drone(*p))) {
            for at in 0..3 {
                for row in &page(&h, place, at).rows {
                    for key in [Key::Ok, Key::Left, Key::Right] {
                        let all = pages::press(&h, place, at, row.id, key);
                        assert!(!all.iter().any(|w| matches!(w, Wish::Ask { .. } | Wish::Type { typed: Typed::Service, .. })), "{id}, {place:?} {at}: {all:?}");
                        if KEEPS.contains(&place) {
                            let is_fine = |w: &Wish| !matches!(w, Wish::Keep(f) if f.crafts != h.fleet.crafts);
                            assert!(all.iter().all(is_fine), "{place:?} {at}: {all:?}");
                            keeps += usize::from(all.iter().any(|w| matches!(w, Wish::Keep(_))));
                        }
                    }
                }
            }
        }
        assert!(keeps > 3, "{keeps}");
        assert!(matches!(crate::list::stands(&h, (Place::Service, 0)), None | Some(((Place::Service, 0), _))), "{id} is reached at its own page");
    }
}
