//! A network of made-up devices: what one says, all others hear.

use super::*;
use crate::testing::damaged;

const HOME: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 7);
const OTHER: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 9);

fn ask(dotted: &str, kind: u16, class: u16) -> Vec<u8> {
    let tail = [kind, class].map(u16::to_be_bytes).concat();
    [header(9, 0, 1, 0), write(&name(dotted)), tail].concat()
}

/// Of another device: this name is mine.
fn claims(dotted: &str, address: Ipv4Addr) -> Vec<u8> {
    let record = Record {
        name: name(dotted),
        kind: A,
        ours: true,
        seconds: 120,
        data: address.octets().into(),
    };
    response(0, &[], &[&record])
}

/// Each has its own mark, from its address here.
fn device(address: Ipv4Addr, own: &str, now: Instant) -> Names {
    let wanted = Held {
        shared: "goggles".into(),
        own: own.into(),
        device: format!("goggles-0{}", address.octets()[3]),
    };
    Names::new(address, wanted, now)
}

struct Net {
    now: Instant,
    all: Vec<Names>,
}

impl Net {
    fn new(all: &[(Ipv4Addr, &str)]) -> Self {
        let now = Instant::now();
        let new = |(address, own): &(Ipv4Addr, &str)| device(*address, own, now);
        Net {
            now,
            all: all.iter().map(new).collect(),
        }
    }

    /// Everything that was said meanwhile.
    fn runs(&mut self, seconds: u64) -> Vec<Vec<u8>> {
        let end = self.now + Duration::from_secs(seconds);
        let mut said = vec![];
        while self.now < end {
            self.now += Duration::from_millis(50);
            for i in 0..self.all.len() {
                let due = self.all[i].act(self.now);
                let mut open: Vec<_> = due.question.into_iter().chain(due.announcement).collect();
                while let Some(message) = open.pop() {
                    // also the one that said it
                    for one in &mut self.all {
                        open.extend(one.hear(&message, false, self.now).map(|r| r.message));
                    }
                    said.push(message);
                }
            }
        }
        said
    }

    fn held(&self, at: usize) -> (String, String) {
        let held = self.all[at].held();
        (held.shared, held.own)
    }
}

fn names(shared: &str, own: &str) -> (String, String) {
    (shared.into(), own.into())
}

fn records(message: &[u8]) -> Vec<(String, u16, u32, Vec<u8>)> {
    let heard = Heard::read(message).unwrap();
    let dotted = |n: &Name| {
        let labels = n.iter().map(|l| String::from_utf8(l.clone()).unwrap());
        labels.collect::<Vec<_>>().join(".")
    };
    let all = heard.records.iter();
    all.map(|r| (dotted(&r.name), r.kind, r.seconds, r.data.clone()))
        .collect()
}

fn addresses(message: &[u8]) -> Vec<(String, u32)> {
    let all = records(message).into_iter().filter(|r| r.1 == A);
    all.map(|r| (r.0, r.2)).collect()
}

fn ready(own: &str) -> Net {
    let mut net = Net::new(&[(HOME, own)]);
    net.runs(3);
    net
}

fn is(name: &str, seconds: u32) -> (String, u32) {
    (name.into(), seconds)
}

#[test]
fn both_names_after_nobody_said_no() {
    let mut net = Net::new(&[(HOME, "mia")]);
    assert!(net.all[0]
        .hear(&ask("goggles.local", A, 1), false, net.now)
        .is_none());
    let said = net.runs(3);
    assert_eq!(net.held(0), names("goggles", "mia"));
    // 3 questions, each for all names, then twice what is so
    assert_eq!(said.len(), 5);
    let last = said.last().unwrap();
    assert_eq!(
        addresses(last),
        [
            is("goggles.local", 120),
            is("mia.local", 120),
            is("goggles-07.local", 120)
        ]
    );
    // others forget it after two minutes, and it is said each minute
    let later = net.runs(121);
    assert_eq!(later.len(), 2);
}

