//! How a panel over a picture looks, whatever is in it: where it lies, its ground, a tile, its text. Only drawing: no keys, and
//! nothing about a receiver. bar.rs has the receivers' panels, dji_panel.rs those over DJI's picture.

use home_ui::{Canvas, Edge, Font, HEIGHT, WIDTH};

use crate::backdrop::{LIT_ALPHA, TILE_ALPHA};
use crate::behind::{Tint, RADIUS};
use crate::kit::{self, area, Area, ACCENT, BACK, BAD, BUSY, DIM, EDGE, LIT, TEXT, TILE, WARN};
use crate::osd_signs::lost;
use crate::spots::Spot;

// Over a picture, which stays visible through it. Straight alpha, as the toolkit takes them
pub const GROUND: u32 = 0x9910_111a;
pub const TILE_OVER: u32 = 0x801b_1e34;
/// The tile in focus
pub const LIT_OVER: u32 = 0xb033_3c85;
pub const OUTLINE: u32 = 0x80ff_ffff;
/// kit::DIM would be lost on a bright sky
pub const DIM_OVER: u32 = 0xffdc_dee5;
/// Below a value: opaque, so the filled part can be told from it on any ground
pub const TRACK: u32 = 0xff38_3d64;

/// Settings from the left: how much of the picture its ground takes away, in percent. The one number for how much is seen
/// through them; the rows follow it. The letters have a dark edge, so that they stay readable where there is only this ground
const LEFT: u32 = 20;
pub const LEFT_GROUND: u32 = see(LEFT, 0x10_111a);
pub(crate) const LEFT_TILE: u32 = see(30 + LEFT * 2 / 5, 0x1b_1e34);
const LEFT_LIT: u32 = see(50 + LEFT * 2 / 5, 0x33_3c85);
const LETTER_EDGE: u32 = 0xb00e_0f1b;
/// The same over the front camera, which may show a white wall: the letters are as bright as can be, and their edge is darker
const ROOM_LETTER: u32 = 0xffff_ffff;
const ROOM_EDGE: u32 = 0xe00e_0f1b;

/// From the edges of the screen
pub const MARGIN: i32 = 34;
/// Where a panel ends below, unless its caller has less room
pub const FOOT: i32 = HEIGHT - MARGIN;
/// Of a panel that is a row of tiles
pub const ROW_H: i32 = 228;
pub const PAD: i32 = 20;
pub const TILE_H: i32 = 122;
const LINE_H: i32 = 36;

const fn see(percent: u32, rgb: u32) -> u32 {
    (percent * 255 / 100) << 24 | rgb
}

/// Where it comes from
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Top,
    Foot,
    Left,
    Right,
}

/// In the middle of that side. `foot`: where the screen ends for it, FOOT or higher
pub const fn place(side: Side, w: i32, h: i32, foot: i32) -> Area {
    let (across, down) = ((WIDTH - w) / 2, MARGIN + (foot - MARGIN - h) / 2);
    match side {
        Side::Top => area(across, MARGIN, w, h),
        Side::Foot => area(across, foot - h, w, h),
        Side::Left => area(MARGIN, down, w, h),
        Side::Right => area(WIDTH - MARGIN - w, down, w, h),
    }
}

/// `alone`: the screen is only as large as the panel, and what is not drawn is the picture. All of it anew then: half-transparent
/// colours laid over the last frame would add up
pub fn ground(c: &mut impl Canvas, b: Area, alone: bool, color: u32) {
    if alone {
        c.paint(b.x, b.y, b.w, b.h, &|_, _, _| 0);
    }
    c.rect(b.x, b.y, b.w, b.h, RADIUS, color);
}

/// A tile. `id`: what it is; each panel has its own numbers
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tile {
    pub id: i32,
    pub label: String,
    pub value: String,
    /// Of the value; `None`: the usual one
    pub color: Option<u32>,
    /// Percent of a line below, and its colour
    pub part: Option<i32>,
    pub line: Option<u32>,
    /// Up and Down change it
    pub steps: bool,
    /// Not now: grey, with a short reason as its value
    pub locked: bool,
}

/// How the joystick is on it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    No,
    Yes,
    /// It has to be pressed once more, or has a new value that waits
    Asks,
}

