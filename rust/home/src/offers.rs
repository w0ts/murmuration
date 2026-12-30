//! Which drones are on, whoever says so. Two sources come together, and each works alone:
//!
//! - our own call (call.rs): signed, with the drone's name as the radio has it
//! - the ExpressLRS Backpack: only that some drone is linked, never which one. That one has no name here, and gets none
//!
//! Nothing starts, stops or changes because of what is heard: it is shown, and the user presses. No clock, no files.
//!
//! What is heard comes as one datagram each to `run/home/drone.sock` (app/src/calls.rs has the door), as it was in the air:
//!
//! ```text
//! 31 bytes 1E FF FF FF ...     the data of a Bluetooth LE call
//! 29 bytes "TG" ...            the data of an ESP-NOW frame
//! elrs on <number of the link> what `Link::drone` of the ExpressLRS program says, at least every 2 s
//! elrs off
//! elrs unknown
//! ```

use crate::call::{Call, Heard, Name};
use crate::channels::Source;
use crate::fleet::Craft;
use crate::transmitters::Transmitters;

/// The longest datagram, and one byte more to see that one is longer
pub const DATAGRAM: usize = 64;
/// Two calls within this time: a radio that is there, not one that passes
const TWICE_MS: i64 = 3000;
/// Off the screen after the last one
const GONE_MS: i64 = 5000;

/// A radio whose drone is linked and not armed
#[derive(Clone, Debug)]
struct Seen {
    radio: u8,
    name: Name,
    at: i64,
    /// It was heard twice
    is_sure: bool,
}

/// What a radio was heard to say last, for its page
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// It is right; whether a drone is linked
    Right(bool),
    /// Another key than the one that is here
    WrongKey,
}

#[derive(Clone, Debug, Default)]
pub struct Offers {
    seen: Vec<Seen>,
    words: Vec<(u8, Word, i64)>,
    /// The Backpack says that one is linked, at that time
    elrs: Option<i64>,
}

/// What the pages show of it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    /// Places in the list of drones
    pub on: Vec<usize>,
    /// One is linked, and nobody knows which
    pub nameless: bool,
    /// The name on the radio of one that is not in the list, for its page
    pub unknown: Option<Name>,
    pub words: Vec<(u8, Word)>,
}

/// The one drone with this name on the radio. Two of them: nobody knows which one it is
fn place_of(crafts: &[Craft], name: &Name) -> Option<usize> {
    let mut all = crafts.iter().enumerate().filter(|(_, c)| c.radio.as_ref() == Some(name));
    let first = all.next().filter(|_| all.next().is_none());
    // DJI's own link says itself when one of its drones is on
    first.filter(|(_, c)| c.source != Source::Dji).map(|(i, _)| i)
}

impl Offers {
    pub fn hear(&mut self, data: &[u8], paired: &mut Transmitters, now: i64) {
        match data.strip_prefix(b"elrs ") {
            Some(word) => self.elrs(word, now),
            None => match paired.hear(data) {
                Heard::Call(call) => self.call(&call, now),
                Heard::False(radio) => self.say(radio, Word::WrongKey, now),
                Heard::Old | Heard::NotOurs => {}
            },
        }
    }

    fn elrs(&mut self, word: &[u8], now: i64) {
        let link = word.strip_prefix(b"on ").and_then(|n| std::str::from_utf8(n).ok()?.trim_end().parse::<u32>().ok());
        self.elrs = link.map(|_| now);
    }

    fn say(&mut self, radio: u8, word: Word, now: i64) {
        self.words.retain(|(r, ..)| *r != radio);
        self.words.push((radio, word, now));
    }

    fn call(&mut self, call: &Call, now: i64) {
        self.say(call.radio, Word::Right(call.linked), now);
        let was = self.seen.iter().position(|s| s.radio == call.radio).map(|i| self.seen.remove(i));
        if !call.linked || call.armed {
            return;
        }
        // another counter than the last one's: one that is not above it does not come here
        let again = was.filter(|w| w.name == call.name && now - w.at <= if w.is_sure { GONE_MS } else { TWICE_MS });
        self.seen.push(Seen { radio: call.radio, name: call.name, at: now, is_sure: again.is_some() });
    }

