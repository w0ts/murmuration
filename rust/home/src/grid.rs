//! The channels of a receiver, or of an aircraft, with what a scan hears on them.

use home_ui::{Canvas, Font, Key};

use crate::channel_tile::{self, color, words, Of, APPROX};
use crate::channels::{Channel, Source};
use crate::fleet::Craft;
use crate::home::{Home, Place, Wish};
use crate::kit::{self, area, Area, ACCENT, DIM, GREY, TEXT, TILE, WARN};
use crate::levels::{Heard, Trail};
use crate::panel::{passed, scanned, Focus};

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

/// It is of the channels that were scanned: the page of an aircraft can be another receiver's
fn quietest(h: &Home, source: Source) -> Option<i32> {
    h.scan.levels.quietest.filter(|_| source == h.scan.receiver)
}

/// Right of the title: how the scan goes, and in numbers what was heard on the channel in focus
fn draw_scan(c: &mut impl Canvas, h: &Home, g: &Grid, channel: Channel) {
    let (said, tone) = match h.receiver.scanning {
        false => (&*h.scan.note, DIM),
        true if h.scan.levels.list.is_empty() => ("Preparing scan", ACCENT),
        true => ("Scanning", ACCENT),
    };
    kit::right(c, Font::Small, area(90, 86, 1740, 40), 0, said, tone);
    if let Some((heard, level)) = h.scan.levels.level(channel.mhz) {
        let least = if quietest(h, g.source) == Some(channel.mhz) { ", quietest" } else { "" };
        let said = format!("{}: {}{least}", channel.label, words(heard, level));
        kit::right(c, Font::Small, area(90, 150, 1740, 40), 0, &said, if heard == Heard::Free { DIM } else { color(heard, GREY) });
    }
}

fn draw_cell(c: &mut impl Canvas, h: &Home, g: &Grid, cell: &Cell, focus: bool, is_quietest: bool, trail: &Trail) {
    let b = place(cell);
    let (upper, lower) = (area(b.x, b.y + 8, b.w, 46), area(b.x, b.y + 50, b.w, 38));
    let scan = cell.channel.filter(|_| h.receiver.scanning).map_or(Focus::No, |channel| match trail.step(channel.mhz) {
        _ if h.scan.levels.is_at(channel.mhz) => Focus::Listens,
        // the joystick's looks as ever once the scan has moved on
        Some(ago) if !focus => Focus::Passed(ago),
        _ => Focus::No,
    });
    match scan {
        Focus::Listens => {
            scanned(c, b, 20);
            // the joystick is there, too: its border, on the scan's ground
            if focus {
                kit::border(c, b, 20);
            }
        }
        Focus::Passed(ago) => {
            c.rect(b.x, b.y, b.w, b.h, 20, TILE);
            passed(c, b, 20, ago);
        }
        _ => kit::tile(c, b, 20, focus),
    }
    let Some(channel) = cell.channel else {
        kit::center(c, Font::Strong, upper, "Pair", TEXT);
        kit::center(c, Font::Small, lower, &format!("on {PAIRS_ON}"), DIM);
        return;
    };
    channel_tile::draw(c, b, &channel, Of { is_now: channel.label == g.now, is_quietest }, scan, h.scan.levels.level(channel.mhz));
}

pub fn draw(c: &mut impl Canvas, h: &Home, at: Option<usize>) {
    let g = Grid::new(h);
    let at = g.focus(at);
    let name = g.craft.map_or(g.source.about().name, |(_, c)| &c.name);
    let mut note = String::from(if g.craft.is_some() { "Press: select." } else { "Press: start." });
    if !h.scan.levels.list.is_empty() {
        note = format!("{note} {APPROX}");
    }
    kit::text(c, Font::Title, 90, 76, 1000, &format!("{name} channel"), TEXT);
    kit::text(c, Font::Small, 90, 156, 1000, &note, DIM);
    let channel = g.cells.get(at).and_then(|c| c.channel);
    if let Some(channel) = channel {
        draw_scan(c, h, &g, channel);
    }
    let shown: Vec<i32> = g.cells.iter().filter_map(|c| c.channel).map(|c| c.mhz).collect();
    let trail = h.scan.levels.trail(&shown);
    // two may have the same frequency: one sign
    let quietest = g.cells.iter().position(|c| c.channel.is_some_and(|c| Some(c.mhz) == quietest(h, g.source)));
    for (i, cell) in g.cells.iter().enumerate() {
        draw_cell(c, h, &g, cell, i == at, Some(i) == quietest, &trail);
        kit::spot(c, place(cell), 0, i, cell.channel.map_or("Pair", |c| c.label));
    }
    let limit = channel.map_or("", |c| region_note(h, g.source, c));
    if !limit.is_empty() {
        kit::right(c, Font::Small, area(90, 980, 1740, 40), 0, limit, WARN);
    }
    let hint = match channel {
        None => "Press: start fpvOS and pair. Back: return.".into(),
        _ if h.scan.back => format!("Back: video on {}.", g.now),
        _ => "Back: return.".into(),
    };
    c.text(Font::Small, 90, 980, &hint, DIM);
}

/// Of fpvOS: what the region leaves of it
fn region_note(h: &Home, source: Source, channel: Channel) -> &'static str {
    let region = h.parts.find("fpvos").filter(|_| source == Source::Fpvos).and_then(|p| p.region.as_ref());
    region.map_or("", |r| r.note(channel.mhz))
}

