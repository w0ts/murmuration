//! "Advanced" of Analog: the picture's filters that have more than on and off, on one page of its receiver's, and behind one tile of the
//! panel over the picture. They count at once. One set of values for all drones; a drone may have its own (own_set.rs).
//!
//! Noise reduction and Grain filter are two settings each and one row: the switch, as it has always been, and its level. So an older
//! version still reads off as off, and what it wrote is read here.

use std::borrow::Cow;

use home_ui::Key;

use crate::channels::Source;
use crate::field::{find, Field, Kind};
use crate::home::{Home, Wish};
use crate::list::gone;
use crate::own_set::What;
use crate::parts::{said, Part};
use crate::rows::{Page, Row};

pub const NAME: &str = "Advanced";
const PART: &str = "analog";
const OFF: &str = "Off";
const FIRST: i32 = 1;

struct Filter {
    key: &'static str,
    /// The setting that says how strong it is, while the first one is on
    level: Option<&'static str>,
    label: &'static str,
}

const FILTERS: [Filter; 4] = [
    Filter { key: "temporal_filter", level: Some("noise_level"), label: "Noise reduction" },
    Filter { key: "sharpness", level: None, label: "Sharpness" },
    Filter { key: "grain_filter", level: Some("grain_level"), label: "Grain filter" },
    Filter { key: "cross_colour", level: None, label: "Cross-colour filter" },
];

/// Whether this setting is on that page, and so on no other
pub fn holds(p: &Part, key: &str) -> bool {
    p.id == PART && FILTERS.iter().any(|f| f.key == key || f.level == Some(key))
}

/// A filter as one setting. An Analog without levels has the switch alone
fn shown(p: &Part, filter: &Filter) -> Option<Field> {
    let switch = p.field(filter.key)?;
    let one = Field { label: filter.label.into(), ..switch.clone() };
    let Some(level) = filter.level.and_then(|key| find(&p.fields, key)) else { return Some(one) };
    let choices = std::iter::once(OFF.to_owned()).chain(level.choices.iter().cloned()).collect();
    let value = if switch.is_on() { level.value.clone() } else { OFF.into() };
    Some(Field { kind: Kind::Choice, value, choices, ..one })
}

/// All that this part has, each with its number
pub fn all(p: &Part) -> Vec<(usize, Field)> {
    let of = |(i, filter)| Some((i, shown(p, filter)?));
    FILTERS.iter().enumerate().filter(|_| p.id == PART).filter_map(of).collect()
}

/// One step further: what is to be stored. Nothing at an end. Always both of a filter with levels, the level first: on its way the
/// picture has none that nobody chose
pub fn step(p: &Part, nth: usize, forward: bool) -> Vec<(String, String)> {
    let Some((filter, now)) = FILTERS.get(nth).filter(|_| p.id == PART).and_then(|f| Some((f, shown(p, f)?))) else { return vec![] };
    let Some(next) = now.next(forward).filter(|next| *next != now.value) else { return vec![] };
    match filter.level.and_then(|key| find(&p.fields, key)) {
        None => vec![(filter.key.into(), next)],
        Some(level) => {
            let is_on = next != OFF;
            let strong = if is_on { next } else { level.value.clone() };
            vec![(level.key.clone(), strong), (filter.key.into(), if is_on { "on" } else { "off" }.into())]
        }
    }
}

/// On the receiver's page
pub fn row<'a>(p: &Part, id: i32) -> Option<Row<'a>> {
    (!all(p).is_empty()).then(|| Row::new(id, NAME).value("›"))
}

pub fn page<'a>(h: &'a Home, at: usize) -> Page<'a> {
    let filters = h.parts.list.get(at).map_or(vec![], all);
    if filters.is_empty() {
        return gone();
    }
    // of the drone that is on, when it keeps its picture
    let mut page = Page::new(NAME, h.receives().filter(|c| c.source == Source::Analog).and_then(|_| h.own_of(What::Picture)).unwrap_or_default());
    let row = |(i, f): (usize, Field)| {
        let value: Cow<str> = said(&f).into_owned().into();
        Row::new(FIRST + i as i32, FILTERS[i].label).help(f.help.clone()).value(value).of(&f)
    };
    page.rows = filters.into_iter().map(row).collect();
    page
}

