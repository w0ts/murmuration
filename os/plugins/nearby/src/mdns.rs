//! The messages by which devices in a network find each other without a server (RFC 6762, 6763). Only what one service needs.

use std::net::Ipv4Addr;

pub const PTR: u16 = 12;
pub const TXT: u16 = 16;
pub const A: u16 = 1;
pub const SRV: u16 = 33;
/// Of one name: which kinds of record there are, and so which not (RFC 6762, 6.1).
pub const NSEC: u16 = 47;
pub const ANY: u16 = 255;
pub const INTERNET: u16 = 1;
/// In a question: answer only me. In an answer: forget what you knew.
pub const TOP: u16 = 0x8000;
const RESPONSE: u16 = 0x8400;

pub const FOR_HOSTS: u32 = 120;
const FOR_OTHERS: u32 = 4500;
const LABEL_MAX: usize = 63;
pub const QUESTIONS_MAX: u16 = 32;
pub const RECORDS_MAX: u16 = 64;
const LABELS_MAX: usize = 32;
/// Of [`Service::records`]: the goggles' address. It goes along, but [`crate::names`] has the name.
const HOST: usize = 3;

pub type Name = Vec<Vec<u8>>;

pub fn name(dotted: &str) -> Name {
    dotted.split('.').map(|l| l.as_bytes().to_vec()).collect()
}

pub struct Service {
    /// As people see it.
    pub name: String,
    /// Such as `_airplay._tcp`.
    pub kind: &'static str,
    /// Without `.local`.
    pub host: String,
    pub address: Ipv4Addr,
    pub port: u16,
    pub text: Vec<String>,
}

pub struct Reply {
    pub message: Vec<u8>,
    /// To the one that asked, else to all.
    pub alone: bool,
    /// Somebody is about to take one of our names.
    pub defends: bool,
}

pub struct Record {
    pub name: Name,
    pub kind: u16,
    /// Only we have one with this name.
    pub ours: bool,
    pub seconds: u32,
    pub data: Vec<u8>,
}

impl Service {
    fn kind_name(&self) -> Name {
        name(&format!("{}.local", self.kind))
    }
    /// The name may have dots: it is one label.
    fn full_name(&self) -> Name {
        let own = self.name.as_bytes();
        let own = own[..own.len().min(LABEL_MAX)].to_vec();
        [vec![own], self.kind_name()].concat()
    }
    fn host_name(&self) -> Name {
        name(&format!("{}.local", self.host))
    }

    fn records(&self) -> [Record; 5] {
        let text = self.text.iter().map(|t| t.as_bytes());
        let mut text: Vec<u8> = text
            .flat_map(|t| [&[t.len().min(255) as u8], &t[..t.len().min(255)]].concat())
            .collect();
        // a text of no length is not allowed: some then throw all of the message away (RFC 6763, 6.1)
        if text.is_empty() {
            text.push(0);
        }
        let place = [
            &[0; 4][..],
            &self.port.to_be_bytes(),
            &write(&self.host_name()),
        ]
        .concat();
        let record = |name, kind, ours, seconds, data| Record {
            name,
            kind,
            ours,
            seconds,
            data,
        };
        let all = name("_services._dns-sd._udp.local");
        [
            record(
                self.kind_name(),
                PTR,
                false,
                FOR_OTHERS,
                write(&self.full_name()),
            ),
            record(self.full_name(), SRV, true, FOR_HOSTS, place),
            record(self.full_name(), TXT, true, FOR_OTHERS, text),
            record(
                self.host_name(),
                A,
                true,
                FOR_HOSTS,
                self.address.octets().into(),
            ),
            record(all, PTR, false, FOR_OTHERS, write(&self.kind_name())),
        ]
    }

    /// For all, without a question. `there`: or it goes. The goggles stay, and so does their name.
    pub fn announcement(&self, there: bool) -> Vec<u8> {
        let mut records = Vec::from(self.records());
        if !there {
            records.remove(HOST);
            records.iter_mut().for_each(|r| r.seconds = 0);
        }
        response(0, &[], &records.iter().collect::<Vec<_>>())
    }

    /// Is somebody there with our name?
    pub fn question(&self) -> Vec<u8> {
        let mut out = header(0, 0, 1, 0);
        out.extend(write(&self.full_name()));
        out.extend([ANY, INTERNET].map(u16::to_be_bytes).concat());
        out
    }

