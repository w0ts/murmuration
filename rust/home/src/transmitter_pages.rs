//! The radios that say themselves which drone is on, each with a key of its own: rows on the page of ELRS Backpack, which hears them in the
//! radio's module bay (mods/backpack/src/home.c), while it is on. Nothing else hears them, and there is no other switch. A radio's key is
//! made here and seen on one page, once, until it is saved; after that nobody gets to see it again.
//!
//! That page is not for others: it is closed to the web page (web.rs), and shows no key while the goggles' screen is sent to somebody.

use home_ui::Key;

use crate::call::Secret;
use crate::home::{Home, Place, Wish};
use crate::kit::{BAD, DIM, GOOD};
use crate::offers::Word;
use crate::rows::{Page, Row};
use crate::services::{Service, BACKPACK};
use crate::transmitters::MOST;

/// Behind all rows of the service itself (service_page.rs)
const PAIR: i32 = 1000;
/// And the radio's number
const RADIO: i32 = PAIR;

const STATUS: i32 = 1;
const NEW_KEY: i32 = 2;
const DELETE: i32 = 3;

const CANCEL: i32 = 1;
const YES: i32 = 2;
/// The rows with the digits
const DIGITS: i32 = 10;
const IN_A_ROW: usize = 16;
const TOGETHER: usize = 4;

/// Not saved yet
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewKey {
    pub radio: u8,
    pub secret: Secret,
}

/// A drone can have the name that such a radio says
pub fn is_used(h: &Home) -> bool {
    h.services.runs(BACKPACK) || !h.radios.is_empty()
}

fn hears(s: Option<&Service>) -> bool {
    s.is_some_and(|s| s.id == BACKPACK && s.is_on())
}

fn title(radio: usize) -> String {
    format!("Radio {radio}")
}

/// How one stands, from its last call
fn stands(h: &Home, radio: u8) -> (&'static str, u32) {
    match h.calls.words.iter().find(|(r, _)| *r == radio) {
        Some((_, Word::Right(true))) => ("Drone linked", GOOD),
        Some((_, Word::Right(false))) => ("No drone", GOOD),
        Some((_, Word::WrongKey)) => ("Wrong key", BAD),
        None => ("No signal", DIM),
    }
}

// ---- the list, on the service's page ----

pub fn rows<'a>(h: &Home, s: Option<&Service>) -> Vec<Row<'a>> {
    if !hears(s) {
        return vec![];
    }
    let radio = |r: &u8| {
        let (word, color) = stands(h, *r);
        Row::new(RADIO + i32::from(*r), title((*r).into())).value(word).color(color)
    };
    let full = if h.radios.len() >= MOST { "List full" } else { "" };
    h.radios.iter().map(radio).chain([Row::new(PAIR, "Pair radio").help("New key for the ESP32").state(full)]).collect()
}

/// `None`: the row is the service's own
pub fn press_row(h: &Home, s: Option<&Service>, id: i32, key: Key) -> Option<Vec<Wish>> {
    let radio = usize::try_from(id - RADIO).ok()?;
    Some(match radio {
        _ if key != Key::Ok || !hears(s) => vec![],
        0 => next(&h.radios).map(Wish::MakeKey).into_iter().collect(),
        _ => vec![Wish::Enter(Place::Radio, radio)],
    })
}

/// The number of a new one
fn next(radios: &[u8]) -> Option<u8> {
    (1..=u8::MAX).find(|n| !radios.contains(n)).filter(|_| radios.len() < MOST)
}

// ---- one of them ----

fn number(h: &Home, at: usize) -> Option<u8> {
    u8::try_from(at).ok().filter(|r| h.radios.contains(r))
}

pub fn one<'a>(h: &Home, at: usize) -> Page<'a> {
    let mut page = Page::new(title(at), "");
    let Some(radio) = number(h, at) else { return page };
    let (word, color) = stands(h, radio);
    page.rows =
        vec![Row::new(STATUS, "Status").value(word).color(color), Row::new(NEW_KEY, "New key").help("Replaces current key"), Row::new(DELETE, "Delete radio")];
    page
}