/// The ground of a tile, of whatever is in it
pub fn plate(c: &mut impl Canvas, b: Area, radius: i32, focus: Focus) {
    let (ground, width, edge) = match focus {
        Focus::Asks => (LIT_OVER, 4, WARN),
        Focus::Yes => (LIT_OVER, 4, ACCENT),
        Focus::No => (TILE_OVER, 1, OUTLINE),
    };
    c.rect(b.x, b.y, b.w, b.h, radius, ground);
    c.outline(b.x, b.y, b.w, b.h, Edge { radius, width }, edge);
}

/// `large`: the font of its value where there is room
pub fn tile(c: &mut impl Canvas, b: Area, t: &Tile, focus: Focus, large: Font) {
    let tall = if large == Font::Title { 58 } else { 42 };
    let (upper, lower) = (area(b.x + 8, b.y + 10, b.w - 16, 40), area(b.x + 8, b.y + 52, b.w - 16, tall));
    plate(c, b, 18, focus);
    kit::center(c, Font::Small, upper, &t.label, DIM_OVER);
    let fits = [large, Font::Strong].into_iter().find(|f| !t.locked && c.text_width(*f, &t.value) <= lower.w);
    let color = match focus {
        _ if t.locked => DIM_OVER,
        Focus::Asks => WARN,
        _ => t.color.unwrap_or(TEXT),
    };
    kit::center(c, fits.unwrap_or(Font::Small), lower, &t.value, color);
    tell_cut(c, &t.label, upper.w);
    tell_cut(c, &t.value, lower.w);
    if let Some(part) = t.part.filter(|_| !t.locked) {
        let w = b.w - 48;
        c.rect(b.x + 24, b.y + 102, w, 8, 4, TRACK);
        c.rect(b.x + 24, b.y + 102, (part * w / 100).clamp(8, w), 8, 4, t.line.unwrap_or(ACCENT));
    }
}

/// test/bars.sh looks for it
pub fn tell_cut(c: &mut impl Canvas, text: &str, w: i32) {
    if cfg!(not(target_os = "android")) && c.text_width(Font::Small, text) > w {
        eprintln!("bar: cut off: {text}");
    }
}

/// In two lines where one is too narrow
pub fn fold<'t>(c: &mut impl Canvas, text: &'t str, w: i32) -> [&'t str; 2] {
    let mut end = text.len();
    while c.text_width(Font::Small, &text[..end]) > w {
        let Some(cut) = text[..end].rfind(' ') else { return [text, ""] };
        end = cut;
    }
    [&text[..end], text[end..].trim_start()]
}

/// What core.display says over a picture at other times: its own signs are gone while a panel is open
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Signs {
    /// Since how many seconds it records
    pub recording: Option<i64>,
    /// Percent of the battery, only when it is low
    pub battery: Option<i32>,
    /// Since how many seconds the signal is lost: a panel hides the strip, which says so otherwise
    pub lost: Option<i64>,
}

pub fn clock(s: i64) -> String {
    match s {
        ..3600 => format!("{:02}:{:02}", s / 60, s % 60),
        _ => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
    }
}

impl Signs {
    /// At the right end of `b`. The room that is left
    pub fn draw(self, c: &mut impl Canvas, b: Area) -> Area {
        const DOT: i32 = 18;
        let mut left = b;
        if let Some(s) = self.lost {
            let said = lost(s);
            kit::right(c, Font::Small, left, 0, &said, BAD);
            left.w -= c.text_width(Font::Small, &said) + 24;
        }
        if let Some(s) = self.recording {
            let said = clock(s);
            let w = c.text_width(Font::Small, &said) + DOT + 8;
            c.rect(left.x + left.w - w, left.y + (left.h - DOT) / 2, DOT, DOT, DOT / 2, BUSY);
            kit::right(c, Font::Small, left, 0, &said, TEXT);
            left.w -= w + 24;
        }
        if let Some(percent) = self.battery {
            let said = format!("Battery {percent}%");
            kit::right(c, Font::Small, left, 0, &said, BAD);
            left.w -= c.text_width(Font::Small, &said) + 24;
        }
        left
    }
}

