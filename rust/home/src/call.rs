//! "This drone is on", as the part in a radio's module bay calls it to everybody (version 1).
//! What is read here is foreign until its signature is right. No clock, no files.

use std::fmt;

use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;

/// Of a drone, as its radio has it: zeroes behind, and any bytes
pub const NAME: usize = 10;
pub type Name = [u8; NAME];

const VERSION: u8 = 1;
/// Version, radio, counter, flags, quality, a free byte and the name
const SIGNED: usize = 19;
const SIGNATURE: usize = 8;
const CONTENTS: usize = SIGNED + SIGNATURE;
/// In front of them over Bluetooth: length, maker's data, the number for tests
const BLUETOOTH: &[u8] = &[0x1e, 0xff, 0xff, 0xff];
/// And over ESP-NOW
const ESPNOW: &[u8] = b"TG";
const LINKED: u8 = 1;
const ARMED: u8 = 2;

const SECRET: usize = 32;
/// As somebody types it
pub const KEY_DIGITS: usize = 2 * SECRET;

/// The key that the goggles share with one radio. It never says what it is, but to `hex`
#[derive(Clone, PartialEq, Eq)]
pub struct Secret([u8; SECRET]);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}

impl Secret {
    /// `None`: no random numbers came
    pub fn new(random: [u8; SECRET]) -> Option<Self> {
        (random != [0; SECRET]).then_some(Self(random))
    }

    pub fn parse(hex: &str) -> Option<Self> {
        Self::new(unhex(hex)?)
    }

    /// For the file, and for the one page that shows it
    pub fn hex(&self) -> String {
        hex(&self.0)
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// So many bytes, and nothing else
pub fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let digits: Vec<u8> = text.chars().map(|c| c.to_digit(16).and_then(|d| u8::try_from(d).ok())).collect::<Option<_>>()?;
    let bytes: Vec<u8> = digits.as_chunks().0.iter().map(|[high, low]| high << 4 | low).collect();
    (digits.len() == 2 * N).then(|| bytes.try_into().ok())?
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Call {
    pub radio: u8,
    pub counter: u32,
    pub linked: bool,
    pub armed: bool,
    pub quality: u8,
    pub name: Name,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heard {
    Call(Call),
    /// The signature is right, and the counter is not above the last one: the same call once more, or an old one played back
    Old,
    /// It says that it is this radio, and has another key
    False(u8),
    /// Not our shape or version, or a radio that is not paired
    NotOurs,
}

fn contents(data: &[u8]) -> Option<&[u8; CONTENTS]> {
    data.strip_prefix(BLUETOOTH).or_else(|| data.strip_prefix(ESPNOW))?.try_into().ok()
}

fn is_signed(signed: &[u8], signature: &[u8], secret: &Secret) -> bool {
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(&secret.0) else { return false };
    mac.update(signed);
    // it takes as long for a wrong one as for a right one
    mac.verify_truncated_left(signature).is_ok()
}

/// `paired`: the key of this radio, and its last counter. The order is part of the format
pub fn hear<'k>(data: &[u8], paired: impl FnOnce(u8) -> Option<(&'k Secret, u32)>) -> Heard {
    let Some((signed, signature)) = contents(data).map(|all| all.split_at(SIGNED)) else { return Heard::NotOurs };
    let [version, radio, c0, c1, c2, c3, flags, quality, _, name @ ..] = signed else { return Heard::NotOurs };
    if *version != VERSION {
        return Heard::NotOurs;
    }
    let (Some((secret, last)), Ok(name)) = (paired(*radio), name.try_into()) else { return Heard::NotOurs };
    if !is_signed(signed, signature, secret) {
        return Heard::False(*radio);
    }
    let counter = u32::from_le_bytes([*c0, *c1, *c2, *c3]);
    if counter <= last {
        return Heard::Old;
    }
    Heard::Call(Call { radio: *radio, counter, linked: flags & LINKED != 0, armed: flags & ARMED != 0, quality: *quality, name })
}

/// Foreign text for the screen: without the zeroes behind, and what cannot be printed is a question mark
pub fn printable(name: &Name) -> String {
    let end = name.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    name[..end].iter().map(|b| if (b' '..=b'~').contains(b) { char::from(*b) } else { '?' }).collect()
}

/// As the radio has it: cut to its length, never within a letter. `None`: nothing is left
pub fn name_of(text: &str) -> Option<Name> {
    let text = crate::scan::cut(text.trim(), NAME).trim_end().as_bytes();
    let mut name = [0; NAME];
    name[..text.len()].copy_from_slice(text);
    (!text.is_empty()).then_some(name)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    const VECTORS: &str = include_str!("../testdata/calls.txt");

    pub(crate) fn secret() -> Secret {
        Secret::parse(&"5a".repeat(SECRET)).unwrap()
    }

    /// As the part in the bay makes it. `front`: how it comes
    fn made(front: &[u8], secret: &Secret, call: &Call) -> Vec<u8> {
        let mut signed = vec![VERSION, call.radio];
        signed.extend(call.counter.to_le_bytes());
        signed.extend([u8::from(call.linked) | u8::from(call.armed) << 1, call.quality, 0]);
        signed.extend(call.name);
        let mut mac = Hmac::<Sha256>::new_from_slice(&secret.0).unwrap();
        mac.update(&signed);
        [front, &signed[..], &mac.finalize().into_bytes()[..SIGNATURE]].concat()
    }

    pub(crate) fn linked(radio: u8, counter: u32, name: &str) -> Call {
        Call { radio, counter, linked: true, armed: false, quality: 90, name: name_of(name).unwrap_or_default() }
    }

    pub(crate) fn bluetooth(secret: &Secret, call: &Call) -> Vec<u8> {
        made(BLUETOOTH, secret, call)
    }

    pub(crate) fn espnow(secret: &Secret, call: &Call) -> Vec<u8> {
        made(ESPNOW, secret, call)
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    /// `name=value` of a line
    fn of<'t>(line: &'t str, name: &str) -> &'t str {
        line.split(' ').find_map(|word| word.strip_prefix(name)?.strip_prefix('=')).unwrap()
    }

