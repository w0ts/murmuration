//! How the goggles are, at one look: the readings above the rows of Status. In full they are in System.

use std::borrow::Cow;

use home_ui::{Canvas, Font};

use crate::health::State;
use crate::home::Home;
use crate::kit::{self, area, Area, ACCENT, BAD, DIM, EDGE, TEXT, WARN};
use crate::readings::What;
use crate::system::{is_nearly_empty, state, tone_color};

const COLUMNS: i32 = 4;
const GAP: i32 = 14;
const TOP: i32 = 160;
const STEP: i32 = 116;
const TALL: i32 = 104;
const PAD: i32 = 22;

#[derive(Default)]
pub(crate) struct Tile<'a> {
    pub label: &'static str,
    pub value: Cow<'a, str>,
    /// At the right of the label
    pub side: Cow<'a, str>,
    pub percent: Option<i32>,
    pub color: Option<u32>,
}

fn draw_tile(c: &mut impl Canvas, b: Area, t: &Tile) {
    let (side, w) = (c.text_width(Font::Small, &t.side), b.w - 2 * PAD);
    let line = c.line_height(Font::Small);
    kit::tile(c, b, 16, false);
    kit::text(c, Font::Small, b.x + PAD, b.y + 9, w - side - if side > 0 { 12 } else { 0 }, t.label, DIM);
    kit::right(c, Font::Small, area(b.x, b.y + 9, b.w, line), PAD, &t.side, DIM);
    draw_value(c, b, w, t);
    let Some(percent) = t.percent else { return };
    let on = w * percent.min(100) / 100;
    c.rect(b.x + PAD, b.y + b.h - 11, w, 5, 2, EDGE);
    if on > 4 {
        c.rect(b.x + PAD, b.y + b.h - 11, on, 5, 2, t.color.unwrap_or(ACCENT));
    }
}

/// In one line; one that is too long is smaller, or in two lines, rather than cut off
fn draw_value(c: &mut impl Canvas, b: Area, w: i32, t: &Tile) {
    let color = t.color.unwrap_or(TEXT);
    if c.text_width(Font::Strong, &t.value) <= w {
        return kit::text(c, Font::Strong, b.x + PAD, b.y + 43, w, &t.value, color);
    }
    let fits = c.text_width(Font::Small, &t.value) <= w;
    if fits || t.percent.is_some() {
        return kit::text(c, Font::Small, b.x + PAD, b.y + 48, w, &t.value, color);
    }
    let mut fitting = |at: &usize| c.text_width(Font::Small, &t.value[..*at]) <= w;
    let word = t.value.match_indices([' ', '-']).map(|(at, _)| at + 1).filter(&mut fitting).last();
    let split = word.or_else(|| t.value.char_indices().map(|(at, _)| at).filter(&mut fitting).last()).unwrap_or(0);
    let (first, rest) = t.value.split_at(split);
    kit::text(c, Font::Small, b.x + PAD, b.y + 36, w, first, color);
    kit::text(c, Font::Small, b.x + PAD, b.y + 66, w, rest, color);
}

/// "1:05 left", "Full in 0:40"; its temperature while the time is not known
fn battery_side<'a>(h: &'a Home) -> Cow<'a, str> {
    match (h.battery_left, h.charging) {
        (None, true) => "Charging".into(),
        (None, false) => h.readings.get(What::Battery as usize).map_or("", |r| &*r.detail).into(),
        (Some(m), true) => format!("Full in {}:{:02}", m / 60, m % 60).into(),
        (Some(m), false) => format!("{}:{:02} left", m / 60, m % 60).into(),
    }
}

fn own_storage<'a>(h: &Home, plain: Tile<'a>) -> Tile<'a> {
    let tile = Tile { label: "Storage", ..plain };
    if h.room.own_full {
        Tile { side: "Full".into(), color: Some(BAD), ..tile }
    } else {
        tile
    }
}