pub fn press(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    let nth = usize::try_from(id - FIRST).ok();
    let next = h.parts.list.get(at).zip(nth).map_or(vec![], |(p, nth)| step(p, nth, key != Key::Left));
    if next.is_empty() {
        vec![]
    } else {
        vec![Wish::Set(at, next)]
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::field::tests::choice;
    use crate::parts::tests::{part, parts};

    /// As forks/analog/mod.json has them
    pub fn fields() -> Vec<Field> {
        const LEVELS: [&str; 3] = ["Low", "Medium", "High"];
        let switch = |key: &str, value: &str| Field { kind: Kind::Switch, value: value.into(), ..choice(key, "", &[]) };
        let number = Field { kind: Kind::Number, max: 4, step: 1, ..choice("sharpness", "2", &[]) };
        let levels = [choice("noise_level", "Medium", &LEVELS), choice("grain_level", "Medium", &LEVELS)];
        [switch("cross_colour", "off"), switch("temporal_filter", "on"), number, switch("grain_filter", "off")].into_iter().chain(levels).collect()
    }

    /// What is stored counts, as after a press
    pub fn store(p: &mut Part, all: &[(String, String)]) {
        for (key, value) in all {
            p.fields.iter_mut().find(|f| f.key == *key).unwrap().value.clone_from(value);
        }
    }

    fn values(p: &Part) -> Vec<String> {
        all(p).iter().map(|(_, f)| f.say().into_owned()).collect()
    }

    #[test]
    fn four_rows_as_delivered() {
        let h = Home { parts: parts(vec![part("x", vec![]), part(PART, fields())]), ..Home::default() };
        let rows = page(&h, 1).rows;
        let seen: Vec<_> = rows.iter().map(|r| (r.label.as_deref().unwrap(), &*r.value, r.turns, r.slide.is_some())).collect();
        let list = |label, value| (label, value, true, false);
        assert_eq!(seen, [list("Noise reduction", "Medium"), ("Sharpness", "2", true, true), list("Grain filter", "Off"), list("Cross-colour filter", "Off")]);
        assert_eq!(press(&h, 1, 2, Key::Right), [Wish::Set(1, vec![("sharpness".into(), "3".into())])]);
        assert_eq!(press(&h, 1, 4, Key::Left), [Wish::Set(1, vec![("cross_colour".into(), "on".into())])]);
        assert_eq!((press(&h, 1, 0, Key::Ok), press(&h, 1, 9, Key::Ok), press(&h, 0, 1, Key::Ok), press(&h, 7, 1, Key::Ok)), (vec![], vec![], vec![], vec![]));
        assert_eq!((page(&h, 0).title, page(&h, 7).title), (gone().title, gone().title));
    }

    /// Off is always the switch itself: an older version knows nothing else
    #[test]
    fn a_level_goes_round_and_off_is_off() {
        let mut p = part(PART, fields());
        let mut seen = vec![];
        for _ in 0..4 {
            let next = step(&p, 0, true);
            assert_eq!(next.iter().map(|(key, _)| &**key).collect::<Vec<_>>(), ["noise_level", "temporal_filter"]);
            store(&mut p, &next);
            seen.push((values(&p)[0].clone(), p.field("temporal_filter").unwrap().is_on()));
        }
        assert_eq!(seen, [("High", true), ("Off", false), ("Low", true), ("Medium", true)].map(|(s, on)| (s.to_owned(), on)));
        let next = step(&p, 2, false);
        store(&mut p, &next);
        assert_eq!((&*values(&p)[2], p.field("grain_filter").unwrap().is_on()), ("High", true), "Left from Off");
    }

    /// The switch was changed with an older version in between
    #[test]
    fn what_an_older_version_wrote() {
        let mut p = part(PART, fields());
        store(&mut p, &[("temporal_filter".into(), "off".into()), ("grain_filter".into(), "on".into()), ("noise_level".into(), "High".into())]);
        assert_eq!(values(&p), ["Off", "2", "Medium", "Off"]);
    }

    #[test]
    fn a_number_ends_and_an_older_analog_has_switches() {
        let mut p = part(PART, fields());
        store(&mut p, &[("sharpness".into(), "4".into())]);
        assert_eq!((step(&p, 1, true), step(&p, 1, false)), (vec![], vec![("sharpness".into(), "3".into())]));
        p.fields.retain(|f| ["temporal_filter", "cross_colour"].contains(&&*f.key));
        assert_eq!((values(&p), step(&p, 0, true)), (vec!["On".into(), "Off".into()], vec![("temporal_filter".into(), "off".into())]));
        let other = part("fpvos", fields());
        assert!(all(&other).is_empty() && step(&other, 0, true).is_empty() && row(&other, 9).is_none() && !holds(&other, "sharpness"));
        assert!(holds(&p, "grain_level") && !holds(&p, "click_filter"));
    }
}
