use std::net::IpAddr;
use std::path::Path;

use super::*;
use crate::dns::tests::made as dns_made;
use crate::hello::tests::made as hello_made;
use crate::packet::{parse, tests::made};
use crate::rules;

/// The program is known from the port here: 1.. are DJI's, 9000.. ours, 0 nobody's.
struct ByPort;

impl Who for ByPort {
    fn find(&mut self, ends: &Ends) -> Option<Program> {
        let port = ends.here.port();
        (port != 0).then(|| Program {
            name: format!("p{}", port / 1000),
            ours: port >= 9000,
            pid: 1,
            user: 0,
        })
    }
}

const HERE: &str = "192.168.1.5";
const ROUTER: &str = "192.168.1.1";
const FAR: &str = "203.0.113.9";
const DJI: u16 = 1000;
const OURS: u16 = 9000;

fn judge(rules: &str, block_dji: bool, other: Other) -> Judge {
    let choice = Choice {
        rules: rules::read(rules).0,
        once: vec![],
        block_dji,
        other,
    };
    let inner = Inner::now(Path::new("/nowhere"));
    Judge::new(Box::new(ByPort), inner, choice, Seen::default())
}

fn sends(j: &mut Judge, proto: u8, port: u16, to: (&str, u16), body: &[u8]) -> bool {
    let data = made(proto, (HERE, port), to, body);
    j.packet(&parse(&data).unwrap(), false, 100)
}

fn gets(j: &mut Judge, proto: u8, port: u16, from: (&str, u16), body: &[u8]) -> bool {
    let data = made(proto, from, (HERE, port), body);
    j.packet(&parse(&data).unwrap(), true, 100)
}

/// The program asks the router, which answers.
fn looks_up(j: &mut Judge, port: u16, name: &str, address: &str) -> bool {
    let address: IpAddr = address.parse().unwrap();
    let asked = sends(j, 17, port, (ROUTER, 53), &dns_made(5, name, None));
    asked
        && gets(
            j,
            17,
            port,
            (ROUTER, 53),
            &dns_made(5, name, Some(&[address])),
        )
}

#[test]
fn watching_lets_everything_pass_and_notes_it() {
    let mut j = judge("", false, Other::Allow);
    assert!(looks_up(&mut j, DJI, "api.example.com", FAR));
    assert!(sends(&mut j, 6, DJI + 1, (FAR, 443), b""));
    assert!(gets(&mut j, 6, DJI + 1, (FAR, 443), b"1234"));
    assert!(sends(&mut j, 6, DJI + 1, (FAR, 443), b"12"));
    assert_eq!(j.seen.places.len(), 1);
    let p = &j.seen.places[0];
    assert_eq!(
        (p.program.as_str(), p.to.as_str(), p.port),
        ("p1", "api.example.com", 443)
    );
    assert_eq!((p.sent, p.received, p.blocked), (40 + 42, 44, 0));
}

#[test]
fn the_switch_blocks_dji_outside_only() {
    let mut j = judge("", true, Other::Allow);
    assert!(!sends(&mut j, 6, DJI, (FAR, 443), b""));
    assert!(
        !sends(&mut j, 6, DJI, (FAR, 443), b""),
        "the second try of the same call"
    );
    assert_eq!(j.tries, 1);
    assert!(!sends(&mut j, 17, DJI, (FAR, 9), b"x"));
    assert!(
        !gets(&mut j, 6, DJI, (FAR, 5000), b""),
        "called from outside"
    );
    assert!(!looks_up(&mut j, DJI, "api.example.com", FAR), "names too");
    assert!(
        !sends(&mut j, 17, 0, (FAR, 9), b"x"),
        "a program that is gone"
    );
    for inner in ["192.168.60.1", "10.0.0.7", "224.0.0.251", "127.0.0.1"] {
        assert!(sends(&mut j, 17, DJI, (inner, 9003), b"x"), "{inner}");
        assert!(gets(&mut j, 17, DJI, (inner, 9003), b"x"), "{inner}");
    }
    assert!(sends(&mut j, 6, OURS, (FAR, 443), b""));
    assert!(looks_up(&mut j, OURS, "api.example.com", FAR));
}

