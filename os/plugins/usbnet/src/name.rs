//! `goggles.local`, only on the cable: there the computer is alone with the goggles, so nobody else has to be asked for the name. The
//! goggles also stand in the lists of the computer (Finder, Safari, `dns-sd`) as a web page.

use std::net::Ipv4Addr;

use tg_nearby::mdns::{
    name, response, same, write, Reader, Record, Service, A, ANY, FOR_HOSTS, NSEC, QUESTIONS_MAX,
};

/// Without `.local`. As the web page's door knows it (`plugins/airdrop/src/door.rs`).
pub const HOST: &str = "goggles";
const AAAA: u16 = 28;
/// A simple program must not keep an answer for longer (RFC 6762, 6.7).
const FOR_SIMPLE: u32 = 10;

pub struct Known {
    address: Ipv4Addr,
    page: Service,
}

impl Known {
    /// `shown`: the goggles' name in the lists.
    pub fn new(address: Ipv4Addr, shown: &str) -> Self {
        Known {
            address,
            page: Service {
                name: shown.into(),
                kind: "_http._tcp",
                host: HOST.into(),
                address,
                port: 80,
                text: vec![],
            },
        }
    }

    /// The address, and that there is no other kind: else a computer waits for one of version 6.
    fn records(&self, seconds: u32) -> [Record; 2] {
        let full = name(&format!("{HOST}.local"));
        // only one kind: the first after 0 (RFC 4034, 4.1.2)
        let kinds = [write(&full), vec![0, 1, 0x40]].concat();
        let record = |kind, data| Record {
            name: full.clone(),
            kind,
            ours: true,
            seconds,
            data,
        };
        [record(A, self.address.octets().into()), record(NSEC, kinds)]
    }

    /// Without a question. `false`: they go.
    pub fn announcements(&self, there: bool) -> [Vec<u8>; 2] {
        let records = self.records(if there { FOR_HOSTS } else { 0 });
        [
            response(0, &[], &records.each_ref()),
            self.page.announcement(there),
        ]
    }

    /// `plain`: it comes from a simple program, which only knows ordinary answers. `None`: nothing for us.
    pub fn answer(&self, message: &[u8], plain: bool) -> Option<Vec<u8>> {
        self.host(message, plain)
            .or_else(|| self.page.answer(message, plain).map(|r| r.message))
    }

    fn host(&self, message: &[u8], plain: bool) -> Option<Vec<u8>> {
        let mut reader = Reader {
            all: message,
            at: 0,
        };
        let (id, flags, count) = (reader.short()?, reader.short()?, reader.short()?);
        if flags & 0x8000 != 0 || count > QUESTIONS_MAX {
            return None;
        }
        reader.at = 12;
        let full = name(&format!("{HOST}.local"));
        for _ in 0..count {
            let from = reader.at;
            let (asked, kind) = (reader.name()?, reader.short()?);
            reader.at += 2;
            if !same(&asked, &full) || ![A, AAAA, ANY].contains(&kind) {
                continue;
            }
            let records = self.records(if plain { FOR_SIMPLE } else { FOR_HOSTS });
            if !plain {
                return Some(response(0, &[], &records.each_ref()));
            }
            let question = message.get(from..reader.at)?;
            // it has no word for "not of this kind" but an answer without one
            let fits: Vec<&Record> = records[..1].iter().filter(|_| kind != AAAA).collect();
            return Some(response(id, question, &fits));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tg_nearby::mdns::{header, INTERNET, PTR, TOP};

    const OURS: Ipv4Addr = Ipv4Addr::new(10, 200, 7, 1);

    fn ask(all: &[(&str, u16)]) -> Vec<u8> {
        let mut out = header(7, 0, all.len() as u16, 0);
        for (dotted, kind) in all {
            out.extend(write(&name(dotted)));
            out.extend([*kind, INTERNET | TOP].map(u16::to_be_bytes).concat());
        }
        out
    }

    fn has(message: &[u8], part: &[u8]) -> bool {
        message.windows(part.len()).any(|w| w == part)
    }

    #[test]
    fn it_has_the_name() {
        let known = Known::new(OURS, "Mia");
        let address = [&[0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4][..], &OURS.octets()].concat();
        for kind in [A, AAAA, ANY] {
            let reply = known.answer(&ask(&[("Goggles.local", kind)]), false);
            let reply = reply.unwrap();
            assert_eq!(reply[..8], [0, 0, 0x84, 0, 0, 0, 0, 2]);
            assert!(has(&reply, &address));
        }
        let second = ask(&[("printer.local", A), ("goggles.local", A)]);
        assert!(known.answer(&second, false).is_some());
        for other in [
            "printer.local",
            "goggles-2.local",
            "goggles.example",
            "mia.local",
        ] {
            assert!(known.answer(&ask(&[(other, A)]), false).is_none());
        }
        // an answer is no question
        let [said, _] = known.announcements(true);
        assert!(known.answer(&said, false).is_none());
    }

    #[test]
    fn a_simple_program_gets_its_question_back() {
        let known = Known::new(OURS, "Mia");
        let question = ask(&[("goggles.local", A)]);
        let reply = known.answer(&question, true).unwrap();
        assert_eq!(reply[..8], [0, 7, 0x84, 0, 0, 1, 0, 1]);
        assert_eq!(reply[12..question.len()], question[12..]);
        assert!(reply.ends_with(&OURS.octets()));
        let none = known.answer(&ask(&[("goggles.local", AAAA)]), true);
        assert_eq!(none.unwrap()[..8], [0, 7, 0x84, 0, 0, 1, 0, 0]);
    }

    #[test]
    fn it_is_in_the_lists() {
        let known = Known::new(OURS, "Mia");
        let reply = known.answer(&ask(&[("_http._tcp.local", PTR)]), false);
        assert!(has(
            &reply.unwrap(),
            b"\x03Mia\x05_http\x04_tcp\x05local\x00"
        ));
        let [host, page] = known.announcements(false);
        assert!(has(&host, &[0, 1, 0x80, 1, 0, 0, 0, 0, 0, 4]));
        assert!(!has(&page, &OURS.octets()));
    }

    #[test]
    fn broken_messages_never_crash() {
        let known = Known::new(OURS, "Mia");
        let good = ask(&[("goggles.local", A), ("_http._tcp.local", PTR)]);
        for end in 0..good.len() {
            let _ = known.answer(&good[..end], true);
        }
        for at in 0..good.len() {
            for value in [0, 1, 63, 64, 192, 255] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = known.answer(&bad, at % 2 == 0);
            }
        }
    }
}
