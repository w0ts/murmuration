//! The name that a drone has in itself: Betaflight's craft name. The radio asks for it, the answer comes with the telemetry.
//! Foreign text, and not signed.

use std::fmt;

/// Betaflight's longest
const LONGEST: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnName([u8; LONGEST]);

impl OwnName {
    /// Without spaces around it. `None`: nothing, too long, or something that cannot be printed
    pub fn new(text: &[u8]) -> Option<Self> {
        let text = text.trim_ascii();
        let mut name = [0; LONGEST];
        let is_right = !text.is_empty() && text.iter().all(|b| (b' '..=b'~').contains(b));
        name.get_mut(..text.len()).filter(|_| is_right)?.copy_from_slice(text);
        Some(Self(name))
    }
}

impl fmt::Display for OwnName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().take_while(|b| **b != 0).try_for_each(|b| write!(f, "{}", char::from(*b)))
    }
}

/// So long after the last word it still counts
const GONE_MS: i64 = 5000;

/// What the linked drone says of itself, and the link that it came through. It counts while both are said again and again
#[derive(Clone, Debug, Default)]
pub struct Told {
    /// Its number, and when it was said last
    link: Option<(u32, i64)>,
    name: Option<(OwnName, i64)>,
}

impl Told {
    /// `None`: there is none. Another number is another drone, or this one after a long silence
    pub fn link(&mut self, number: Option<u32>, now: i64) {
        self.name = self.name.filter(|_| number.is_some() && self.link.map(|(n, _)| n) == number);
        self.link = number.map(|n| (n, now));
    }

    /// Without a link nobody knows whose it is
    pub fn name(&mut self, text: &[u8], now: i64) {
        self.name = OwnName::new(text).filter(|_| self.is_linked(now)).map(|name| (name, now));
    }

    fn is_linked(&self, now: i64) -> bool {
        self.link.is_some_and(|(_, at)| now - at < GONE_MS)
    }

    pub fn now(&self, now: i64) -> Option<OwnName> {
        self.name.filter(|(_, at)| self.is_linked(now) && now - at < GONE_MS).map(|(name, _)| name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_printed_and_fits() {
        let text = |t: &[u8]| OwnName::new(t).map(|n| n.to_string());
        assert_eq!(text(b" Kestrel 5\n").as_deref(), Some("Kestrel 5"));
        assert_eq!(text(b"a=b|c~0123456789").as_deref(), Some("a=b|c~0123456789"));
        for bad in [&b""[..], b"   ", b"12345678901234567", b"a\0b", b"a\nb", b"\x1b[2J", b"caf\xc3\xa9", b"\x7f"] {
            assert_eq!(text(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn only_of_the_link_that_is_on() {
        let is = |t: &Told, now: i64| t.now(now).map(|n| n.to_string()).unwrap_or_default();
        let mut t = Told::default();
        t.name(b"Kestrel", 0);
        t.link(Some(1), 0);
        assert_eq!(is(&t, 0), "", "before any link");
        t.name(b"Kestrel", 100);
        t.link(Some(1), 200);
        assert_eq!([is(&t, 200), is(&t, 100 + GONE_MS)], ["Kestrel", ""]);
        // the name goes on, and the link does not
        t.name(b"Kestrel", 4000);
        assert_eq!([is(&t, 4000), is(&t, 200 + GONE_MS)], ["Kestrel", ""]);
        for other in [None, Some(2)] {
            t.link(Some(1), 5000);
            t.name(b"Kestrel", 5000);
            t.link(other, 5000);
            assert_eq!(is(&t, 5000), "", "{other:?}");
            t.link(Some(1), 5000);
            assert_eq!(is(&t, 5000), "", "nor when the first one is back");
        }
        t.name(b"Kestrel", 5000);
        t.name(b"\x1b[2J", 5000);
        assert_eq!(is(&t, 5000), "", "what cannot be shown is no name, and not the one before");
    }
}