    /// Nobody listens, or nothing may be offered now: what was heard so far is not true for later
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// As it is now, for this list of drones
    pub fn shown(&self, crafts: &[Craft], now: i64) -> Shown {
        let is_fresh = |at: i64| now - at < GONE_MS;
        let sure = || self.seen.iter().filter(|s| s.is_sure && is_fresh(s.at));
        let mut on: Vec<usize> = sure().filter_map(|s| place_of(crafts, &s.name)).collect();
        on.sort_unstable();
        on.dedup();
        let is_new = |name: &Name| *name != Name::default() && crafts.iter().all(|c| c.radio.as_ref() != Some(name));
        let mut words: Vec<_> = self.words.iter().filter(|(.., at)| is_fresh(*at)).map(|(radio, word, _)| (*radio, *word)).collect();
        words.sort_unstable_by_key(|(radio, _)| *radio);
        Shown {
            nameless: on.is_empty() && (self.elrs.is_some_and(is_fresh) || sure().next().is_some()),
            unknown: sure().map(|s| s.name).find(is_new),
            on,
            words,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::name_of;
    use crate::call::tests::{bluetooth, espnow, linked, secret};
    use crate::call::Secret;

    fn craft(name: &str, radio: &str) -> Craft {
        Craft { source: Source::Analog, channel: "R5".into(), name: name.into(), radio: name_of(radio), ..Craft::default() }
    }

    struct World {
        offers: Offers,
        paired: Transmitters,
        crafts: Vec<Craft>,
        counter: u32,
    }

    impl World {
        fn new() -> Self {
            let paired = Transmitters::default().with(1, secret()).with(2, secret());
            Self { offers: Offers::default(), paired, crafts: vec![craft("Swift 75", "whoop"), craft("Merlin 3", "Merlin"), craft("maxi", "")], counter: 0 }
        }

        fn hear(&mut self, data: &[u8], now: i64) {
            self.offers.hear(data, &mut self.paired, now);
        }

        /// The next call of this radio
        fn call(&mut self, radio: u8, name: &str, now: i64) {
            self.with(radio, name, now, |c| c);
        }

        fn with(&mut self, radio: u8, name: &str, now: i64, other: impl FnOnce(Call) -> Call) {
            self.counter += 1;
            self.hear(&bluetooth(&secret(), &other(linked(radio, self.counter, name))), now);
        }

        fn on(&self, now: i64) -> Vec<usize> {
            self.offers.shown(&self.crafts, now).on
        }
    }

    #[test]
    fn two_calls_and_it_is_there_until_five_seconds_later() {
        let mut w = World::new();
        w.call(1, "whoop", 1000);
        assert_eq!(w.on(1000), []);
        w.call(1, "whoop", 1200);
        assert_eq!((w.on(1200), w.on(6199), w.on(6200)), (vec![0], vec![0], vec![]));
        // it went, and comes back: again two
        w.call(1, "whoop", 7000);
        assert_eq!(w.on(7000), []);
        w.call(1, "whoop", 7200);
        assert_eq!(w.on(7200), [0]);
        // too far apart
        let mut w = World::new();
        w.call(1, "whoop", 0);
        w.call(1, "whoop", 3001);
        assert_eq!(w.on(3001), []);
        w.call(1, "whoop", 6001);
        assert_eq!(w.on(6001), [0]);
    }

    #[test]
    fn the_same_call_again_is_one() {
        let mut w = World::new();
        let call = linked(1, 9, "whoop");
        (0..5).for_each(|i| w.hear(&bluetooth(&secret(), &call), i * 200));
        w.hear(&espnow(&secret(), &call), 1000);
        w.hear(&bluetooth(&secret(), &linked(1, 8, "whoop")), 1100);
        assert_eq!(w.on(1100), []);
        // nor does it keep a drone on the screen
        w.hear(&espnow(&secret(), &linked(1, 10, "whoop")), 1200);
        w.hear(&bluetooth(&secret(), &linked(1, 10, "whoop")), 6000);
        assert_eq!((w.on(6000), w.on(6200)), (vec![0], vec![]));
    }

    #[test]
    fn armed_or_not_linked_is_gone_at_once() {
        for other in [|c: Call| Call { armed: true, ..c }, |c: Call| Call { linked: false, ..c }] {
            let mut w = World::new();
            (0..3).for_each(|i| w.call(1, "whoop", i * 200));
            assert_eq!(w.on(400), [0]);
            w.with(1, "whoop", 600, other);
            assert_eq!(w.on(600), []);
            w.call(1, "whoop", 800);
            assert_eq!(w.on(800), []);
            w.call(1, "whoop", 1000);
            assert_eq!(w.on(1000), [0]);
        }
    }

    #[test]
    fn false_and_foreign_calls_change_nothing() {
        let mut w = World::new();
        (0..3).for_each(|i| w.call(1, "whoop", i * 200));
        let other = Secret::new([7; 32]).unwrap();
        w.hear(&bluetooth(&other, &Call { armed: true, ..linked(1, 99, "whoop") }), 500);
        w.hear(&bluetooth(&other, &linked(7, 99, "Merlin")), 500);
        [&b""[..], b"TG", b"$X<", b"elrs", &[0xff; DATAGRAM]].iter().for_each(|junk| w.hear(junk, 500));
        let shown = w.offers.shown(&w.crafts, 500);
        assert_eq!((shown.on, shown.nameless, shown.words), (vec![0], false, vec![(1, Word::WrongKey)]));
        w.call(1, "whoop", 600);
        assert_eq!(w.offers.shown(&w.crafts, 600).words, [(1, Word::Right(true))]);
    }

    #[test]
    fn only_a_name_that_one_drone_has() {
        let mut w = World::new();
        let hears = |w: &mut World, name: &str| {
            w.offers.forget();
            (0..2).for_each(|i| w.call(1, name, i * 200));
            w.offers.shown(&w.crafts, 200)
        };
        assert_eq!(hears(&mut w, "Merlin").on, [1]);
        // all ten letters count
        let shown = hears(&mut w, "Merlin 3");
        assert_eq!((shown.on, shown.nameless, shown.unknown), (vec![], true, name_of("Merlin 3")));
        // no name at all is not that of a drone without one
        let shown = hears(&mut w, "");
        assert_eq!((shown.on, shown.nameless, shown.unknown), (vec![], true, None));
        w.crafts[2].radio = name_of("Merlin");
        let shown = hears(&mut w, "Merlin");
        assert_eq!((shown.on, shown.nameless, shown.unknown), (vec![], true, None), "two have it");
        (w.crafts[2].radio, w.crafts[1].source) = (None, Source::Dji);
        assert_eq!(hears(&mut w, "Merlin").on, []);
    }

    #[test]
    fn two_radios_and_another_model() {
        let mut w = World::new();
        for i in 0..2 {
            w.call(2, "Merlin", i * 200);
            w.call(1, "whoop", i * 200);
        }
        assert_eq!(w.on(200), [0, 1]);
        // both for the same drone: once
        (2..4).for_each(|i| w.call(2, "whoop", i * 200));
        assert_eq!(w.on(600), [0]);
        // another model on the radio is another drone: two calls again
        w.offers.forget();
        w.call(1, "whoop", 1000);
        w.call(1, "Merlin", 1200);
        assert_eq!(w.on(1200), []);
        w.call(1, "Merlin", 1400);
        assert_eq!(w.on(1400), [1]);
    }

    #[test]
    fn the_backpack_names_none() {
        let mut w = World::new();
        w.crafts.truncate(1);
        w.hear(b"elrs on 3\n", 0);
        let shown = |w: &World, now| w.offers.shown(&w.crafts, now);
        assert_eq!((shown(&w, 0), shown(&w, 5000).nameless), (Shown { nameless: true, ..Shown::default() }, false));
        for word in [&b"elrs off"[..], b"elrs unknown", b"elrs on", b"elrs on x", b"elrs on \xff"] {
            w.hear(b"elrs on 3", 0);
            w.hear(word, 0);
            assert!(!shown(&w, 0).nameless, "{word:?}");
        }
        // our own call knows more
        w.hear(b"elrs on 4", 0);
        (0..2).for_each(|i| w.call(1, "whoop", i * 200));
        assert_eq!((shown(&w, 200).on, shown(&w, 200).nameless), (vec![0], false));
    }
}