pub(crate) fn tiles<'a>(h: &'a Home) -> [Tile<'a>; 12] {
    let reading = |what: What| h.readings.get(what as usize);
    let plain = |what: What| {
        reading(what).map_or_else(Tile::default, |r| Tile {
            label: what.label(),
            value: (&*r.value).into(),
            percent: r.percent,
            color: tone_color(r.tone()),
            ..Tile::default()
        })
    };
    let battery = plain(What::Battery);
    let color = if is_nearly_empty(battery.percent) { Some(BAD) } else { battery.color };
    let radio = reading(What::RadioHeat).filter(|r| r.value != "Unknown").map_or(String::new(), |r| format!("Radio {}", r.value.replace(" °C", "°")));
    let swap = reading(What::Swap).and_then(|r| r.percent).map_or(String::new(), |p| format!("{p}%"));
    let s = &h.health;
    let (word, tone) = state(s.state);
    let (installed, how) = match s.state {
        _ if s.in_memory => ("Temporary", Some(WARN)),
        State::Unknown => ("Unknown", None),
        _ => ("Permanent", None),
    };
    let loaded = if s.expected != 0 { format!("{} of {}", s.loaded, s.expected) } else { String::new() };
    let version = if h.parts.known { &h.parts.version } else { "Unknown" };
    // "0.6.0-load-nineteen": what tells one from the next is the name
    let (number, name) = version.split_once('-').unwrap_or(("", version));
    [
        Tile { side: battery_side(h), color, ..battery },
        plain(What::Processor),
        Tile { label: "CPU temp.", side: radio.into(), ..plain(What::ProcessorHeat) },
        plain(What::Fan),
        plain(What::Memory),
        Tile { side: swap.into(), ..plain(What::Swap) },
        own_storage(h, plain(What::Data)),
        match h.slot.other_format() {
            Some(_) => Tile { side: "No recording".into(), color: Some(WARN), ..plain(What::Card) },
            None => plain(What::Card),
        },
        plain(What::Uptime),
        Tile { label: crate::system::PRODUCT, value: name.into(), side: number.into(), ..Tile::default() },
        Tile { label: "Install", value: installed.into(), color: how, ..Tile::default() },
        Tile { label: "System", value: word.into(), side: loaded.into(), color: Some(tone), ..Tile::default() },
    ]
}

/// `x` and `width`: of the rows below it
/// What stands on it
#[cfg(test)]
pub(crate) fn texts(h: &Home) -> Vec<String> {
    tiles(h).iter().map(|t| format!("{} {} {}", t.label, t.value, t.side)).collect()
}

pub fn draw(c: &mut impl Canvas, h: &Home, x: i32, width: i32) {
    let w = (width - (COLUMNS - 1) * GAP) / COLUMNS;
    for (i, t) in (0..).zip(&tiles(h)) {
        draw_tile(c, area(x + i % COLUMNS * (w + GAP), TOP + i / COLUMNS * STEP, w, TALL), t);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::Parts;
    use home_ui::Edge;

    /// Each letter is 14 wide
    #[derive(Default)]
    struct Words(Vec<String>);

    impl Canvas for Words {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
        fn text(&mut self, _: Font, _: i32, _: i32, text: &str, _: u32) {
            self.0.push(text.into());
        }
        fn text_width(&mut self, _: Font, text: &str) -> i32 {
            14 * text.chars().count() as i32
        }
        fn line_height(&mut self, _: Font) -> i32 {
            30
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
    }

    #[test]
    fn a_version_is_never_cut_off() {
        let shown = |version: &str| {
            let h = Home { parts: Parts { known: true, version: version.into(), ..Parts::default() }, ..Home::default() };
            let mut words = Words::default();
            // as wide as Status is
            draw(&mut words, &h, 510, 1260);
            assert!(!words.0.iter().any(|w| w.contains('…')), "{:?}", words.0);
            words.0
        };
        let has = |words: &[String], all: &[&str]| all.iter().all(|a| words.iter().any(|w| w == a));
        assert!(has(&shown("0.6.0"), &["0.6.0"]));
        assert!(has(&shown("0.6.0-load-nineteen"), &["0.6.0", "load-nineteen"]));
        assert!(has(&shown("0.6.0-load-one-hundred-and-nineteen"), &["0.6.0", "load-one-hundred-", "and-nineteen"]));
        assert!(has(&shown("0.6.0-abcdefghijklmnopqrstuvwxyz"), &["abcdefghijklmnopqr", "stuvwxyz"]));
    }
}