pub fn press_one(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    let Some(radio) = number(h, at).filter(|_| key == Key::Ok) else { return vec![] };
    match id {
        NEW_KEY => vec![Wish::MakeKey(radio)],
        DELETE => vec![Wish::Enter(Place::RadioDelete, at)],
        _ => vec![],
    }
}

pub fn delete<'a>(at: usize) -> Page<'a> {
    let mut page = Page::new(format!("Delete radio {at}?"), "New key required to pair again.");
    page.rows = vec![Row::new(CANCEL, "Cancel"), Row::new(YES, "Delete")];
    page
}

pub fn press_delete(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match (id, number(h, at)) {
        _ if key != Key::Ok => vec![],
        (YES, Some(radio)) => vec![Wish::DropRadio(radio)],
        _ => vec![Wish::Leave],
    }
}

// ---- its key ----

/// Why the key must not be on the screen now: who else sees that
pub fn is_watched(h: &Home) -> Option<String> {
    if h.is_toured {
        return Some("Screen capture running".into());
    }
    h.services.shows_screen().map(|name| format!("Turn off first: {name}"))
}

fn groups(digits: &str) -> String {
    let all: Vec<char> = digits.chars().collect();
    all.chunks(TOGETHER).map(|four| four.iter().collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// The digits are values: a row's label goes further than the screen (list::tells)
pub fn key<'a>(h: &Home) -> Page<'a> {
    let cancel = Row::new(CANCEL, "Cancel");
    // another page was over this one meanwhile
    let Some(new) = &h.new_key else {
        let mut page = Page::new("Key for radio", "Key deleted.");
        page.rows = vec![cancel];
        return page;
    };
    if let Some(why) = is_watched(h) {
        let mut page = Page::new(format!("Key for radio {}", new.radio), format!("Key hidden. {why}"));
        page.rows = vec![cancel];
        return page;
    }
    let mut page = Page::new(format!("Key for radio {}", new.radio), format!("ESP32 on USB, 115200 baud: key {} <64 digits>", new.radio));
    let hex = new.secret.hex();
    page.rows = (0..hex.len() / IN_A_ROW)
        .zip(DIGITS..)
        .map(|(i, id)| {
            let from = i * IN_A_ROW;
            Row::new(id, format!("Digits {}-{}", from + 1, from + IN_A_ROW)).value(groups(&hex[from..from + IN_A_ROW]))
        })
        .collect();
    page.rows.extend([Row::new(YES, "Save").state("Key shown only once"), cancel]);
    page
}

pub fn press_key(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        _ if key != Key::Ok => vec![],
        YES if h.new_key.is_some() && is_watched(h).is_none() => vec![Wish::KeepKey],
        CANCEL => vec![Wish::Leave],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::call::tests::secret;
    use crate::home::Nav;
    use crate::services::Phase;

    fn labels(page: &Page) -> Vec<String> {
        page.rows.iter().map(|r| r.label.as_deref().unwrap_or_default().to_owned()).collect()
    }

    fn all_text(page: &Page) -> String {
        let rows = page.rows.iter().map(|r| format!("{} {} {}", r.label.as_deref().unwrap_or_default(), r.help, r.value));
        format!("{} {} {}", page.title, page.note, rows.collect::<Vec<_>>().join(" ")).replace(' ', "")
    }

    fn service(id: &str, phase: Phase) -> Service {
        Service { id: id.into(), phase, ..Service::default() }
    }

    #[test]
    fn only_while_the_backpack_is_on() {
        let mut h = Home { radios: vec![1], ..Home::default() };
        for (phase, is_on) in
            [(Phase::Off, false), (Phase::Waiting, true), (Phase::Starting, true), (Phase::On, true), (Phase::Stopping, false), (Phase::Failed, false)]
        {
            h.services.list = vec![service("network", Phase::On), service(BACKPACK, phase)];
            let of = |at| Nav { place: Place::Service, at, ..Nav::default() };
            let has = |at| labels(&crate::list::page(&h, &of(at))).ends_with(&["Radio 1".into(), "Pair radio".into()]);
            assert_eq!((has(0), has(1), has(2)), (false, is_on, false), "{phase:?}");
            assert_eq!(crate::list::press(&h, &of(1), PAIR, Key::Ok), if is_on { vec![Wish::MakeKey(2)] } else { vec![] }, "{phase:?}");
            assert!(crate::list::press(&h, &of(0), PAIR, Key::Ok).is_empty());
            // its own switch is the first row as before
            assert!(matches!(&crate::list::press(&h, &of(1), 1, Key::Ok)[..], [Wish::Ask { what: "on" | "off", .. }]));
            assert!(is_used(&h) && is_used(&Home { services: h.services.clone(), ..Home::default() }) == is_on);
        }
    }

    #[test]
    fn radios_come_and_go() {
        let mut h = Home { radios: vec![1, 3], ..Home::default() };
        h.calls.words = vec![(3, Word::WrongKey)];
        let s = service(BACKPACK, Phase::On);
        let (rows, press) = (|h: &Home| rows(h, Some(&s)), |h: &Home, id, key| press_row(h, Some(&s), id, key).unwrap());
        assert_eq!(rows(&h).iter().map(|r| &*r.value).collect::<Vec<_>>(), ["No signal", "Wrong key", ""]);
        assert_eq!(press(&h, PAIR, Key::Ok), [Wish::MakeKey(2)]);
        assert_eq!(press(&h, RADIO + 3, Key::Ok), [Wish::Enter(Place::Radio, 3)]);
        assert_eq!((press(&h, PAIR, Key::Right), press_row(&h, Some(&s), PAIR - 1, Key::Ok)), (vec![], None));
        assert_eq!(press_one(&h, 3, NEW_KEY, Key::Ok), [Wish::MakeKey(3)]);
        assert_eq!(press_one(&h, 3, DELETE, Key::Ok), [Wish::Enter(Place::RadioDelete, 3)]);
        assert_eq!((press_delete(&h, 3, CANCEL, Key::Ok), press_delete(&h, 3, YES, Key::Ok)), (vec![Wish::Leave], vec![Wish::DropRadio(3)]));
        assert_eq!((press_delete(&h, 3, YES, Key::Right), press_one(&h, 2, DELETE, Key::Ok)), (vec![], vec![]));
        h.radios = vec![1, 2, 3, 4];
        assert_eq!((press(&h, PAIR, Key::Ok), &*rows(&h).last().unwrap().state), (vec![], "List full"));
    }

    #[test]
    fn the_key_is_seen_by_the_wearer_only() {
        let mut h = Home { new_key: Some(NewKey { radio: 2, secret: secret() }), ..Home::default() };
        let digits = "5a".repeat(32);
        assert!(all_text(&key(&h)).replace("Digits", "").contains(&"5a".repeat(8)));
        assert_eq!(key(&h).rows.iter().filter(|r| r.id >= DIGITS).map(|r| r.value.replace(' ', "")).collect::<String>(), digits);
        // nothing in a label: that goes to the walk through the pages
        assert!(labels(&key(&h)).iter().all(|l| !l.contains("5a")));
        assert_eq!(press_key(&h, YES, Key::Ok), [Wish::KeepKey]);
        assert_eq!((press_key(&h, DIGITS, Key::Ok), press_key(&h, CANCEL, Key::Ok)), (vec![], vec![Wish::Leave]));
        h.services.there = true;
        for id in ["airdrop", "screencast", "airplaytv"] {
            for phase in [Phase::On, Phase::Waiting, Phase::Starting, Phase::Stopping] {
                h.services.list = vec![Service { id: id.into(), name: "Sharing".into(), phase, ..Service::default() }];
                assert_eq!((labels(&key(&h)), &*key(&h).note), (vec!["Cancel".into()], "Key hidden. Turn off first: Sharing"));
                assert!(!all_text(&key(&h)).contains("5a5a") && press_key(&h, YES, Key::Ok).is_empty());
            }
        }
        h.services.list[0].phase = Phase::Off;
        assert_eq!(is_watched(&h), None);
        h.is_toured = true;
        assert!(is_watched(&h).is_some() && !all_text(&key(&h)).contains("5a5a"));
        // the services do not answer: nobody knows
        (h.is_toured, h.services.seen, h.services.there) = (false, true, false);
        assert!(is_watched(&h).is_some());
    }
}