    #[test]
    fn the_vectors_of_both_sides() {
        let key = Secret::parse(VECTORS.lines().find_map(|l| l.strip_prefix("key=")).unwrap()).unwrap();
        let says = |data: &[u8], radio: u8, last: u32| match hear(data, |r| (r == radio).then_some((&key, last))) {
            Heard::Call(_) => "ok",
            Heard::Old => "old",
            Heard::False(_) => "false",
            Heard::NotOurs => "not_ours",
        };
        let calls: Vec<_> = VECTORS.lines().filter(|l| l.starts_with("call ")).collect();
        for line in &calls {
            let (radio, last) = (of(line, "radio").parse().unwrap(), of(line, "last").parse().unwrap());
            assert_eq!(says(&bytes(of(line, "data")), radio, last), of(line, "says"), "{line}");
        }
        assert_eq!(calls.len(), 10);
        let other = bytes(of(VECTORS.lines().find(|l| l.starts_with("espnow ")).unwrap(), "data"));
        assert_eq!((says(&other, 1, 4096), says(&other, 1, 4097), says(&other, 2, 0)), ("ok", "old", "not_ours"));
        let first = hear(&bytes(of(calls[0], "data")), |_| Some((&key, 0)));
        let want = Call { radio: 1, counter: 4097, linked: true, armed: false, quality: 99, name: *b"Alpha\0\0\0\0\0" };
        assert_eq!((first, hear(&other, |_| Some((&key, 0)))), (Heard::Call(want), Heard::Call(want)));
        let Heard::Call(second) = hear(&bytes(of(calls[1], "data")), |_| Some((&key, 0))) else { panic!() };
        assert_eq!((second.counter, second.linked, second.armed, printable(&second.name)), (u32::MAX, true, true, "TenLetters".into()));
    }

    #[test]
    fn no_byte_of_it_can_be_changed() {
        let key = secret();
        for good in [bluetooth(&key, &linked(3, 9, "whoop")), espnow(&key, &linked(3, 9, "whoop"))] {
            let hears = |data: &[u8]| hear(data, |r| (r == 3).then_some((&key, 8)));
            assert!(matches!(hears(&good), Heard::Call(_)));
            for i in 0..good.len() {
                for bit in 0..8 {
                    let mut bad = good.clone();
                    bad[i] ^= 1 << bit;
                    assert!(matches!(hears(&bad), Heard::False(3) | Heard::NotOurs), "byte {i}, bit {bit}");
                }
                assert_eq!(hears(&good[..i]), Heard::NotOurs);
            }
            assert_eq!(hears(&[&good[..], &[0]].concat()), Heard::NotOurs);
        }
    }

    #[test]
    fn the_key_does_not_tell() {
        let key = secret();
        assert_eq!(format!("{key:?} {:?}", Some(&key)), "Secret Some(Secret)");
        assert_eq!(Secret::parse(&key.hex()), Some(key));
        let bad = ["", "5a", &"5a".repeat(33), &"5g".repeat(32), &"00".repeat(32), &format!("{} ", "5a".repeat(32)), &"é".repeat(32)];
        assert!(bad.into_iter().all(|text| Secret::parse(text).is_none()));
    }

    #[test]
    fn a_foreign_name_on_the_screen() {
        let of = |b: &[u8]| {
            let mut name = [0; NAME];
            name[..b.len()].copy_from_slice(b);
            printable(&name)
        };
        assert_eq!(
            [of(b"Swift 75"), of(b""), of(b"a\0b"), of(b"\x1b[2J\n\x7f"), of("né".as_bytes()), of(&[255; 10])].map(|s| s.replace('?', "#")),
            ["Swift 75", "", "a#b", "#[2J##", "n##", "##########"]
        );
        assert_eq!([name_of("Swift 75"), name_of(" ten letters "), name_of("  ")], [Some(*b"Swift 75\0\0"), Some(*b"ten letter"), None]);
        assert_eq!(name_of("123456789é"), Some(*b"123456789\0"), "never half a letter");
        assert_eq!(name_of("123456789 x"), Some(*b"123456789\0"), "no space at the end");
    }
}