#[test]
fn each_name_is_answered_with_its_address() {
    let mut net = ready("mia");
    let now = net.now;
    for asked in ["goggles.local", "GOGGLES.local", "mia.local"] {
        let reply = net.all[0].hear(&ask(asked, A, 1), false, now).unwrap();
        assert!(!reply.alone);
        let [address, none] = &records(&reply.message)[..] else {
            panic!()
        };
        assert!(address.0.eq_ignore_ascii_case(asked) && address.3 == HOME.octets());
        assert_eq!(none.1, NSEC);
    }
    let alone = net.all[0].hear(&ask("mia.local", A, TOP | 1), false, now);
    assert!(alone.unwrap().alone);
    for other in [
        "printer.local",
        "goggles-2.local",
        "goggles.local.evil",
        "goggles",
    ] {
        assert!(
            net.all[0].hear(&ask(other, A, 1), false, now).is_none(),
            "{other}"
        );
    }
}

/// Version 6, and HTTPS, which a browser asks for: there is only an address of version 4.
#[test]
fn what_there_is_not_is_said_at_once() {
    let mut net = ready("mia");
    for kind in [AAAA, 65] {
        let reply = net.all[0].hear(&ask("mia.local", kind, 1), false, net.now);
        let all = records(&reply.unwrap().message);
        let none = all.iter().find(|r| r.1 == NSEC).unwrap();
        // the next name is its own: there is no other. Then only the bit of kind 1
        let data = [write(&name("mia.local")), vec![0, 1, 0x40]].concat();
        assert_eq!((none.0.as_str(), &none.3), ("mia.local", &data));
    }
}

#[test]
fn a_simple_program_gets_a_simple_answer() {
    let mut net = ready("mia");
    let question = ask("mia.local", A, 1);
    let reply = net.all[0].hear(&question, true, net.now).unwrap();
    assert!(reply.alone);
    assert_eq!(reply.message[..8], [0, 9, 0x84, 0, 0, 1, 0, 1]);
    assert_eq!(reply.message[12..question.len()], question[12..]);
    assert_eq!(addresses(&reply.message), [is("mia.local", FOR_SIMPLE)]);
    let none = net.all[0]
        .hear(&ask("mia.local", AAAA, 1), true, net.now)
        .unwrap();
    assert_eq!(none.message[..8], [0, 9, 0x84, 0, 0, 1, 0, 0]);
}

#[test]
fn who_knows_it_gets_no_answer() {
    let mut net = ready("mia");
    let knows = |seconds: u32, address: Ipv4Addr| {
        let mut question = ask("mia.local", A, 1);
        question[7] = 1;
        let known = claims("mia.local", address)[12..].to_vec();
        let at = known.len() - 10;
        question.extend(&known[..at]);
        question.extend(seconds.to_be_bytes());
        question.extend(&known[at + 4..]);
        question
    };
    let now = net.now;
    assert!(net.all[0].hear(&knows(100, HOME), false, now).is_none());
    assert!(net.all[0].hear(&knows(20, HOME), false, now).is_some());
    assert!(net.all[0].hear(&knows(100, OTHER), false, now).is_some());
}

#[test]
fn the_second_goggles_step_aside_with_the_shared_name_only() {
    let mut net = Net::new(&[(HOME, "mia")]);
    net.runs(3);
    let now = net.now;
    net.all.push(device(OTHER, "attic", now));
    net.runs(5);
    assert_eq!(net.held(0), names("goggles", "mia"));
    assert_eq!(net.held(1), names("goggles-2", "attic"));
    net.all
        .push(device(Ipv4Addr::new(192, 168, 1, 3), "mia", net.now));
    net.runs(5);
    assert_eq!(net.held(2), names("goggles-3", "mia-2"));
    assert_eq!(net.held(0), names("goggles", "mia"));
}

