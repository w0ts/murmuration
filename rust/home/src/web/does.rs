//! What a row can do in a browser: what a press on it would do on the goggles decides.

use home_ui::Key;

use super::{pages, rights, service, streaming, May, JOINS, MOVES, NEW_LINKS};
use crate::call::KEY_DIGITS;
use crate::home::{Home, Nav, Place, Typed, Wish};
use crate::press_word;
use crate::rows::Row;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Does {
    /// To be read
    Nothing,
    Go(String),
    /// Left and Right
    Turn,
    /// One button, with this on it
    Press(String),
    Type {
        secret: bool,
        text: String,
        most: usize,
        /// Where the row's name does not say what is typed
        title: Option<&'static str>,
    },
}

/// And what stands before it
pub(super) struct Done {
    pub does: Does,
    pub needs: May,
    /// Asked in the browser first
    pub question: Option<&'static str>,
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

fn button(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> String {
    let named = match wishes {
        // on the goggles its page opens again behind it
        _ if place == Place::Channel => Some("Select"),
        [Wish::Ask { what: "press", a, .. }] if NEW_LINKS.contains(&&**a) => Some("Create"),
        [Wish::Ask { what: "press", a, .. }] if a.starts_with(JOINS) => Some("Join"),
        [Wish::Ask { what: "press", a, .. }] => streaming::tv_word(a).or_else(|| MOVES.iter().find(|(id, _)| id == a).map(|(_, word)| *word)),
        _ => None,
    };
    let word = || press_word::of(h, &Nav { place, at, ..Nav::default() }, wishes);
    capital(named.unwrap_or_else(|| Some(word()).filter(|w| !w.is_empty()).unwrap_or("select")))
}

/// A press that only shows it on the goggles, or that a service does nothing with
pub(super) fn is_nothing(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> bool {
    match wishes {
        [] | [Wish::Uncover(_)] => true,
        // a network that is known, too
        [Wish::Ask { what: "press", a, .. }] if a.starts_with(JOINS) => false,
        [Wish::Ask { what: "press", a, .. }] => crate::service_page::press_word(service(h, place, at), a).is_empty(),
        // the first one is on top already
        [Wish::Keep(fleet), Wish::Edit(_)] => **fleet == h.fleet,
        _ => false,
    }
}

/// A part's row may stand on another page than its own
fn is_secret(h: &Home, at: usize, typed: Typed, key: &str) -> bool {
    let fields = match typed {
        Typed::Service => h.services.list.get(at).map(|s| &s.fields),
        Typed::Part(part) => h.parts.list.get(part).map(|p| &p.fields),
        _ => None,
    };
    // whoever is not known is kept as if it were one
    fields.and_then(|f| crate::field::find(f, key)).is_some_and(|f| f.kind == crate::field::Kind::Secret)
}

fn what(h: &Home, place: Place, at: usize, row: &Row, [ok, right, left]: [&[Wish]; 3]) -> Does {
    let turns = row.turns && !(is_nothing(h, place, at, right) && is_nothing(h, place, at, left));
    let leads = pages::leads(h, place, at, ok);
    match (ok, leads) {
        // a background is one of its row's values, too
        (_, Some(_)) if turns && matches!(ok, [Wish::Enter(Place::Background, _)]) => Does::Turn,
        (_, Some(to)) => Does::Go(to),
        ([Wish::Type { text, most, typed, key, .. }], _) => Does::Type {
            secret: *typed == Typed::Password || is_secret(h, at, *typed, key),
            text: if *typed == Typed::User { String::new() } else { text.clone() },
            most: *most,
            title: None,
        },
        // the goggles make one and show it once: a browser gives the one that the radio has
        ([Wish::MakeKey(_)], _) => Does::Type { secret: true, text: String::new(), most: KEY_DIGITS, title: Some("Radio key: 64 digits") },
        _ if turns => Does::Turn,
        _ if is_nothing(h, place, at, ok) => Does::Nothing,
        _ => Does::Press(button(h, place, at, ok)),
    }
}

pub(super) fn done(h: &Home, place: Place, at: usize, row: &Row) -> Done {
    let [ok, right, left] = [Key::Ok, Key::Right, Key::Left].map(|key| pages::press(h, place, at, row.id, key));
    let does = what(h, place, at, row, [&ok, &right, &left]);
    let all: Vec<Wish> = match does {
        Does::Nothing | Does::Go(_) => vec![],
        Does::Turn => [right, left].concat(),
        Does::Press(_) | Does::Type { .. } => ok,
    };
    Done { needs: rights::needs(h, place, at, &all), question: rights::question(h, place, at, &all), does }
}