#[test]
fn a_rule_can_never_block_inside() {
    let mut j = judge(
        "block all anywhere\nblock all 192.168.0.0/16",
        true,
        Other::Block,
    );
    assert!(sends(&mut j, 17, DJI, ("192.168.60.1", 9003), b"x"));
    assert!(sends(
        &mut j,
        6,
        OURS,
        (ROUTER, 80),
        b"GET / HTTP/1.1\r\nHost: x.com\r\n"
    ));
    // not a question for a name: whatever talks there with this number
    assert!(sends(&mut j, 17, DJI, (ROUTER, 53), b"x"));
}

#[test]
fn a_host_is_known_from_dns_or_from_the_program() {
    let mut j = judge("allow p1 good.example.com", true, Other::Allow);
    assert!(looks_up(&mut j, DJI, "good.example.com", FAR));
    assert!(sends(&mut j, 6, DJI, (FAR, 443), b""));
    assert!(!sends(&mut j, 6, DJI, ("203.0.113.8", 443), b""));

    let mut j = judge("block all bad.example.com", false, Other::Allow);
    assert!(
        sends(&mut j, 6, DJI, (FAR, 443), b""),
        "nobody knows the name yet"
    );
    assert!(!sends(
        &mut j,
        6,
        DJI,
        (FAR, 443),
        &hello_made("bad.example.com")
    ));
    assert!(!sends(&mut j, 6, DJI, (FAR, 443), b"more"));
    assert_eq!(j.seen.places.len(), 1);
    assert_eq!(
        (j.seen.places[0].to.as_str(), j.tries),
        ("bad.example.com", 1)
    );
}

#[test]
fn an_answer_nobody_asked_for_teaches_nothing() {
    let mut j = judge("allow dji good.example.com", true, Other::Allow);
    let lie = dns_made(6, "good.example.com", Some(&[FAR.parse().unwrap()]));
    gets(&mut j, 17, DJI, (ROUTER, 53), &lie);
    assert!(!sends(&mut j, 6, DJI, (FAR, 443), b""));
    // the right port and name, a wrong number
    assert!(sends(
        &mut j,
        17,
        DJI,
        (ROUTER, 53),
        &dns_made(5, "good.example.com", None)
    ));
    gets(&mut j, 17, DJI, (ROUTER, 53), &lie);
    assert!(!sends(&mut j, 6, DJI, (FAR, 443), b""));
}

#[test]
fn asking_blocks_until_there_is_an_answer() {
    let mut j = judge("", false, Other::Ask);
    assert!(!looks_up(&mut j, DJI, "a.example.com", FAR));
    assert!(!looks_up(&mut j, DJI, "a.example.com", FAR));
    assert!(
        sends(&mut j, 6, OURS, (FAR, 443), b""),
        "ours are not asked about"
    );
    assert_eq!(j.questions.len(), 1);
    assert_eq!(
        (j.questions[0].program.as_str(), j.questions[0].to.as_str()),
        ("p1", "a.example.com")
    );
    j.choice.once = vec![Rule::parse("allow p1 a.example.com").unwrap()];
    assert!(looks_up(&mut j, DJI, "a.example.com", FAR));
    assert!(sends(&mut j, 6, DJI, (FAR, 443), b""));
    for i in 0..100 {
        looks_up(&mut j, DJI, &format!("{i}.example.org"), FAR);
    }
    assert_eq!(j.questions.len(), QUESTIONS);
}

#[test]
fn a_flood_fills_nothing() {
    let mut j = judge("", false, Other::Ask);
    for i in 0..20_000u32 {
        let to = format!("203.{}.{}.7", i >> 8 & 255, i & 255);
        sends(&mut j, 6, (i % 60_000) as u16 + 1, (&to, 443), b"");
        looks_up(&mut j, 2000, &format!("n{i}.example.com"), &to);
    }
    assert!(j.flows.len() <= FLOWS && j.asked.len() <= ASKED);
    assert!(j.names.all.len() <= NAMES && j.names.order.len() <= NAMES);
    assert!(j.seen.places.len() <= crate::seen::MOST);
}