#[test]
fn switched_on_together_each_gets_its_own() {
    // also with the very same start, and the higher one first or last
    for (one, two) in [(7, 9), (9, 7), (1, 251)] {
        let at = |last| Ipv4Addr::new(192, 168, 1, last);
        let mut net = Net::new(&[(at(one), "mia"), (at(two), "attic")]);
        net.runs(8);
        let mut both = [net.held(0).0, net.held(1).0];
        both.sort();
        assert_eq!(both, ["goggles", "goggles-2"], "{one} {two}");
        assert_eq!(
            (net.held(0).1, net.held(1).1),
            ("mia".into(), "attic".into())
        );
    }
}

/// Two networks became one.
#[test]
fn two_that_have_it_already_settle_it() {
    let (mut a, mut b) = (Net::new(&[(HOME, "mia")]), Net::new(&[(OTHER, "attic")]));
    a.runs(3);
    b.runs(3);
    a.all.extend(b.all);
    a.runs(70);
    let mut both = [a.held(0).0, a.held(1).0];
    both.sort();
    assert_eq!(both, ["goggles", "goggles-2"]);
}

#[test]
fn goggles_as_their_own_name() {
    // without a mark there is only one name
    let mut net = ready("goggles");
    assert_eq!(net.held(0), names("goggles", "goggles"));
    let reply = net.all[0].hear(&ask("goggles.local", A, 1), false, net.now);
    assert_eq!(addresses(&reply.unwrap().message).len(), 1);
    let now = net.now;
    net.all[0].hear(&claims("goggles.local", OTHER), false, now);
    net.all[0].act(now);
    net.all[0].hear(&claims("goggles.local", OTHER), false, now);
    net.runs(3);
    assert_eq!(net.held(0), names("goggles-2", "goggles-2"));
}

#[test]
fn a_number_is_not_the_other_name() {
    let mut net = ready("goggles-2");
    let now = net.now;
    net.all.push(device(OTHER, "goggles-2", now));
    net.runs(8);
    assert_eq!(net.held(0), names("goggles", "goggles-2"));
    let (shared, own) = net.held(1);
    assert!(shared.starts_with("goggles-") && own.starts_with("goggles-2-"));
    assert!(shared != "goggles-2" && shared != own);
}

#[test]
fn a_new_name_counts_at_once_and_the_old_one_goes() {
    let mut net = ready("mia");
    let now = net.now;
    let gone = net.all[0].rename("attic", now).unwrap();
    assert_eq!(addresses(&gone), [is("mia.local", 0)]);
    assert!(net.all[0]
        .hear(&ask("mia.local", A, 1), false, now)
        .is_none());
    assert!(net.all[0]
        .hear(&ask("goggles.local", A, 1), false, now)
        .is_some());
    assert_eq!(net.held(0), names("goggles", ""));
    net.runs(1);
    assert_eq!(net.held(0), names("goggles", "attic"));
    assert!(net.all[0].rename("attic", now).is_none(), "the same");
    // and to the one that all have
    net.all[0].rename("goggles", net.now).unwrap();
    assert_eq!(net.held(0), names("goggles", "goggles"));
    let bye = net.all[0].goodbye().unwrap();
    let both = [is("goggles.local", 0), is("goggles-07.local", 0)];
    assert_eq!(addresses(&bye), both);
}

#[test]
fn a_liar_is_not_followed_for_ever() {
    let mut net = ready("mia");
    // somebody who has every name
    for _ in 0..40 {
        for number in 1..=NUMBERS_MAX {
            let taken = format!("{}.local", numbered("goggles", number));
            net.all[0].hear(&claims(&taken, OTHER), false, net.now);
        }
        net.runs(1);
    }
    assert_eq!(net.held(0), names("", "mia"));
    let before = net.now;
    net.runs(70);
    assert!(net.now > before);
    assert_eq!(net.held(0), names("goggles", "mia"), "tried again");
    // a message from another port than the shared one says nothing
    net.all[0].hear(&claims("goggles.local", OTHER), true, net.now);
    assert!(net.all[0]
        .hear(&ask("goggles.local", A, 1), false, net.now)
        .is_some());
}

