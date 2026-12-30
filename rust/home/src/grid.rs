//! The channels of a receiver, or of an aircraft, with what a scan hears on them.

use home_ui::{Canvas, Edge, Font, Key};

use crate::channels::{Channel, Source};
use crate::fleet::Craft;
use crate::home::{Home, Place, Wish};
use crate::kit::{self, area, Area, ACCENT, BUSY, DIM, EDGE, GREY, LIT, SCAN, TEXT, WARN};
use crate::levels::{Heard, HIGH, LOW};

/// fpvOS pairs on this one only
pub const PAIRS_ON: &str = "CH 15";

/// The row "Channel" of the aircraft's page
const CHANNEL_ROW: i32 = 2;

/// A tile of the grid
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    row: i32,
    column: i32,
    /// `None`: Pair
    channel: Option<Channel>,
}

struct Grid<'h> {
    source: Source,
    /// The channel in use
    now: &'h str,
    craft: Option<(usize, &'h Craft)>,
    cells: Vec<Cell>,
}

impl<'h> Grid<'h> {
    fn new(h: &'h Home) -> Self {
        let craft = h.edited();
        let source = craft.map_or(h.scan.receiver, |(_, c)| c.source);
        let now = craft.map_or(&h.fleet.receivers[source as usize], |(_, c)| &c.channel);
        let mut cells = Vec::new();
        for (row, channels) in (0..).zip(source.about().channels) {
            cells.extend((0..).zip(*channels).map(|(column, c)| Cell { row, column, channel: Some(*c) }));
        }
        // fpvOS as a receiver has one more tile behind its channels
        if craft.is_none() && source == Source::Fpvos {
            let behind = cells.last().map_or((0, 0), |c| (c.row, c.column + 1));
            cells.push(Cell { row: behind.0, column: behind.1, channel: None });
        }
        Self { source, now, craft, cells }
    }

    /// `at`: `None` when the page opens: the channel in use
    fn focus(&self, at: Option<usize>) -> usize {
        let used = || self.cells.iter().position(|c| c.channel.is_some_and(|c| c.label == self.now)).unwrap_or(0);
        at.filter(|i| *i < self.cells.len()).unwrap_or_else(used)
    }

    fn step(&self, from: usize, dx: i32, dy: i32) -> usize {
        let Some(at) = self.cells.get(from) else { return from };
        let to = |c: &&Cell| if dx != 0 { c.row == at.row && c.column == at.column + dx } else { dy != 0 && c.row == at.row + dy };
        let near = self.cells.iter().filter(to).min_by_key(|c| (c.column - at.column).abs());
        near.and_then(|near| self.cells.iter().position(|c| c == near)).unwrap_or(from)
    }
}

fn place(c: &Cell) -> Area {
    area(90 + c.column * 220, 236 + c.row * 140, 200, 116)
}

/// Red: in use. Amber: a weak signal, or a strong one beside it. `free` otherwise
pub fn color(heard: Heard, free: u32) -> u32 {
    match heard {
        Heard::Free => free,
        Heard::Weak => WARN,
        Heard::Busy | Heard::Video => BUSY,
    }
}

pub fn word(heard: Heard) -> &'static str {
    match heard {
        Heard::Free => "free",
        Heard::Weak => "weak signal",
        Heard::Busy => "in use",
        Heard::Video => "in use, video",
    }
}

fn draw_level(c: &mut impl Canvas, b: Area, heard: Heard, dbm: i32) {
    let w = b.w - 48;
    let on = ((dbm - LOW) * w / (HIGH - LOW)).clamp(10, w);
    c.rect(b.x + 24, b.y + 94, w, 10, 5, EDGE);
    c.rect(b.x + 24, b.y + 94, on, 10, 5, color(heard, GREY));
}

/// Right of the title: how the scan goes, and in numbers what was heard on the channel in focus
fn draw_scan(c: &mut impl Canvas, h: &Home, channel: Channel) {
    let (said, tone) = match h.receiver.scanning {
        false => (&*h.scan.note, DIM),
        true if h.scan.levels.list.is_empty() => ("Preparing scan", ACCENT),
        true => ("Scanning", ACCENT),
    };
    kit::right(c, Font::Small, area(90, 86, 1740, 40), 0, said, tone);
    if let Some((heard, dbm)) = h.scan.levels.at(channel.mhz) {
        let said = format!("{}: {}, {dbm} dBm", channel.label, word(heard));
        kit::right(c, Font::Small, area(90, 150, 1740, 40), 0, &said, if heard == Heard::Free { DIM } else { color(heard, GREY) });
    }
}

fn draw_cell(c: &mut impl Canvas, h: &Home, g: &Grid, cell: &Cell, focus: bool) {
    let b = place(cell);
    let (upper, lower) = (area(b.x, b.y + 8, b.w, 46), area(b.x, b.y + 50, b.w, 38));
    kit::tile(c, b, 20, focus);
    let Some(channel) = cell.channel else {
        kit::center(c, Font::Strong, upper, "Pair", TEXT);
        kit::center(c, Font::Small, lower, &format!("on {PAIRS_ON}"), DIM);
        return;
    };
    if h.receiver.scanning && !focus && h.scan.levels.is_at(channel.mhz) {
        // softer than the focus
        c.rect(b.x, b.y, b.w, b.h, 20, LIT);
        c.outline(b.x, b.y, b.w, b.h, Edge { radius: 20, width: 2 }, SCAN);
    }
    kit::center(c, Font::Strong, upper, channel.label, if channel.label == g.now { ACCENT } else { TEXT });
    kit::center(c, Font::Small, lower, &format!("{} MHz", channel.mhz), DIM);
    if let Some((heard, dbm)) = h.scan.levels.at(channel.mhz) {
        draw_level(c, b, heard, dbm);
    }
}

