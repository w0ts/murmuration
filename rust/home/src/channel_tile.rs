//! What stands on the tile of a channel, over the picture and on the page alike: its name, MHz, how strong it is in dBm, and that as a
//! line from `LOW` to `HIGH`. The line is full up to the usual level. Where a scan knows more, a paler part goes from the least to the
//! most that it heard, with an end at each. All of it is opaque, or has an edge: it is to be read on whatever is behind.

use home_ui::{Canvas, Font};

use crate::channels::Channel;
use crate::kit::{self, area, Area, ACCENT, BACK, BUSY, DIM, TEXT, WARN};
use crate::levels::{Heard, Level, HIGH, LOW};
use crate::panel::{on_scanned, Focus, DIM_OVER, TRACK};

const IN: i32 = 14;
/// Wider ones have room for a large name beside the numbers, if it is a short one: all tiles of a page look the same
const NARROW: i32 = 200;
/// The lowest tile that all of this fits on: the panel's
const LEAST_H: i32 = 96;
const LINE: i32 = 12;
/// An end is higher than the line, with a dark edge
const END: Area = area(0, 0, 4, 20);
/// Its three strokes: heights
const BURSTS: [i32; 3] = [10, 20, 14];
const BURSTS_W: i32 = 21;
/// An arrow down to a line: the lowest. Its rows from above: how wide, how far down, how high
const LEAST: [(i32, i32, i32); 5] = [(5, 0, 7), (15, 7, 3), (9, 10, 3), (3, 13, 3), (21, 18, 3)];
/// Below what is small. Not BACK: on Home's background that is seen through (behind.rs, CAPTION)
pub use crate::theme::DARK;

/// Once on each page: no receiver was ever held against a meter
pub const APPROX: &str = "dBm approx.";

/// Red: in use. Amber: a weak signal, or a strong one beside it. `free` otherwise
pub fn color(heard: Heard, free: u32) -> u32 {
    match heard {
        Heard::Free => free,
        Heard::Weak => WARN,
        Heard::Busy | Heard::Video => BUSY,
    }
}

fn word(heard: Heard) -> &'static str {
    match heard {
        Heard::Free => "free",
        Heard::Weak => "weak signal",
        Heard::Busy => "in use",
        Heard::Video => "in use, video",
    }
}

/// In words, for the channel in focus
pub fn words(heard: Heard, l: Level) -> String {
    let range = l.range.map_or(String::new(), |(least, most)| format!(" ({least} to {most})"));
    format!("{}, {} dBm{range}{}", word(heard), l.dbm, if l.has_bursts() { ", bursts" } else { "" })
}

/// How far along a line that is `w` long
fn along(dbm: i32, w: i32) -> i32 {
    ((dbm - LOW) * w / (HIGH - LOW)).clamp(0, w)
}

/// Halfway from the empty line to the colour
fn pale(color: u32) -> u32 {
    let half = |c: u32| (c >> 1) & 0x7f_7f7f;
    0xff00_0000 | (half(color) + half(TRACK))
}

fn meter(c: &mut impl Canvas, line: Area, heard: Heard, l: Level) {
    let on = color(heard, DIM_OVER);
    c.rect(line.x, line.y, line.w, line.h, LINE / 2, TRACK);
    if let Some((_, most)) = l.range {
        c.rect(line.x, line.y, along(most, line.w).max(LINE), line.h, LINE / 2, pale(on));
    }
    c.rect(line.x, line.y, along(l.dbm, line.w).max(LINE), line.h, LINE / 2, on);
    for dbm in l.range.into_iter().flat_map(|(least, most)| [least, most]) {
        let (x, y) = (line.x + along(dbm, line.w).clamp(END.w / 2, line.w - END.w / 2) - END.w / 2, line.y + (line.h - END.h) / 2);
        c.rect(x - 2, y, END.w + 4, END.h, 2, DARK);
        c.rect(x, y + 1, END.w, END.h - 2, 1, TEXT);
    }
}

/// Much more now and then than usually: its right end is at `x`
fn bursts(c: &mut impl Canvas, x: i32, foot: i32, color: u32) {
    for (i, h) in (0..).zip(BURSTS) {
        let x = x - BURSTS_W + i * 8;
        if color != BACK {
            c.rect(x - 2, foot - h - 2, 9, h + 4, 2, DARK);
        }
        c.rect(x, foot - h, 5, h, 1, color);
    }
}

/// The most free channel of the page. No ground and no border: those are the scan's and the joystick's. Its right end is at `x`
fn least(c: &mut impl Canvas, x: i32, foot: i32, color: u32) {
    for (w, down, h) in LEAST {
        c.rect(x - (BURSTS_W + w) / 2, foot - 21 + down, w, h, 1, color);
    }
}

/// What is to be said of a channel beside its level
#[derive(Clone, Copy, Debug, Default)]
pub struct Of {
    /// It is the one in use
    pub is_now: bool,
    /// None is as free as this one
    pub is_quietest: bool,
}