#[test]
fn broken_messages_never_crash() {
    let mut net = ready("mia");
    let now = net.now;
    let good = [
        ask("mia.local", A, 1),
        claims("goggles.local", OTHER),
        question(&[&Claim::new("mia", now)], OTHER),
    ];
    for message in &good {
        for bad in damaged(message, 20_000) {
            for plain in [true, false] {
                let _ = net.all[0].hear(&bad, plain, now);
            }
        }
    }
}

/// Somebody says once that it has the name, then asks for it again and again, and goes first each time.
#[test]
fn a_name_in_doubt_does_not_count_for_long() {
    // each so many steps, the first one at this step. The last pair: always just before it would be ours
    let times = [(10, 0), (10, 9), (14, 13), (33, 14)];
    let all =
        ["goggles", "mia", "goggles-07"].map(|n| times.map(|(every, first)| (n, every, first)));
    for (wanted, every, first) in all.into_iter().flatten() {
        let mut net = ready("mia");
        let dotted = format!("{wanted}.local");
        let now = net.now;
        net.all[0].hear(&claims(&dotted, OTHER), false, now);
        let mut wrong = Duration::ZERO;
        let mut changes = 0;
        let mut before = net.all[0].held();
        for step in 0..12_000u32 {
            net.now += Duration::from_millis(50);
            if step % every == first {
                let asks = question(&[&Claim::new(wanted, net.now)], OTHER);
                net.all[0].hear(&asks, false, net.now);
            }
            net.all[0].act(net.now);
            let held = net.all[0].held();
            let shown = [&held.shared, &held.own, &held.device].map(|h| h == wanted);
            let answers = net.all[0].hear(&ask(&dotted, A, 1), false, net.now);
            if shown.contains(&true) && answers.is_none() {
                wrong += Duration::from_millis(50);
            }
            changes += u32::from(held != before);
            before = held;
        }
        assert!(
            wrong <= Duration::from_millis(2100),
            "{wanted} {every} {first}: {wrong:?}"
        );
        assert!(changes <= 4, "{wanted}: {changes}");
        assert!([before.shared, before.own, before.device]
            .iter()
            .all(|h| !h.is_empty()));
    }
}

/// One that takes each name as soon as it is ours.
#[test]
fn it_moves_on_less_and_less_often() {
    let mut net = ready("mia");
    let (mut changes, mut said) = ([0; 2], 0);
    let mut before = net.held(0);
    for step in 0..12_000 {
        net.now += Duration::from_millis(50);
        let due = net.all[0].act(net.now);
        said += u32::from(due.question.is_some()) + u32::from(due.announcement.is_some());
        let held = net.held(0);
        if !held.0.is_empty() {
            let taken = claims(&format!("{}.local", held.0), OTHER);
            net.all[0].hear(&taken, false, net.now);
        }
        changes[step / 6_000] += u32::from(held != before);
        before = held;
    }
    assert!(changes[1] < changes[0] && changes[1] <= 24, "{changes:?}");
    assert!(said < 400, "{said} in ten minutes");
    assert_eq!(net.held(0).1, "mia", "the others stay");
}

/// Also when one name is asked for by many.
#[test]
fn a_question_for_a_name_is_seen_as_one() {
    let mut net = ready("mia");
    let asks = question(&[&Claim::new("mia", net.now)], OTHER);
    let reply = net.all[0].hear(&asks, false, net.now).unwrap();
    assert!(reply.defends);
    let reply = net.all[0].hear(&ask("mia.local", A, 1), false, net.now);
    assert!(!reply.unwrap().defends);
}