/// The lines at a panel's foot, `lines` of them: what it has to say, folded, and what the buttons do in the last one if there is
/// room. The signs are at its right end
pub fn foot(c: &mut impl Canvas, b: Area, lines: i32, (say, color): (&str, u32), keys: &str, signs: Signs) {
    let said = fold(c, say, b.w - 8);
    let row = |i: i32| area(b.x, b.y + i * LINE_H, b.w, LINE_H);
    let last = signs.draw(c, row(lines - 1));
    for (i, text) in (0..lines).zip(said).filter(|(_, text)| !text.is_empty()) {
        let line = if i == lines - 1 { last } else { row(i) };
        kit::left(c, Font::Small, line, 4, text, color);
        tell_cut(c, text, line.w - 8);
    }
    if lines > 2 || said[1].is_empty() {
        kit::left(c, Font::Small, last, 4, keys, DIM_OVER);
        tell_cut(c, keys, last.w - 8);
    }
}

pub const fn foot_h(lines: i32) -> i32 {
    lines * LINE_H
}

/// A page of Home over a picture that is to be seen through it: the same page, drawn in other colours. `on` false: as it is
pub struct Over<'c, C: Canvas> {
    pub c: &'c mut C,
    pub on: bool,
    /// How dark all of it is
    pub tint: Tint,
    /// No panel's ground is below the buttons, over the room: they have their own
    pub bare: bool,
    /// It is on a background, which is seen a little through its tiles
    pub sky: bool,
    /// Where these buttons lie, and the radius of their corners
    pub buttons: Vec<(Area, i32)>,
    pub spots: Vec<Spot>,
}

impl<'c, C: Canvas> Over<'c, C> {
    pub fn new(c: &'c mut C, on: bool) -> Self {
        Self { c, on, tint: Tint::default(), bare: false, sky: false, buttons: vec![], spots: vec![] }
    }
}

impl<C: Canvas> Canvas for Over<'_, C> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        let color = match color {
            TILE if self.on => LEFT_TILE,
            LIT if self.on => LEFT_LIT,
            TILE | BACK if self.sky => TILE_ALPHA << 24 | (color & 0xff_ffff),
            LIT if self.sky => LIT_ALPHA << 24 | (color & 0xff_ffff),
            _ => color,
        };
        let color = match color {
            LEFT_TILE | LEFT_LIT if self.bare => {
                self.buttons.push((area(x, y, w, h), radius));
                self.tint.button(color)
            }
            LEFT_TILE | LEFT_LIT | TILE_OVER | LIT_OVER => self.tint.shade(color),
            _ => color,
        };
        self.c.rect(x, y, w, h, radius, color);
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        self.c.outline(x, y, w, h, edge, if self.on && color == EDGE { OUTLINE } else { color });
    }
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32) {
        // dark letters are on a light ground of their own
        let room = self.bare;
        if self.on && color != BACK {
            let edge = if room { ROOM_EDGE } else { LETTER_EDGE };
            for (dx, dy) in [(-2, -2), (2, -2), (-2, 2), (2, 2)] {
                self.c.text(font, x + dx, y + dy, text, edge);
            }
        }
        let color = match color {
            TEXT | DIM | DIM_OVER if self.on && room => ROOM_LETTER,
            DIM if self.on || self.sky => DIM_OVER,
            _ => color,
        };
        self.c.text(font, x, y, text, color);
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32 {
        self.c.text_width(font, text)
    }
    fn line_height(&mut self, font: Font) -> i32 {
        self.c.line_height(font)
    }
    fn paint(&mut self, x: i32, y: i32, w: i32, h: i32, f: &dyn Fn(i32, i32, u32) -> u32) {
        self.c.paint(x, y, w, h, f);
    }
    fn spot(&mut self, [x, y, w, h]: [i32; 4], line: u8, at: usize, what: &str) {
        self.spots.push(Spot::new(area(x, y, w, h), line, at, what));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_they_lie() {
        assert_eq!(place(Side::Foot, 1736, ROW_H, FOOT), area(92, 818, 1736, 228));
        assert_eq!(place(Side::Top, 760, ROW_H, FOOT), area(580, 34, 760, 228));
        assert_eq!(place(Side::Right, 1108, 1012, FOOT), area(778, 34, 1108, 1012));
        assert_eq!(place(Side::Left, 1800, 1012, FOOT), area(34, 34, 1800, 1012));
        assert_eq!(place(Side::Foot, 1736, ROW_H, 920), area(92, 692, 1736, 228));
    }

    #[test]
    fn the_time() {
        assert_eq!((clock(59), clock(3599), clock(3723)), ("00:59".into(), "59:59".into(), "1:02:03".into()));
    }
}