pub fn draw(c: &mut impl Canvas, h: &Home, at: Option<usize>) {
    let g = Grid::new(h);
    let at = g.focus(at);
    let name = g.craft.map_or(g.source.about().name, |(_, c)| &c.name);
    let note = if g.craft.is_some() { "Press: select." } else { "Press: start." };
    kit::text(c, Font::Title, 90, 76, 1000, &format!("{name} channel"), TEXT);
    kit::text(c, Font::Small, 90, 156, 1000, note, DIM);
    let channel = g.cells.get(at).and_then(|c| c.channel);
    if let Some(channel) = channel {
        draw_scan(c, h, channel);
    }
    for (i, cell) in g.cells.iter().enumerate() {
        draw_cell(c, h, &g, cell, i == at);
        kit::spot(c, place(cell), 0, i, cell.channel.map_or("Pair", |c| c.label));
    }
    let hint = match channel {
        None => "Press: start fpvOS and pair. Back: return.",
        _ if h.scan.back => "Back: video.",
        _ => "Back: return.",
    };
    c.text(Font::Small, 90, 980, hint, DIM);
}

fn choose(h: &Home, g: &Grid, channel: Channel) -> Vec<Wish> {
    let channel = String::from(channel.label);
    match g.craft {
        None => vec![Wish::Start(Craft { source: g.source, channel, ..Craft::default() })],
        Some((i, c)) => vec![Wish::Keep(Box::new(h.fleet.with(i, Craft { channel, ..c.clone() }))), Wish::Go(Place::Craft, CHANNEL_ROW)],
    }
}

pub fn key(h: &Home, at: &mut Option<usize>, key: Key) -> Vec<Wish> {
    let g = Grid::new(h);
    let from = g.focus(*at);
    let (dx, dy) = match key {
        Key::Back if g.craft.is_some() => return vec![Wish::Go(Place::Craft, CHANNEL_ROW)],
        Key::Back if h.scan.back => return vec![Wish::StartAgain],
        Key::Back => return vec![Wish::Go(Place::Home, 0)],
        Key::Ok => return g.cells.get(from).map_or_else(Vec::new, |c| c.channel.map_or_else(|| vec![Wish::Pair], |c| choose(h, &g, c))),
        Key::Left => (-1, 0),
        Key::Right => (1, 0),
        Key::Up => (0, -1),
        Key::Down => (0, 1),
        Key::Exit => (0, 0),
    };
    *at = Some(g.step(from, dx, dy));
    vec![]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::home::Scan;

    fn receiver(receiver: Source) -> Home<'static> {
        Home { scan: Scan { receiver, ..Scan::default() }, ..Home::default() }
    }

    fn go(h: &Home, keys: &[Key]) -> &'static str {
        let mut at = None;
        keys.iter().for_each(|k| assert_eq!(key(h, &mut at, *k), []));
        let g = Grid::new(h);
        g.cells[g.focus(at)].channel.map_or("Pair", |c| c.label)
    }

    #[test]
    fn over_the_grid() {
        let h = receiver(Source::Analog);
        assert_eq!((go(&h, &[]), go(&h, &[Key::Up]), go(&h, &[Key::Down]), go(&h, &[Key::Right; 9])), ("R5", "F5", "R5", "R8"));
        // the row below is shorter
        let h = receiver(Source::Hdzero);
        assert_eq!((go(&h, &[]), go(&h, &[Key::Right, Key::Right, Key::Right, Key::Right, Key::Right, Key::Down])), ("R1", "F4"));
        assert_eq!(go(&receiver(Source::Fpvos), &[Key::Right]), "Pair");
    }

    #[test]
    fn a_receiver_starts() {
        let h = receiver(Source::Analog);
        assert!(matches!(&key(&h, &mut None, Key::Ok)[..], [Wish::Start(c)] if c.source == Source::Analog && c.channel == "R5" && c.name.is_empty()));
        assert_eq!(key(&receiver(Source::Fpvos), &mut Some(4), Key::Ok), [Wish::Pair]);
        assert_eq!(key(&h, &mut None, Key::Back), [Wish::Go(Place::Home, 0)]);
        let left = Home { scan: Scan { back: true, ..h.scan }, ..Home::default() };
        assert_eq!(key(&left, &mut None, Key::Back), [Wish::StartAgain]);
    }

    #[test]
    fn an_aircraft_gets_its_channel() {
        let h = Home { fleet: parse("craft=fpvos|CH 23|Merlin\npaired=1|0|b2\n"), craft: Some(0), ..Home::default() };
        // it does not pair
        assert_eq!(go(&h, &[Key::Right; 9]), "CH 15");
        let wishes = key(&h, &mut Some(1), Key::Ok);
        assert!(matches!(&wishes[..], [Wish::Keep(f), Wish::Go(Place::Craft, 2)] if f.crafts[0].channel == "CH 24" && f.crafts[0].id == "b2"));
        assert_eq!(key(&h, &mut None, Key::Back), [Wish::Go(Place::Craft, 2)]);
    }
}
