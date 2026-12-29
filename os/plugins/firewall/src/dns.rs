//! What a DNS packet asks for, and the addresses it answers with. Nothing else of it is looked at.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use crate::packet::{bytes, number};

#[derive(Debug, PartialEq)]
pub struct Message {
    pub id: u16,
    pub is_answer: bool,
    pub name: String,
    pub addresses: Vec<IpAddr>,
}

const RECORDS: u16 = 64;
const LONGEST_NAME: usize = 253;

pub fn parse(data: &[u8]) -> Option<Message> {
    let (questions, answers) = (number(data, 4)?, number(data, 6)?);
    if questions != 1 {
        return None;
    }
    let (name, mut at) = name(data, 12)?;
    // its kind and class are there too, else it is no question
    bytes::<4>(data, at)?;
    at += 4;
    let is_answer = *data.get(2)? & 0x80 != 0;
    let mut addresses = vec![];
    if is_answer {
        for _ in 0..answers.min(RECORDS) {
            // an answer that is cut off still has what came before
            let Some((address, next)) = record(data, at) else {
                break;
            };
            addresses.extend(address);
            at = next;
        }
    }
    Some(Message {
        id: number(data, 0)?,
        is_answer,
        name,
        addresses,
    })
}

fn record(data: &[u8], at: usize) -> Option<(Option<IpAddr>, usize)> {
    let at = after_name(data, at)?;
    let length = usize::from(number(data, at + 8)?);
    let inside = data.get(at + 10..at + 10 + length)?;
    let address = match (number(data, at)?, length) {
        (1, 4) => bytes::<4>(inside, 0).map(|b| Ipv4Addr::from(b).into()),
        (28, 16) => bytes::<16>(inside, 0).map(|b| Ipv6Addr::from(b).to_canonical()),
        _ => None,
    };
    Some((address, at + 10 + length))
}

fn after_name(data: &[u8], mut at: usize) -> Option<usize> {
    loop {
        match *data.get(at)? {
            0 => return Some(at + 1),
            n if n < 64 => at += usize::from(n) + 1,
            n if n >= 192 => return Some(at + 2),
            _ => return None,
        }
    }
}

/// The name and where it ends. A name of a question refers to nothing.
fn name(data: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut name = String::new();
    loop {
        let length = usize::from(*data.get(at)?);
        at += 1;
        if length == 0 {
            break;
        }
        if length >= 64 {
            return None;
        }
        if !name.is_empty() {
            name.push('.');
        }
        name.push_str(&clean(data.get(at..at + length)?));
        at += length;
        if name.len() > LONGEST_NAME {
            return None;
        }
    }
    (!name.is_empty()).then_some((name, at))
}

/// Only what a host name may have: it is shown and saved.
pub fn clean(name: &[u8]) -> String {
    let fine = |b: &u8| b.is_ascii_alphanumeric() || b"-_.".contains(b);
    name.iter()
        .map(|b| {
            if fine(b) {
                b.to_ascii_lowercase() as char
            } else {
                '?'
            }
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn made(id: u16, name: &str, addresses: Option<&[IpAddr]>) -> Vec<u8> {
        let mut m = id.to_be_bytes().to_vec();
        m.extend([if addresses.is_some() { 0x81 } else { 1 }, 0, 0, 1, 0]);
        m.push(addresses.map_or(0, |a| a.len() as u8));
        m.extend([0; 4]);
        for part in name.split('.') {
            m.push(part.len() as u8);
            m.extend(part.as_bytes());
        }
        m.extend([0, 0, 1, 0, 1]);
        for address in addresses.unwrap_or_default() {
            let (kind, inside) = match address {
                IpAddr::V4(a) => (1, a.octets().to_vec()),
                IpAddr::V6(a) => (28, a.octets().to_vec()),
            };
            m.extend([0xc0, 12, 0, kind, 0, 1, 0, 0, 0, 9, 0, inside.len() as u8]);
            m.extend(inside);
        }
        m
    }

    #[test]
    fn a_question_and_its_answer() {
        let q = parse(&made(7, "Api.Example.com", None)).unwrap();
        assert_eq!(
            (q.id, q.is_answer, q.name.as_str()),
            (7, false, "api.example.com")
        );
        let addresses = [
            "203.0.113.9".parse().unwrap(),
            "2001:db8::9".parse().unwrap(),
        ];
        let a = parse(&made(7, "api.example.com", Some(&addresses))).unwrap();
        assert_eq!((a.is_answer, &a.addresses[..]), (true, &addresses[..]));
    }

    #[test]
    fn hostile_messages_do_no_harm() {
        let good = made(7, "a.example.com", Some(&["203.0.113.9".parse().unwrap()]));
        for n in 0..good.len() {
            parse(&good[..n]);
        }
        let mut random = crate::testing::Random::new(2);
        for _ in 0..200_000 {
            let mut bad = good.clone();
            for _ in 0..3 {
                let at = random.below(bad.len());
                bad[at] = random.next() as u8;
            }
            if let Some(m) = parse(&bad) {
                assert!(m.name.len() <= LONGEST_NAME && m.addresses.len() <= RECORDS.into());
                assert!(!m.name.contains(['\t', '\n', ' ', '\u{1b}']));
            }
        }
        // a name that refers to itself
        let mut endless = made(1, "a.b", None);
        endless[12] = 0xc0;
        endless[13] = 12;
        assert_eq!(parse(&endless), None);
    }
}