    /// `None`: not a question, or not for us: who asks only for the host gets its answer from [`crate::names`]. `plain`: it comes from a simple program, which only knows ordinary answers.
    pub fn answer(&self, message: &[u8], plain: bool) -> Option<Reply> {
        let mut reader = Reader {
            all: message,
            at: 0,
        };
        let (id, flags) = (reader.short()?, reader.short()?);
        let count = reader.short()?;
        reader.at += 6;
        if flags & 0x8000 != 0 || count > QUESTIONS_MAX {
            return None;
        }
        let records = self.records();
        let mut wanted = [false; 5];
        let mut alone = true;
        for _ in 0..count {
            let (name, kind, class) = (reader.name()?, reader.short()?, reader.short()?);
            alone &= class & TOP != 0;
            let own = wanted.iter_mut().zip(&records).enumerate();
            for (_, (wanted, r)) in own.filter(|(at, _)| *at != HOST) {
                *wanted |= same(&r.name, &name) && (kind == r.kind || kind == ANY);
            }
        }
        if !wanted.contains(&true) {
            return None;
        }
        // who asks for the service wants to go there next
        if wanted[0] || wanted[1] {
            wanted[..4].fill(true);
        }
        let chosen: Vec<&Record> = records
            .iter()
            .zip(wanted)
            .filter(|(_, w)| *w)
            .map(|(r, _)| r)
            .collect();
        let question = if plain { &message[12..reader.at] } else { &[] };
        Some(Reply {
            message: response(if plain { id } else { 0 }, question, &chosen),
            alone: alone || plain,
            defends: false,
        })
    }

    /// Whether this message says that somebody else has our name.
    pub fn is_taken(&self, message: &[u8]) -> bool {
        self.taken(message).unwrap_or(false)
    }

    fn taken(&self, message: &[u8]) -> Option<bool> {
        let mut reader = Reader {
            all: message,
            at: 2,
        };
        let flags = reader.short()?;
        let questions = reader.short()?;
        let records =
            u32::from(reader.short()?) + u32::from(reader.short()?) + u32::from(reader.short()?);
        if flags & 0x8000 == 0 || questions > QUESTIONS_MAX || records > RECORDS_MAX.into() {
            return None;
        }
        for _ in 0..questions {
            reader.name()?;
            reader.at += 4;
        }
        let (own, host) = (self.full_name(), self.host_name());
        for _ in 0..records {
            let (name, kind) = (reader.name()?, reader.short()?);
            reader.at += 6;
            let end = usize::from(reader.short()?) + reader.at;
            if kind == SRV && same(&name, &own) {
                reader.at += 6;
                return Some(!same(&reader.name()?, &host));
            }
            reader.at = end;
        }
        Some(false)
    }
}

pub fn same(a: &Name, b: &Name) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.eq_ignore_ascii_case(b))
}

pub fn write(name: &Name) -> Vec<u8> {
    let labels = name
        .iter()
        .flat_map(|l| [&[l.len() as u8], &l[..]].concat());
    labels.chain([0]).collect()
}

pub fn header(id: u16, flags: u16, questions: u16, answers: u16) -> Vec<u8> {
    [id, flags, questions, answers, 0, 0]
        .map(u16::to_be_bytes)
        .concat()
}

/// `question`: as it came, for the plain kind.
pub fn response(id: u16, question: &[u8], records: &[&Record]) -> Vec<u8> {
    let plain = !question.is_empty();
    let mut out = header(id, RESPONSE, plain.into(), records.len() as u16);
    out.extend_from_slice(question);
    for r in records {
        let class = INTERNET | if r.ours && !plain { TOP } else { 0 };
        out.extend(write(&r.name));
        out.extend([r.kind, class].map(u16::to_be_bytes).concat());
        out.extend(r.seconds.to_be_bytes());
        out.extend((r.data.len() as u16).to_be_bytes());
        out.extend(&r.data);
    }
    out
}

pub struct Reader<'a> {
    pub all: &'a [u8],
    pub at: usize,
}

