//! One page for each service of the core, made of what the core says about it.

use home_ui::Key;

use crate::downloads::OPEN;
use crate::home::{Typed, Wish};
use crate::rows::{Page, Row};
use crate::services::{Phase, Service, ServiceRow, NETWORK, SHARE};
use crate::settings::typing;
use crate::streaming_page::is_told;

pub(crate) const SWITCH: i32 = 1;
const POWER_ON: i32 = 2;
pub(crate) const OFF: i32 = 3;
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
        page.rows.push(if s.is_off() { switch } else { switch.color(s.color()) });
    }
    if let Some(on) = s.power_on {
        page.rows.push(Row::new(POWER_ON, "Auto-start").value(if on { "On" } else { "Off" }).turns(true));
    }
    let fields = (FIELD..).zip(&s.fields).filter(|(_, f)| f.is_shown(&s.fields) && s.goggles_name() != Some(f));
    page.rows.extend(fields.map(|(id, f)| Row::new(id, &f.label).help(&f.help).value(f.say()).of(f)));
    // said in another way, see there
    let own = (ROW..).zip(&s.rows).filter(|(_, r)| r.id != OPEN && !is_told(r));
    page.rows.extend(own.map(|(id, r)| Row::new(if r.note { 0 } else { id }, &r.label).help(&r.help).state(&r.state).value(&r.value)));
    // last: the rows above stay where they are when it comes and goes
    if can_only_start(s) {
        page.rows.push(Row::new(OFF, "Switch off"));
    }
    page
}

/// The user has it on, it does not run, and a press on its switch tries it again
fn can_only_start(s: &Service) -> bool {
    !s.follows && !s.is_on() && s.trouble().is_some()
}

/// In place of what lets somebody in
pub const STARS: &str = "********";
/// The hotspot's own password has a row
const HOTSPOT_PASSWORD: &str = "password";
/// So that row says that it has none of its own
const NOT_ITS_OWN: &str = "Device password";

/// A password, or a link that needs none
pub fn lets_in(s: &Service, row: &ServiceRow) -> bool {
    match &*s.id {
        NETWORK => row.id == HOTSPOT_PASSWORD && row.value != NOT_ITS_OWN,
        SHARE => crate::web::LINKS.iter().any(|(link, _)| *link == row.id),
        _ => false,
    }
}

/// The same page as the goggles show it: with stars, but for the row that the user has pressed
pub fn covered<'a>(s: Option<&'a Service>, uncovered: &str) -> Page<'a> {
    let mut page = page(s);
    let rows = s.map_or(&[][..], |s| &s.rows);
    for (id, row) in (ROW..).zip(rows).filter(|(_, r)| !r.value.is_empty() && r.id != uncovered) {
        if s.is_some_and(|s| lets_in(s, row)) {
            page.rows.iter_mut().filter(|r| r.id == id).for_each(|r| r.value = STARS.into());
        }
    }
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
        OFF if key == Key::Ok => ask("off", "", ""),
        POWER_ON => ask("power_on", if s.power_on == Some(true) { "0" } else { "1" }, ""),
        ROW.. => match s.rows.get(nth(ROW)).filter(|_| key == Key::Ok) {
            Some(r) if lets_in(s, r) && !r.value.is_empty() => vec![Wish::Uncover(r.id.clone())],
            Some(r) => ask("press", &r.id, ""),
            None => vec![],
        },
        FIELD.. => match s.fields.get(nth(FIELD)).map(|f| (f, f.next(key != Key::Left))) {
            Some((f, Some(v))) if v != f.value => ask("set", &f.key, &v),
            Some((f, None)) if key == Key::Ok => vec![typing(f, Typed::Service)],
            _ => vec![],
        },
        _ => vec![],
    }
}

/// The row of this setting
pub(crate) fn row_of(s: &Service, key: &str) -> Option<i32> {
    (FIELD..).zip(&s.fields).find(|(_, f)| f.key == key).map(|(id, _)| id)
}

/// The setting behind this row
pub(crate) fn field_at(s: &Service, row: i32) -> Option<&crate::field::Field> {
    let at = usize::try_from(row - FIELD).ok()?;
    s.fields.get(at).filter(|_| row < ROW)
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
    use crate::services::Tone;

    fn text(key: &str, value: &str) -> Field {
        Field { kind: Kind::Text, key: key.into(), label: key.into(), value: value.into(), ..Field::default() }
    }

    fn text_of(key: &str) -> Field {
        text(key, "")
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

    /// It comes back at the next start as long as the user has it on: a press tries it again, and this ends that
    #[test]
    fn one_that_does_not_run_can_be_switched_off() {
        let of = |phase, text: &str| Service { phase, text: text.into(), power_on: Some(true), fields: vec![text_of("a")], ..Service::default() };
        let last = |s: &Service| page(Some(s)).rows.last().map(|r| (r.id, r.label.as_ref().map(|l| l.to_string()))).unwrap();
        for s in [of(Phase::Failed, ""), of(Phase::Off, "Wi-Fi off")] {
            assert_eq!(last(&s), (OFF, Some("Switch off".into())));
            assert_eq!(press(Some(&s), OFF, Key::Ok), ask("off", "", ""));
            assert_eq!(press(Some(&s), SWITCH, Key::Ok), ask("on", "", ""));
        }
        for s in [of(Phase::Off, ""), of(Phase::On, ""), of(Phase::Waiting, "Queued"), Service { follows: true, ..of(Phase::Failed, "") }] {
            assert_ne!(last(&s).0, OFF);
        }
    }

    #[test]
    fn what_follows_others_has_no_switch() {
        let s = Service { follows: true, fields: vec![text("view", "Open")], ..Service::default() };
        let ids: Vec<_> = page(Some(&s)).rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, [FIELD]);
    }

    #[test]
    fn a_password_and_a_link_are_stars_until_their_row_is_pressed() {
        let row = |id: &str, value: &str| ServiceRow { id: id.into(), label: id.into(), value: value.into(), ..ServiceRow::default() };
        let of = |id: &str, rows| Service { id: id.into(), rows, ..Service::default() };
        let values =
            |s: &Service, uncovered: &str| covered(Some(s), uncovered).rows.iter().filter(|r| r.id >= ROW).map(|r| r.value.to_string()).collect::<Vec<_>>();
        let share = of(SHARE, vec![row("link", "one"), row("new", ""), row("link-feed", "two"), row("address", "three")]);
        assert_eq!(values(&share, ""), [STARS, "", STARS, "three"]);
        assert_eq!(values(&share, "link-feed"), [STARS, "", "two", "three"]);
        assert_eq!(press(Some(&share), ROW, Key::Ok), [Wish::Uncover("link".into())]);
        assert_eq!(press(Some(&share), ROW, Key::Right), []);
        assert_eq!(press(Some(&share), ROW + 1, Key::Ok), ask("press", "new", ""));
        assert_eq!(values(&of(NETWORK, vec![row("password", "own"), row("signal", "-50 dBm")]), ""), [STARS, "-50 dBm"]);
        assert_eq!(values(&of(NETWORK, vec![row("password", NOT_ITS_OWN)]), ""), [NOT_ITS_OWN]);
    }

    #[test]
    fn a_code_is_asked_for_only_then() {
        let mut s = Service { phase: Phase::On, text: "Enter code".into(), fields: vec![text("code", "1234")], ..Service::default() };
        assert!(matches!(code(&s), Some(Wish::Type { most: 4, text, .. }) if text.is_empty()));
        s.text = "Connecting".into();
        assert_eq!(code(&s), None);
    }
}
