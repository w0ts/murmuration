//! One page for each service of the core, made of what the core says about it.

use home_ui::Key;

use crate::home::{Typed, Wish};
use crate::rows::{Page, Row};
use crate::services::{Phase, Service};
use crate::settings::typing;

const SWITCH: i32 = 1;
const POWER_ON: i32 = 2;
const FIELD: i32 = 10;
const ROW: i32 = 60;
/// Digits of the code that a Mac or TV shows
const CODE_MOST: usize = 4;

pub fn page<'a>(s: Option<&'a Service>) -> Page<'a> {
    let Some(s) = s else { return Page::new("Not available", "Program stopped. Retrying") };
    let mut page = Page::new(&*s.name, s.about());
    let again = if s.phase == Phase::Failed { "Press: try again" } else { "" };
    let switch = Row::new(SWITCH, &s.name).help(if again.is_empty() { &*s.help } else { again }).value(s.word()).turns(true);
    if !s.follows {
        page.rows.push(if s.phase == Phase::Off { switch } else { switch.color(s.color()) });
    }
    if let Some(on) = s.power_on {
        page.rows.push(Row::new(POWER_ON, "Auto-start").value(if on { "On" } else { "Off" }).turns(true));
    }
    let fields = (FIELD..).zip(&s.fields).filter(|(_, f)| f.is_shown(&s.fields) && s.goggles_name() != Some(f));
    page.rows.extend(fields.map(|(id, f)| Row::new(id, &f.label).help(&f.help).value(f.say()).of(f)));
    page.rows.extend((ROW..).zip(&s.rows).map(|(id, r)| Row::new(if r.note { 0 } else { id }, &r.label).help(&r.help).state(&r.state).value(&r.value)));
    page
}

fn ask(what: &'static str, a: &str, b: &str) -> Vec<Wish> {
    vec![Wish::Ask { what, a: a.into(), b: b.into() }]
}

pub fn press(s: Option<&Service>, id: i32, key: Key) -> Vec<Wish> {
    let Some(s) = s else { return vec![] };
    let nth = |from: i32| usize::try_from(id - from).unwrap_or(usize::MAX);
    match id {
        SWITCH => ask(if s.is_on() { "off" } else { "on" }, "", ""),
        POWER_ON => ask("power_on", if s.power_on == Some(true) { "0" } else { "1" }, ""),
        ROW.. => s.rows.get(nth(ROW)).filter(|_| key == Key::Ok).map_or(vec![], |r| ask("press", &r.id, "")),
        FIELD.. => match s.fields.get(nth(FIELD)).map(|f| (f, f.next(key != Key::Left))) {
            Some((f, Some(v))) if v != f.value => ask("set", &f.key, &v),
            Some((f, None)) if key == Key::Ok => vec![typing(f, Typed::Service)],
            _ => vec![],
        },
        _ => vec![],
    }
}

/// These have a value, and a press does something
const PRESSED: [&str; 3] = ["forget", "place.", "tv:"];
/// And these have none, or are the flight controller's, and only say something
const ONLY_SAID: [&str; 3] = ["about", "no_table", "item."];

/// A TV that a press does nothing with
const NO_TV: &str = "Not supported";

/// What a press on this row of its own does. A service does not tell which of them only say something: they have a value. A network that
/// can be joined says so in its help: the others do nothing
pub(crate) fn press_word(s: Option<&Service>, id: &str) -> &'static str {
    let Some((s, row)) = s.and_then(|s| Some((s, s.rows.iter().find(|r| r.id == id)?))) else { return "" };
    let is = |all: &[&str]| all.iter().any(|start| id.starts_with(start));
    let is_pressed = row.value.is_empty() || is(&PRESSED) || s.id == "betaflight";
    match id {
        _ if !is_pressed || is(&ONLY_SAID) || row.value == NO_TV => "",
        "up" | "down" => "move",
        _ => "select",
    }
}

/// The keyboard for the code that a Mac or TV shows now
pub fn code(s: &Service) -> Option<Wish> {
    let f = s.wants_code()?;
    Some(Wish::Type { title: f.label.clone(), text: String::new(), key: f.key.clone(), most: CODE_MOST, typed: Typed::Service })
}

/// The core's own row in focus. They come and go, as Macs and TVs do
pub fn row_at(s: &Service, sel: usize) -> Option<&str> {
    let id = page(Some(s)).rows.get(sel)?.id;
    let row = s.rows.get(usize::try_from(id - ROW).ok()?)?;
    Some(&row.id)
}

/// Where that row is now
pub fn place_of(s: &Service, row: &str) -> Option<usize> {
    let i = s.rows.iter().position(|r| !r.note && r.id == row)?;
    page(Some(s)).rows.iter().position(|r| r.id == ROW + i as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{Field, Kind};
    use crate::kit::{BAD, WARN};
    use crate::services::{ServiceRow, Tone};

    fn text(key: &str, value: &str) -> Field {
        Field { kind: Kind::Text, key: key.into(), label: key.into(), value: value.into(), ..Field::default() }
    }

    #[test]
    fn the_row_in_focus_stays_the_same_one() {
        let row = |id: &str| ServiceRow { id: id.into(), label: id.into(), ..ServiceRow::default() };
        let of = |ids: &[&str]| Service { rows: ids.iter().map(|id| row(id)).collect(), ..Service::default() };
        let (before, after) = (of(&["tv:a", "forget"]), of(&["stop", "tv:b", "tv:a", "forget"]));
        assert_eq!((row_at(&before, 0), row_at(&before, 1)), (None, Some("tv:a")));
        assert_eq!((place_of(&after, "tv:a"), place_of(&after, "tv:c")), (Some(3), None));
    }

    /// It has its row in System
    #[test]
    fn the_goggles_name_is_not_here() {
        let s = Service { id: "network".into(), fields: vec![text("name", "Zed"), text("ssid", "")], ..Service::default() };
        let ids: Vec<_> = page(Some(&s)).rows.iter().map(|r| r.id).filter(|id| *id >= FIELD && *id < ROW).collect();
        assert_eq!(ids, [FIELD + 1]);
    }

    #[test]
    fn its_switch_is_one_like_the_others() {
        let of = |phase, tone| {
            let s = Service { phase, tone, ..Service::default() };
            let row = &page(Some(&s)).rows[0];
            (row.turns, row.value.to_string(), row.color)
        };
        assert_eq!(of(Phase::Off, Tone::Quiet), (true, "Off".into(), None));
        assert_eq!(of(Phase::On, Tone::Warning), (true, "On".into(), Some(WARN)));
        assert_eq!(of(Phase::Failed, Tone::Quiet), (true, "Failed".into(), Some(BAD)));
        let s = Service { phase: Phase::On, ..Service::default() };
        for key in [Key::Left, Key::Right, Key::Ok] {
            assert_eq!(press(Some(&s), SWITCH, key), ask("off", "", ""));
        }
    }

    #[test]
    fn what_follows_others_has_no_switch() {
        let s = Service { follows: true, fields: vec![text("view", "Open")], ..Service::default() };
        let ids: Vec<_> = page(Some(&s)).rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, [FIELD]);
    }

    #[test]
    fn a_code_is_asked_for_only_then() {
        let mut s = Service { phase: Phase::On, text: "Enter code".into(), fields: vec![text("code", "1234")], ..Service::default() };
        assert!(matches!(code(&s), Some(Wish::Type { most: 4, text, .. }) if text.is_empty()));
        s.text = "Connecting".into();
        assert_eq!(code(&s), None);
    }
}
