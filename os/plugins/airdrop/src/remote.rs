//! Whose buttons count: one page's at a time, on the page "Screen". It says who it is with a number of its own, not a secret: it has
//! shown the login and our pages' word already.

use std::net::IpAddr;
use std::time::{Duration, Instant};

/// What a page asks begins with this. Then in a line each: who, the number of its word, and the button that is held.
pub const KEYS: &[u8] = b"keys\n";
/// Without a press for so long another page may take over.
const KEEPS: Duration = Duration::from_secs(10);

#[derive(Debug, PartialEq)]
pub struct Word {
    who: u64,
    is_held: bool,
}

impl Word {
    pub fn parse(asks: &[u8]) -> Option<Word> {
        let text = std::str::from_utf8(asks.strip_prefix(KEYS)?).ok()?;
        let mut lines = text.split('\n');
        let who = lines.next()?.parse().ok()?;
        let held = lines.nth(1)?;
        let is_whole = lines.next().is_none();
        is_whole.then_some(Word {
            who,
            is_held: !held.is_empty(),
        })
    }
}

#[derive(Debug, PartialEq)]
pub enum Took {
    /// From now on.
    New,
    Own,
    Others,
}

#[derive(Default)]
pub struct Turn {
    /// Who, and the last press.
    has: Option<(u64, IpAddr, Instant)>,
}

impl Turn {
    /// Who only looks takes nothing.
    pub fn take(&mut self, word: &Word, peer: IpAddr, now: Instant) -> Took {
        let is_kept = |at: Instant| now.saturating_duration_since(at) < KEEPS;
        match self.has {
            Some((who, from, _)) if (who, from) == (word.who, peer) => {
                if word.is_held {
                    self.has = Some((who, from, now));
                }
                Took::Own
            }
            Some((_, _, at)) if is_kept(at) => Took::Others,
            _ if word.is_held => {
                self.has = Some((word.who, peer, now));
                Took::New
            }
            _ => Took::Own,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    fn word(who: u64, is_held: bool) -> Word {
        Word { who, is_held }
    }

    #[test]
    fn words() {
        assert_eq!(Word::parse(b"keys\n7\n1\nok"), Some(word(7, true)));
        assert_eq!(Word::parse(b"keys\n7\n2\n"), Some(word(7, false)));
        for bad in [
            &b"keys\n"[..],
            b"keys\n7",
            b"keys\n7\n1",
            b"keys\nx\n1\nok",
            b"keys\n7\n1\nok\nmore",
            b"keys\n7\n1\n\xff",
        ] {
            assert_eq!(Word::parse(bad), None);
        }
    }

    #[test]
    fn one_at_a_time() {
        let (mut turn, start) = (Turn::default(), Instant::now());
        assert_eq!(turn.take(&word(1, false), PEER, start), Took::Own);
        assert_eq!(turn.take(&word(2, true), PEER, start), Took::New);
        assert_eq!(turn.take(&word(1, true), PEER, start), Took::Others);
        assert_eq!(turn.take(&word(2, false), PEER, start), Took::Own);
        let elsewhere = IpAddr::V4([10, 0, 0, 9].into());
        assert_eq!(turn.take(&word(2, true), elsewhere, start), Took::Others);
        let later = start + KEEPS;
        assert_eq!(turn.take(&word(1, true), PEER, later), Took::New);
        assert_eq!(turn.take(&word(2, true), PEER, later), Took::Others);
    }
}