/// On the ground `on`. `level`: `None`, nothing was heard there
pub fn draw(c: &mut impl Canvas, b: Area, channel: &Channel, of: Of, on: Focus, level: Option<(Heard, Level)>) {
    let (upper, lower) = (area(b.x, b.y + 3 + (b.h - LEAST_H) / 2, b.w, 34), area(b.x, b.y + b.h - 62, b.w, 34));
    let mhz = channel.mhz.to_string();
    let dbm = level.map_or(String::new(), |(_, l)| format!("{} dBm", l.dbm));
    let (is_wide, is_short) = (b.w > NARROW, channel.label.len() <= 2);
    // Small letters are lost in noise: both numbers have a dark ground. Not MHz on the scanned tile, whose ground is solid, nor beside a long
    // name on a narrow tile: that is on a page, not over a picture
    let has_ground = on != Focus::Listens && (is_wide || is_short);
    let mhz_w = c.text_width(Font::Small, &mhz);
    let wide = c.text_width(Font::Small, &dbm).max(if has_ground { mhz_w } else { 0 });
    let (first, last) = (if has_ground { upper } else { lower }, if level.is_some() { lower } else { upper });
    let left = b.x + b.w - IN - wide - 6;
    if first.y <= last.y {
        c.rect(left, first.y + 2, wide + 12, last.y + last.h - first.y - 4, 8, DARK);
    }
    kit::right(c, Font::Small, upper, IN, &mhz, on_scanned(on, DIM));
    if let Some((heard, l)) = level {
        kit::right(c, Font::Small, lower, IN, &dbm, TEXT);
        let (x, foot) = if is_wide { (b.x + b.w - IN - mhz_w - 8, upper.y + 28) } else { (left - 8, lower.y + 28) };
        match of.is_quietest {
            true => least(c, x, foot, on_scanned(on, TEXT)),
            false if l.has_bursts() => bursts(c, x, foot, on_scanned(on, TEXT)),
            false => {}
        }
        meter(c, area(b.x + IN, b.y + b.h - 20, b.w - 2 * IN, LINE), heard, l);
    }
    // after them: a number of three digits reaches to a large name
    let color = on_scanned(on, if of.is_now { ACCENT } else { TEXT });
    if is_wide && is_short {
        kit::left(c, Font::Title, area(b.x, b.y, b.w, b.h - 24), IN, channel.label, color);
    } else {
        kit::left(c, Font::Strong, upper, IN, channel.label, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::levels::parse;
    use crate::testing::Shapes;

    const PLACE: Area = area(100, 200, 208, 96);

    fn tile(line: &str, on: Focus) -> Shapes {
        let levels = parse(&format!("5658 -97 0\n5695 -97 0\n5732 -97 0\n{line}\n"));
        let mut c = Shapes::default();
        draw(&mut c, PLACE, &Channel { label: "A1", mhz: 5865 }, Of::default(), on, levels.level(5865));
        c
    }

    /// The rects of the line: left and width
    fn line(c: &Shapes, color: u32) -> Vec<(i32, i32)> {
        c.grounds.iter().filter(|(b, is)| *is == color && b.y >= PLACE.y + 68).map(|(b, _)| (b.x, b.w)).collect()
    }

    #[test]
    fn number_and_line() {
        let c = tile("5865 -70 0 -84 -56 300", Focus::No);
        assert_eq!(c.words(), ["5865", "-70 dBm", "A1"]);
        // 180 long from -105 to -35: half is -70
        assert_eq!((line(&c, TRACK), line(&c, BUSY), line(&c, pale(BUSY))), (vec![(114, 180)], vec![(114, 90)], vec![(114, 126)]));
        // an end at the least and at the most
        assert_eq!(line(&c, TEXT), [(114 + 54 - 2, 4), (114 + 126 - 2, 4)]);
        // nothing of the picture is seen through it
        assert!(c.grounds.iter().all(|(_, color)| color >> 24 == 255));
        // both numbers on one dark ground, and the line in the dark foot of a tile that is scanned
        assert_eq!(c.grounds[0], (area(100 + 208 - 14 - 98 - 6, 200 + 5, 98 + 12, 61), DARK));
        // there the frequency is dark on the bright ground
        assert_eq!(tile("5865 -70 0", Focus::Listens).grounds[0], (area(100 + 208 - 14 - 98 - 6, 200 + 36, 98 + 12, 30), DARK));
        assert!(c.grounds[1..].iter().filter(|(b, _)| b.y > PLACE.y + 40).all(|(b, _)| b.y >= PLACE.y + 96 - 28 && b.y + b.h <= PLACE.y + 96));
    }

    /// Beside a picture the radio tells the mean of a visit alone: no range is made up
    #[test]
    fn without_a_range_there_are_no_ends() {
        for said in ["5865 -70 0", "5865 -70 0 300"] {
            let c = tile(said, Focus::No);
            assert_eq!((c.words().len(), line(&c, BUSY).len(), line(&c, pale(BUSY)), line(&c, TEXT)), (3, 1, vec![], vec![]), "{said}");
        }
        // not heard: only what it is
        let c = tile("", Focus::No);
        assert_eq!((c.words(), &c.grounds[..]), (vec!["5865", "A1"], &[(area(100 + 208 - 14 - 56 - 6, 200 + 5, 56 + 12, 30), DARK)][..]));
        assert_eq!(tile("", Focus::Listens).grounds, []);
    }

    #[test]
    fn at_the_ends_of_the_line() {
        for said in ["5865 -120 0 -130 -110 5", "5865 -20 0 -25 -10 5"] {
            let c = tile(said, Focus::No);
            assert!(c.grounds[1..].iter().all(|(b, _)| b.x >= PLACE.x + IN - 2 && b.x + b.w <= PLACE.x + PLACE.w - IN + 2), "{said}");
        }
    }

    #[test]
    fn bursts_have_a_mark() {
        let strokes = |said: &str, on: Focus, color: u32| tile(said, on).grounds.iter().filter(|(b, is)| *is == color && b.w == 5).count();
        assert_eq!(strokes("5865 -80 0 -84 -70 300", Focus::No, TEXT), 3);
        assert_eq!(strokes("5865 -80 0 -84 -71 300", Focus::No, TEXT), 0);
        assert_eq!(strokes("5865 -80 0 300", Focus::No, TEXT), 0);
        // on the bright ground of the scanned one it is dark, as the letters
        assert_eq!(strokes("5865 -80 0 -84 -70 300", Focus::Listens, BACK), 3);
        assert!(tile("5865 -80 0 -84 -70 300", Focus::Listens).texts.iter().all(|(text, color)| *color == if text.ends_with("dBm") { TEXT } else { BACK }));
    }

    /// fpvOS on the page. The test's letters are 14 wide in each font: the name ends at 184
    #[test]
    fn nothing_covers_a_long_name() {
        for on in [Focus::No, Focus::Listens, Focus::Passed(0)] {
            let level = parse("5658 -97 0\n5695 -97 0\n5839 -80 0 -110 -60 300\n").level(5839);
            let mut c = Shapes::default();
            draw(&mut c, area(100, 200, 200, 116), &Channel { label: "CH 15", mhz: 5839 }, Of::default(), on, level);
            let name = area(100 + IN, 200 + 13, 14 * 5, 34);
            let covers = |b: &Area| b.x < name.x + name.w && b.x + b.w > name.x && b.y < name.y + name.h && b.y + b.h > name.y;
            assert!(!c.grounds.iter().any(|(b, _)| covers(b)), "{on:?}: {:?}", c.grounds);
            assert!(c.grounds.iter().any(|(b, _)| b.w == 5), "{on:?}: bursts");
        }
    }

    /// Also on Home's own background, where tiles and captions are seen through
    #[test]
    fn all_of_it_is_opaque_on_the_page() {
        use crate::panel::Over;
        for (on, sky) in [(true, false), (false, true), (false, false)] {
            let level = parse("5658 -97 0\n5695 -97 0\n5865 -80 0 -110 -60 300\n").level(5865);
            let mut c = Shapes::default();
            draw(&mut Over { sky, ..Over::new(&mut c, on) }, PLACE, &Channel { label: "A1", mhz: 5865 }, Of::default(), Focus::No, level);
            assert!(c.grounds.len() > 8 && c.grounds.iter().all(|(_, color)| color >> 24 == 255), "{on} {sky}: {:x?}", c.grounds);
        }
    }

    #[test]
    fn the_quietest_has_one_small_sign() {
        let levels = parse("5658 -80 0\n5695 -80 0\n5865 -97 0 -99 -90 0\n");
        for (place, on) in [(PLACE, Focus::No), (area(100, 200, 200, 116), Focus::No), (area(100, 200, 200, 116), Focus::Listens)] {
            let tile = |is_quietest| {
                let mut c = Shapes::default();
                draw(&mut c, place, &Channel { label: "A1", mhz: 5865 }, Of { is_quietest, ..Of::default() }, on, levels.level(5865));
                c
            };
            let (with, without) = (tile(true), tile(false));
            let sign: Vec<_> = with.grounds.iter().filter(|g| !without.grounds.contains(g)).collect();
            assert_eq!((sign.len(), with.words()), (LEAST.len(), without.words()));
            assert!(sign.iter().all(|(b, _)| b.w <= BURSTS_W && b.h <= 7 && b.x > place.x && b.y > place.y), "{sign:?}");
        }
    }

    #[test]
    fn as_words() {
        let of = |line: &str| {
            let (heard, l) = parse(&format!("5658 -97 0\n5695 -97 0\n5732 -97 0\n{line}\n")).level(5865).unwrap();
            words(heard, l)
        };
        assert_eq!(of("5865 -52 1"), "in use, video, -52 dBm");
        assert_eq!(of("5865 -52 1 20"), "in use, video, -52 dBm");
        assert_eq!(of("5865 -96 0 -98 -60 20"), "free, -96 dBm (-98 to -60), bursts");
    }
}
