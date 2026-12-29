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
    kit::text(c, Font::Strong, b.x + PAD, b.y + 43, w, &t.value, t.color.unwrap_or(TEXT));
    let Some(percent) = t.percent else { return };
    let on = w * percent.min(100) / 100;
    c.rect(b.x + PAD, b.y + b.h - 11, w, 5, 2, EDGE);
    if on > 4 {
        c.rect(b.x + PAD, b.y + b.h - 11, on, 5, 2, t.color.unwrap_or(ACCENT));
    }
}

/// "1:05 left", "Full in 0:40"
fn battery_side(h: &Home) -> Cow<'static, str> {
    match (h.battery_left, h.charging) {
        (None, true) => "Charging".into(),
        (None, false) => "".into(),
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
        Tile { label: crate::system::PRODUCT, value: version.into(), ..Tile::default() },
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