impl Reader<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = *self.all.get(self.at)?;
        self.at += 1;
        Some(byte)
    }

    pub fn short(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes([self.byte()?, self.byte()?]))
    }

    /// The rest of a name may lie further in front. Only there: so it always ends.
    pub fn name(&mut self) -> Option<Name> {
        let mut labels = vec![];
        let mut back = None;
        let mut limit = self.at;
        loop {
            let long = usize::from(self.byte()?);
            match long {
                0 => break,
                1..=LABEL_MAX => {
                    labels.push(self.all.get(self.at..self.at + long)?.to_vec());
                    self.at += long;
                }
                0xc0.. => {
                    let to = (long & 0x3f) << 8 | usize::from(self.byte()?);
                    back = back.or(Some(self.at));
                    if to >= limit {
                        return None;
                    }
                    limit = to;
                    self.at = to;
                }
                _ => return None,
            }
            if labels.len() > LABELS_MAX {
                return None;
            }
        }
        self.at = back.unwrap_or(self.at);
        Some(labels)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::damaged;

    fn service() -> Service {
        Service {
            name: "Goggles".into(),
            kind: "_airplay._tcp",
            host: "goggles-1234".into(),
            address: Ipv4Addr::new(192, 168, 4, 1),
            port: 7000,
            text: vec!["model=Goggles3".into()],
        }
    }

    fn ask(dotted: &str, kind: u16, class: u16) -> Vec<u8> {
        let tail = [kind, class].map(u16::to_be_bytes).concat();
        [header(9, 0, 1, 0), write(&name(dotted)), tail].concat()
    }

    fn has(message: &[u8], part: &[u8]) -> bool {
        message.windows(part.len()).any(|w| w == part)
    }

    #[test]
    fn who_looks_for_receivers_finds_us() {
        let service = service();
        let reply = service
            .answer(&ask("_AirPlay._tcp.local", PTR, 1), false)
            .unwrap();
        assert!(!reply.alone);
        assert_eq!(reply.message[..8], [0, 0, 0x84, 0, 0, 0, 0, 4]);
        assert!(has(
            &reply.message,
            b"\x07Goggles\x08_airplay\x04_tcp\x05local\x00"
        ));
        assert!(has(&reply.message, b"\x0emodel=Goggles3"));
        assert!(has(
            &reply.message,
            &[0, 1, 0x80, 1, 0, 0, 0, 120, 0, 4, 192, 168, 4, 1]
        ));
        let alone = service
            .answer(&ask("_airplay._tcp.local", PTR, TOP | 1), false)
            .unwrap();
        assert!(alone.alone && alone.message[7] == 4);
        let all = service
            .answer(&ask("_services._dns-sd._udp.local", PTR, 1), false)
            .unwrap();
        assert_eq!(all.message[7], 1);
    }

    /// Another service may go on, and the web page has its address there.
    #[test]
    fn a_service_that_goes_leaves_the_host() {
        let host = b"\x0cgoggles-1234\x05local\x00\x00\x01";
        let (here, gone) = [true, false]
            .map(|there| service().announcement(there))
            .into();
        assert!(has(&here, host) && !has(&gone, host));
        assert_eq!((here[7], gone[7]), (5, 4));
    }

    #[test]
    fn without_a_text_it_says_an_empty_one() {
        let plain = Service {
            text: vec![],
            ..service()
        };
        let message = plain.announcement(true);
        assert!(has(&message, &[0, 16, 0x80, 1, 0, 0, 0x11, 0x94, 0, 1, 0]));
        assert!(!has(&message, &[0, 16, 0x80, 1, 0, 0, 0x11, 0x94, 0, 0]));
    }

    #[test]
    fn a_simple_program_gets_its_question_back() {
        let question = ask("_airplay._tcp.local", PTR, 1);
        let reply = service().answer(&question, true).unwrap();
        assert!(reply.alone);
        assert_eq!(reply.message[..6], [0, 9, 0x84, 0, 0, 1]);
        assert_eq!(reply.message[12..question.len()], question[12..]);
    }

    #[test]
    fn others_are_not_answered() {
        for (dotted, kind) in [
            ("_raop._tcp.local", PTR),
            ("printer.local", A),
            ("goggles-1234.local", 28),
            // of the goggles, not of one service: names.rs
            ("goggles-1234.local", A),
            ("goggles-1234.local", ANY),
        ] {
            assert!(service().answer(&ask(dotted, kind, 1), false).is_none());
        }
        assert!(service()
            .answer(&service().announcement(true), false)
            .is_none());
    }

    #[test]
    fn a_second_one_with_the_name_is_seen() {
        let (one, two) = (
            service(),
            Service {
                host: "goggles-5678".into(),
                ..service()
            },
        );
        assert!(one.is_taken(&two.announcement(true)));
        assert!(!one.is_taken(&one.announcement(true)));
        assert!(!one.is_taken(&one.question()));
        let answer = two.answer(&one.question(), false).unwrap();
        assert!(one.is_taken(&answer.message));
        let other = Service {
            name: "Other".into(),
            ..two
        };
        assert!(!one.is_taken(&other.announcement(true)));
    }

    #[test]
    fn broken_messages_never_crash_and_names_end() {
        let good = service().announcement(true);
        let question = ask("_airplay._tcp.local", PTR, 1);
        for bad in damaged(&good, 20_000).chain(damaged(&question, 20_000)) {
            let _ = service().is_taken(&bad);
            let _ = service().answer(&bad, true);
        }
        // a name that points at itself
        let circle = [&header(0, 0, 1, 0)[..], &[0xc0, 12, 0, 12, 0, 1]].concat();
        assert!(service().answer(&circle, false).is_none());
    }
}
