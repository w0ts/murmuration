use super::super::*;
use crate::parts::tests::{part, parts};
use crate::parts::{Part, Peer, Status};
use crate::services::{Phase, ServiceRow, Services, PC};

const OWN: &str = "192.0.2.1";
/// A PC, two browsers and one with the long kind of address. For documents only (RFC 5737, RFC 3849)
const THEIRS: [&str; 5] = ["192.0.2.33", "198.51.100.7", "203.0.113.9", "2001:db8::7", "192.0.2.44"];

fn service(id: &str, text: &str, detail: &str, rows: &[(&str, &str, &str)]) -> Service {
    let row =
        |(id, label, value): &(&str, &str, &str)| ServiceRow { id: (*id).into(), label: (*label).into(), value: (*value).into(), ..ServiceRow::default() };
    let (text, detail) = (text.into(), detail.into());
    Service { id: id.into(), name: id.into(), phase: Phase::On, text, detail, rows: rows.iter().map(row).collect(), ..Service::default() }
}

/// Each place where Home says somebody's address, as the services write it
fn home(is_guest: bool) -> Home<'static> {
    let peer = |address: &str, views| Peer { address: address.into(), name: "50 fps".into(), views };
    let peers = vec![peer(THEIRS[1], true), peer(THEIRS[3], false)];
    let core = Part { has_status: true, live: true, status: Status { value: "Works".into(), peers, ..Status::default() }, ..part("made_up", vec![]) };
    let list = vec![
        service(PC, "Sharing", "PC 192.0.2.33", &[("viewer", "Watching", "192.0.2.33, H.264"), ("address", "Address", "192.0.2.1:5000")]),
        service(BROWSER, "http://192.0.2.1", "", &[("address0", "IP address", "http://192.0.2.1:8080")]),
        service(NETWORK, "Hotspot", "Made up  ·  192.0.2.1", &[("192.0.2.44", "Device", "192.0.2.44")]),
        service(FIREWALL, "On", "", &[("place.1", "airdrop from 203.0.113.9:80", "Allowed"), ("place.2", "airdrop from [2001:db8::7]:80", "Allowed")]),
    ];
    Home { is_guest, parts: parts(vec![core]), services: Services { list, seen: true, there: true, ..Services::default() }, ..Home::default() }
}

fn all(h: &Home) -> String {
    let pages = (0..h.services.list.len()).map(|at| (Place::Service, at)).chain([(Place::Status, 0), (Place::Home, 0), (Place::Part, 0)]);
    // the sections, too: Network has a row for each service
    let sections = sections::of(h).into_iter().map(|(_, place, at)| (place, at));
    pages.chain(sections).map(|(place, at)| show(h, May::Proven, place, at, "") + "\n").collect()
}

/// Also with the password in the same request: he is still a guest
#[test]
fn a_guest_gets_nobodys_address() {
    let (known, guest) = (all(&home(false)), all(&home(true)));
    for address in THEIRS {
        assert!(known.contains(address), "with login or cable as before: {address}");
        assert!(!guest.contains(address), "{address}: {}", guest.lines().find(|l| l.contains(address)).unwrap_or_default());
    }
    // the page was opened with it
    assert_eq!(known.matches(OWN).count(), guest.matches(OWN).count());
    guest.lines().for_each(|page| assert!(json_tests::is_json(page), "{page}"));
    // and what the goggles have said last
    let said = |is_guest| show(&home(is_guest), May::Change, Place::Home, 0, "PC 192.0.2.33 connected");
    assert!(said(false).contains(THEIRS[0]) && !said(true).contains(THEIRS[0]));
}

/// How many, and what they watch
#[test]
fn a_guest_still_sees_who_watches_what() {
    let h = home(true);
    let of_pc = show(&h, May::Change, Place::Service, 0, "");
    assert!(of_pc.contains("\"note\":\"PC\"") && of_pc.contains("\"label\":\"Watching\",\"value\":\"H.264\""), "{of_pc}");
    let status = show(&h, May::Change, Place::Status, 0, "");
    assert_eq!((status.matches("\"label\":\"Viewer\"").count(), status.matches("\"label\":\"Device\"").count()), (1, 1), "{status}");
    let firewall = show(&h, May::Change, Place::Service, 3, "");
    assert!(firewall.contains("airdrop from […]:80"), "{firewall}");
}

#[test]
fn over_usb_and_while_it_waits_nothing_is_lost() {
    for (detail, value) in [("PC on USB", "USB, H.264"), ("For a PC on USB, or at 192.0.2.1:5000", "")] {
        let of = |is_guest| {
            let mut h = home(is_guest);
            h.services.list[0] = service(PC, "", detail, &[("viewer", "Watching", value), ("address", "Address", "192.0.2.1:5000")]);
            page(&h, Place::Service, 0).rows.iter().map(|r| r.value.to_string()).chain([page(&h, Place::Service, 0).note.to_string()]).collect::<Vec<_>>()
        };
        assert_eq!(of(true), of(false), "{detail}");
    }
}

/// A row is pressed by what it said: for a guest that is the text without the address
#[test]
fn a_row_without_its_address_is_still_that_row() {
    let h = home(true);
    let row = page(&h, Place::Service, 3).rows.into_iter().find(|r| r.label.as_deref().is_some_and(|l| l.contains("from"))).unwrap();
    let label = row.label.unwrap().into_owned();
    let seen = Seen { id: row.id, label: &label, value: "Allowed", mark: pages::mark(&h, Place::Service, 3) };
    let done = wishes(&h, May::Change, Place::Service, 3, seen, Key::Ok);
    assert_ne!(done, Err(CHANGED), "refused for another reason");
    assert!(done.is_err());
    assert!(wishes(&h, May::Proven, Place::Service, 3, seen, Key::Ok).is_ok(), "with the password it is found, too");
}

#[test]
fn an_address_in_each_way_of_writing() {
    let said = |text: &str| super::said(&home(true), text).into_owned();
    for theirs in
        ["192.0.2.10", "192.0.2.10:80", "::ffff:192.0.2.10", "[::ffff:192.0.2.10]:80", "ip:192.0.2.10", "2001:db8::7:443", "fe80::7%wlan0", "02:00:5e:10:00:7f"]
    {
        let shown = said(&format!("from {theirs}."));
        assert!(shown.contains(HIDDEN) && !["192.0.2.10", "db8", "fe80", "5e"].iter().any(|a| shown.contains(a)), "{shown}");
    }
    for ours in ["http://192.0.2.1:8080", "::ffff:192.0.2.1", "01.00.1600", "V01.00.16.00", "Kernel 4.14.117", "5658 MHz", "2026-12-31 10:25:03"] {
        assert_eq!(said(ours), ours);
    }
}
