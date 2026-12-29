//! What goes between the kernel's queue and us (netlink, subsystem 3).

use crate::packet::bytes;
use crate::queue::NUMBER;

const ERROR: u16 = 2;
const PACKET: u16 = 3 << 8;
const VERDICT: u16 = 3 << 8 | 1;
const CONFIG: u16 = 3 << 8 | 2;
const REQUEST: u16 = 1;
const ACKNOWLEDGE: u16 = 4;
/// Enough for a DNS answer and for the first message of a connection.
const COPIED: u32 = 2048;
const WAITING: u32 = 1024;
const FAIL_OPEN: u32 = 1;
const AT_INPUT: u8 = 1;

#[derive(Debug, PartialEq)]
pub enum Heard<'a> {
    Packet {
        id: u32,
        incoming: bool,
        data: &'a [u8],
    },
    /// The answer to a request: 0 or the kernel's error number.
    Answer(i32),
}

fn part(kind: u16, inside: &[u8]) -> Vec<u8> {
    let mut all = (inside.len() as u16 + 4).to_ne_bytes().to_vec();
    all.extend(kind.to_ne_bytes());
    all.extend(inside);
    all.resize(all.len().next_multiple_of(4), 0);
    all
}

fn message(kind: u16, flags: u16, parts: &[Vec<u8>]) -> Vec<u8> {
    let inside = parts.concat();
    let mut all = (inside.len() as u32 + 20).to_ne_bytes().to_vec();
    all.extend(kind.to_ne_bytes());
    all.extend((REQUEST | flags).to_ne_bytes());
    all.extend([0; 8]);
    // any family, version 0, and which queue
    all.extend([0, 0]);
    all.extend(NUMBER.to_be_bytes());
    all.extend(inside);
    all
}

/// Each has to be answered with 0 before the next.
pub fn requests() -> [Vec<u8>; 3] {
    let ask = |parts: &[Vec<u8>]| message(CONFIG, ACKNOWLEDGE, parts);
    let copy = [&COPIED.to_be_bytes()[..], &[2]].concat();
    [
        ask(&[part(1, &[1, 0, 0, 0])]),
        ask(&[part(2, &copy), part(3, &WAITING.to_be_bytes())]),
        ask(&[
            part(4, &FAIL_OPEN.to_be_bytes()),
            part(5, &FAIL_OPEN.to_be_bytes()),
        ]),
    ]
}

pub fn verdict(id: u32, pass: bool) -> Vec<u8> {
    let what = [u32::from(pass).to_be_bytes(), id.to_be_bytes()].concat();
    message(VERDICT, 0, &[part(2, &what)])
}

/// The messages in what one read gave.
pub fn heard(mut data: &[u8]) -> Vec<Heard<'_>> {
    let mut all = vec![];
    while let Some((one, rest)) = split(data) {
        all.extend(understood(one));
        data = rest;
    }
    all
}

fn split(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let length = u32::from_ne_bytes(bytes(data, 0)?) as usize;
    let one = data.get(..length).filter(|_| length >= 16)?;
    Some((one, data.get(length.next_multiple_of(4)..).unwrap_or(&[])))
}

fn understood(one: &[u8]) -> Option<Heard<'_>> {
    match u16::from_ne_bytes(bytes(one, 4)?) {
        ERROR => Some(Heard::Answer(i32::from_ne_bytes(bytes(one, 16)?))),
        PACKET => {
            let (mut head, mut data) = (None, &[][..]);
            let mut parts = one.get(20..)?;
            while let Some(length) = bytes(parts, 0).map(u16::from_ne_bytes) {
                let length = usize::from(length);
                let inside = parts.get(4..length)?;
                match u16::from_ne_bytes(bytes(parts, 2)?) & 0x3fff {
                    1 => head = Some((u32::from_be_bytes(bytes(inside, 0)?), *inside.get(6)?)),
                    10 => data = inside,
                    _ => {}
                }
                parts = parts.get(length.next_multiple_of(4)..).unwrap_or(&[]);
            }
            let (id, hook) = head?;
            Some(Heard::Packet {
                id,
                incoming: hook == AT_INPUT,
                data,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> Vec<u8> {
        let head = [&9u32.to_be_bytes()[..], &[8, 0, AT_INPUT]].concat();
        let mut m = message(
            PACKET,
            0,
            &[part(1, &head), part(10, b"hello"), part(77, b"?")],
        );
        m.extend(message(ERROR, 0, &[]));
        m
    }

    #[test]
    fn a_packet_and_an_answer() {
        let all = packet();
        let data = heard(&all);
        let first = Heard::Packet {
            id: 9,
            incoming: true,
            data: b"hello",
        };
        assert_eq!(data[0], first);
        assert!(matches!(data[1], Heard::Answer(_)));
    }

    #[test]
    fn what_we_say() {
        for r in requests() {
            assert_eq!(r.len(), u32::from_ne_bytes(bytes(&r, 0).unwrap()) as usize);
            assert_eq!(r[18..20], NUMBER.to_be_bytes());
        }
        // 1 is pass, then the packet's number
        assert_eq!(verdict(9, true)[24..], [0, 0, 0, 1, 0, 0, 0, 9]);
        assert_eq!(verdict(9, false)[24..], [0, 0, 0, 0, 0, 0, 0, 9]);
    }

    #[test]
    fn wild_messages_do_no_harm() {
        let good = packet();
        for n in 0..good.len() {
            heard(&good[..n]);
        }
        let mut random = crate::testing::Random::new(4);
        for _ in 0..100_000 {
            let mut bad = good.clone();
            let at = random.below(bad.len());
            bad[at] = random.next() as u8;
            heard(&bad);
        }
    }
}
