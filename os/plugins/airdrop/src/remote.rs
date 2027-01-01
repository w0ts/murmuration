//! Whose buttons count: the page's that has pressed last, on the page "Screen". It says who it is with a number of its own, not a secret:
//! it has shown the login and our pages' word already. Only who has logged in, or is on the cable, presses.

use std::net::IpAddr;
use std::time::{Duration, Instant};

/// What a page asks begins with this. Then in a line each: who, the number of its word, and the button that is held. After it the
/// words before that no answer has come to, each with its number: Home reads them.
pub const KEYS: &[u8] = b"keys\n";
/// To a guest of a trusted network.
pub const NEEDED: &str = "Remote control: Password needed";
/// After so long without a press the next one is told in the log again.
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
        // a press that was overtaken is one, too
        let is_held = !held.is_empty() | lines.any(|l| !l.ends_with(' '));
        Some(Word { who, is_held })
    }
}

/// Which button took them, for the log: the oldest press of those in there. Of a stranger's text only what is a button.
pub fn button(asks: &[u8]) -> &'static str {
    const ALL: [&str; 6] = ["up", "down", "left", "right", "ok", "back"];
    let text = std::str::from_utf8(asks).unwrap_or("");
    let mut lines = text.split('\n').skip(3);
    let newest = lines.next();
    let held = lines
        .filter_map(|l| Some(l.split_once(' ')?.1))
        .chain(newest);
    let names = held.filter_map(|h| h.split(['@', '#']).next());
    names
        .filter(|name| !name.is_empty())
        .map(|name| ALL.into_iter().find(|b| *b == name).unwrap_or("?"))
        .next()
        .unwrap_or("?")
}

/// Who presses: its number, from where, and whether over the cable.
type Place = (IpAddr, bool);

#[derive(Default)]
pub struct Turn {
    /// And the last press.
    has: Option<(u64, Place, Instant)>,
}

impl Turn {
    /// Whether another one has the buttons from now on. Who only looks takes nothing.
    pub fn take(&mut self, word: &Word, place: Place, now: Instant) -> bool {
        let is_kept = |at: Instant| now.saturating_duration_since(at) < KEEPS;
        let is_new = !matches!(self.has, Some((who, from, at)) if (who, from) == (word.who, place) && is_kept(at));
        if word.is_held {
            self.has = Some((word.who, place, now));
        }
        word.is_held && is_new
    }

    /// What Home is told for who was there and may not press any more: nothing is held. `None`: another one had the buttons.
    pub fn let_go(&mut self, is_its: impl Fn(IpAddr, bool) -> bool) -> Option<Vec<u8>> {
        let (who, ..) = self
            .has
            .take_if(|(_, (peer, cable), _)| is_its(*peer, *cable))?;
        Some([KEYS, format!("{who}\n0\n").as_bytes()].concat())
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
        assert_eq!(Word::parse(b"keys\n7\n2\n\n1 ok"), Some(word(7, true)));
        assert_eq!(Word::parse(b"keys\n7\n2\n\n1 "), Some(word(7, false)));
        for bad in [
            &b"keys\n"[..],
            b"keys\n7",
            b"keys\n7\n1",
            b"keys\nx\n1\nok",
            b"keys\n7\n1\n\xff",
        ] {
            assert_eq!(Word::parse(bad), None);
        }
    }

    #[test]
    fn the_button_for_the_log() {
        for (asks, name) in [
            (&b"keys\n7\n1\ndown"[..], "down"),
            (b"keys\n7\n1,500\nright#12", "right"),
            (b"keys\n7\n1\nok@960,540,3", "ok"),
            (b"keys\n7\n3\n\n1 back\n2 ", "back"),
            (b"keys\n7\n3\nup\n1 \n2 back", "back"),
            (b"keys\n7\n1\nx\x1b[2J", "?"),
            (b"keys\n7\n1\n", "?"),
            (b"\xff", "?"),
        ] {
            assert_eq!(button(asks), name);
        }
    }

    #[test]
    fn the_last_press_has_the_buttons() {
        let (mut turn, now) = (Turn::default(), Instant::now());
        let (here, cable) = ((PEER, false), (PEER, true));
        assert!(!turn.take(&word(1, false), here, now), "it only looks");
        assert!(turn.take(&word(1, true), here, now) && !turn.take(&word(1, true), here, now));
        assert!(turn.take(&word(2, true), here, now) && turn.take(&word(1, true), here, now));
        assert!(turn.take(&word(1, true), cable, now), "from elsewhere");
        assert!(turn.take(&word(1, true), cable, now + KEEPS));
    }

    #[test]
    fn what_is_held_ends_with_the_login() {
        let (mut turn, now) = (Turn::default(), Instant::now());
        assert_eq!(turn.let_go(|_, _| true), None);
        turn.take(&word(7, true), (PEER, true), now);
        assert_eq!(
            turn.let_go(|_, is_cable| !is_cable),
            None,
            "the cable needs none"
        );
        turn.take(&word(7, true), (PEER, false), now);
        let words = turn.let_go(|_, is_cable| !is_cable).unwrap();
        assert_eq!(words, b"keys\n7\n0\n");
        assert_eq!(Word::parse(&words), Some(word(7, false)));
    }
}