fn choose(h: &Home, g: &Grid, channel: Channel) -> Vec<Wish> {
    let channel = String::from(channel.label);
    match g.craft {
        None => vec![Wish::Start(Craft { source: g.source, channel, ..Craft::default() })],
        Some((i, c)) => vec![Wish::Keep(Box::new(h.fleet.with(i, Craft { channel, ..c.clone() }))), Wish::Go(Place::Craft, CHANNEL_ROW)],
    }
}

/// What there is to choose from, in the grid's order: their names and frequencies
pub(crate) fn channels(h: &Home) -> Vec<(&'static str, i32)> {
    Grid::new(h).cells.iter().filter_map(|c| c.channel).map(|c| (c.label, c.mhz)).collect()
}

/// As the press on the nth of them
pub(crate) fn press(h: &Home, i: usize) -> Vec<Wish> {
    let g = Grid::new(h);
    g.cells.get(i).and_then(|c| c.channel).map_or(vec![], |c| choose(h, &g, c))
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
    use crate::kit::{ACCENT, EDGE, LIT};
    use crate::levels::parse as heard;
    use crate::panel::{head, SCANNED_FOOT, TRAIL};
    use crate::testing::Shapes;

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
    fn what_the_region_leaves_of_a_channel() {
        use crate::parts::{tests::part, tests::parts, Part};
        let region = Some(crate::region::tests::here("CN", None));
        let h = Home { parts: parts(vec![Part { region, ..part("fpvos", vec![]) }]), ..receiver(Source::Fpvos) };
        let note = |source: Source, label: &'static str, mhz| region_note(&h, source, Channel { label, mhz });
        assert_eq!((note(Source::Fpvos, "CH 15", 5839), note(Source::Fpvos, "CH 25", 5805)), ("Region limit: 20 MHz wide", ""));
        assert_eq!(note(Source::Analog, "R6", 5843), "");
    }

    /// A border says where the joystick is, and nothing else
    #[test]
    fn where_it_listens_only_the_ground_is_lit() {
        for (source, scanned, mhz, other) in [(Source::Analog, "F2", 5760, "A1"), (Source::Hdzero, "R7", 5880, "R3"), (Source::Fpvos, "CH 23", 0, "CH 24")] {
            let mut h = receiver(source);
            let mhz = source.about().channels.iter().copied().flatten().find(|c| c.label == scanned).map_or(mhz, |c| c.mhz);
            h.receiver.scanning = true;
            h.scan.levels = heard(&format!("now {mhz}\n"));
            let mut c = Shapes::default();
            draw(&mut c, &h, None);
            assert_eq!(c.of(c.spot_of(scanned)), (Some(SCANNED_FOOT), vec![]), "{source:?}: scanned");
            assert_eq!(c.of(c.spot_of(other)), (Some(TILE), vec![(1, EDGE)]), "{source:?}: another one");
            assert_eq!(c.thick(), 1, "{source:?}: the joystick's");
            // the joystick is where it listens: its border, on the scan's ground
            let at = channels(&h).iter().position(|(label, _)| *label == scanned);
            let mut c = Shapes::default();
            draw(&mut c, &h, at);
            let b = c.spot_of(scanned);
            let border = c.of(area(b.x - 8, b.y - 8, b.w + 16, b.h + 16)).1;
            assert_eq!((c.of(b), border, c.thick()), ((Some(SCANNED_FOOT), vec![]), vec![(5, ACCENT)], 1), "{source:?}: both");
            // and once the scan has moved on, or has ended
            h.scan.levels = heard("now 5000\n").after(&h.scan.levels);
            let mut c = Shapes::default();
            draw(&mut c, &h, at);
            assert_eq!((c.of(b).0, c.thick()), (Some(LIT), 1), "{source:?}: it has been there");
        }
    }

    #[test]
    fn where_it_has_just_been() {
        let mut h = receiver(Source::Analog);
        h.receiver.scanning = true;
        h.scan.levels = heard("now 5705\n").after(&heard("now 5809\n")); // B5 to E1
        let mut c = Shapes::default();
        draw(&mut c, &h, None);
        let of = |label: &str| (c.of(c.spot_of(label)).0, c.of(head(c.spot_of(label))).0);
        assert_eq!(["B8", "B7", "B6"].map(of), TRAIL.map(|[light, _]| (Some(TILE), Some(light))));
        assert_eq!(["B5", "B4", "E2"].map(of), [(Some(TILE), None); 3]);
        assert_eq!(of("E1").0, Some(SCANNED_FOOT));
    }

    /// F8 and R7 are both on 5880
    #[test]
    fn one_channel_is_the_quietest() {
        let mut h = receiver(Source::Analog);
        let list: String = channels(&h).iter().map(|(_, mhz)| format!("{mhz} -90 0\n")).collect();
        h.scan.levels = heard(&list);
        let at = |label: &str| channels(&h).iter().position(|(l, _)| *l == label);
        let (f8, r7, a1) = (at("F8"), at("R7"), at("A1"));
        let look = |h: &Home, at| {
            let mut c = Shapes::default();
            draw(&mut c, h, at);
            (c.grounds.len(), c.words().iter().any(|w| w.ends_with(", quietest")))
        };
        let without = look(&h, a1);
        h.scan.levels.quietest = Some(5880);
        assert_eq!((look(&h, a1).0 - without.0, look(&h, a1).1), (5, false), "one sign");
        assert!(look(&h, f8).1 && look(&h, r7).1);
        // an aircraft of HDZero, whose R7 is on 5880 as well: that scan was Analog's
        h.fleet = parse("craft=open_ofdm|R7|Merlin\n");
        h.craft = Some(0);
        assert!(!look(&h, None).1);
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
