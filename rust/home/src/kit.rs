//! Home's shapes, as ui/kit.c draws them.

use home_ui::{Canvas, Edge, Font, HEIGHT, WIDTH};

pub use crate::theme::{ACCENT, BACK, BAD, DIM, EDGE, HEADING, LIT, TEXT, TILE, WARN};

pub const SCAN: u32 = 0xff67_71ba;
/// Switched on, wherever that is shown: icons, their dots, services
pub const ON: u32 = ACCENT;
/// A good value, not merely on: OK, video, a signal
pub const GOOD: u32 = 0xff6f_dc94;
pub const GREY: u32 = 0xff75_778a;
pub const BUSY: u32 = 0xffff_4d4d;
const DRONE: u32 = 0xffca_cbd9;

/// The longest text in one line, in bytes
const LINE: usize = 159;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const fn area(x: i32, y: i32, w: i32, h: i32) -> Area {
    Area { x, y, w, h }
}

/// The colour `part` / 256 of the way from one to the other
pub const BLACK: u32 = 0xff00_0000;

pub fn between(from: u32, to: u32, part: u32) -> u32 {
    let one = |shift: u32| (((from >> shift & 255) * (256 - part) + (to >> shift & 255) * part) >> 8) << shift;
    0xff00_0000 | one(0) | one(8) | one(16)
}

/// An opaque colour over what is there, `part` / 256 of it. Straight alpha, as the canvas has it: below a page there may be a
/// picture that is seen through
pub fn cover(under: u32, over: u32, part: u32) -> u32 {
    let left = (under >> 24) * (256 - part); // of 255 * 256
    let all = 255 * part + left;
    if all == 0 {
        return under;
    }
    let one = |shift: u32| (((over >> shift & 255) * 255 * part + (under >> shift & 255) * left + all / 2) / all) << shift;
    ((all + 128) >> 8) << 24 | one(0) | one(8) | one(16)
}

/// All of it anew: half-transparent colours laid over the last frame would add up
pub fn see_through(c: &mut impl Canvas, ground: u32) {
    c.paint(0, 0, WIDTH, HEIGHT, &|_, _, _| 0);
    c.rect(0, 0, WIDTH, HEIGHT, 0, ground);
}

pub fn clear(c: &mut impl Canvas) {
    c.rect(0, 0, WIDTH, HEIGHT, 0, BACK);
}

pub fn tile(c: &mut impl Canvas, b: Area, radius: i32, focus: bool) {
    c.rect(b.x, b.y, b.w, b.h, radius, if focus { LIT } else { TILE });
    if focus {
        c.outline(b.x - 8, b.y - 8, b.w + 16, b.h + 16, Edge { radius: radius + 8, width: 5 }, ACCENT);
    } else {
        c.outline(b.x, b.y, b.w, b.h, Edge { radius, width: 1 }, EDGE);
    }
}

/// See [`Canvas::spot`]
pub fn spot(c: &mut impl Canvas, b: Area, line: u8, at: usize, what: &str) {
    c.spot([b.x, b.y, b.w, b.h], line, at, what);
}

/// How long the joystick is held already, in thousandths of what it takes. At the foot of what it is on
pub fn fills(c: &mut impl Canvas, b: Area, part: i32) {
    if part > 0 {
        let (x, y, w) = (b.x + 24, b.y + b.h - 14, b.w - 48);
        c.rect(x, y, w, 8, 4, EDGE);
        c.rect(x, y, (w * part.min(1000) / 1000).max(8), 8, 4, ACCENT);
    }
}

/// One line, cut with "…" where it does not fit in `w`
pub fn text(c: &mut impl Canvas, font: Font, x: i32, y: i32, w: i32, s: &str, color: u32) {
    let mut n = s.floor_char_boundary(LINE);
    if c.text_width(font, &s[..n]) <= w {
        c.text(font, x, y, &s[..n], color);
        return;
    }
    let mut cut = String::new();
    while n > 0 {
        n = s.floor_char_boundary(n - 1);
        cut = format!("{}…", &s[..n]);
        if c.text_width(font, &cut) <= w {
            break;
        }
    }
    c.text(font, x, y, &cut, color);
}

fn middle(c: &mut impl Canvas, font: Font, b: Area) -> i32 {
    b.y + (b.h - c.line_height(font)) / 2
}

pub fn center(c: &mut impl Canvas, font: Font, b: Area, s: &str, color: u32) {
    let w = c.text_width(font, s);
    let (x, y) = (b.x + ((b.w - w) / 2).max(0), middle(c, font, b));
    text(c, font, x, y, b.w, s, color);
}

/// Left in the area, halfway its height
pub fn left(c: &mut impl Canvas, font: Font, b: Area, pad: i32, s: &str, color: u32) {
    let y = middle(c, font, b);
    text(c, font, b.x + pad, y, b.w - 2 * pad, s, color);
}

pub fn right(c: &mut impl Canvas, font: Font, b: Area, pad: i32, s: &str, color: u32) {
    let (x, y) = (b.x + b.w - pad - c.text_width(font, s), middle(c, font, b));
    c.text(font, x, y, s, color);
}

/// A signal of 0 to 4 bars, 54 wide, standing on `y`
pub fn bars(c: &mut impl Canvas, x: i32, y: i32, bars: i32) {
    for i in 0..4 {
        let tall = 12 + i * 8;
        c.rect(x + i * 15, y - tall, 9, tall, 3, if i < bars { GOOD } else { EDGE });
    }
}

/// Where one is in a list that is longer than the screen: `shown` of `all`, from `first`. Upright or flat, as the track is
pub fn scroll(c: &mut impl Canvas, track: Area, first: i32, shown: i32, all: i32) {
    const LEAST: i32 = 40;
    if shown <= 0 || all <= shown {
        return;
    }
    let flat = track.w > track.h;
    let (len, round) = if flat { (track.w, track.h / 2) } else { (track.h, track.w / 2) };
    let part = |of: i32, a: i32, b: i32| (i64::from(of) * i64::from(a) / i64::from(b)) as i32;
    let last = all - shown;
    let thumb = part(len, shown, all).max(LEAST);
    let off = part(len - thumb, first.clamp(0, last), last);
    c.rect(track.x, track.y, track.w, track.h, round, EDGE);
    if flat {
        c.rect(track.x + off, track.y, thumb, track.h, round, ACCENT);
    } else {
        c.rect(track.x, track.y + off, track.w, thumb, round, ACCENT);
    }
}

fn arm(c: &mut impl Canvas, from: (i32, i32), to: (i32, i32)) {
    const STEPS: i32 = 60;
    for i in 0..=STEPS {
        let at = |a: i32, b: i32| a + (b - a) * i / STEPS - 3;
        c.rect(at(from.0, to.0), at(from.1, to.1), 6, 6, 3, DRONE);
    }
}

pub fn drone(c: &mut impl Canvas, x: i32, y: i32, rotor: i32) {
    arm(c, (x - 37, y - 34), (x + 37, y + 34));
    arm(c, (x + 37, y - 34), (x - 37, y + 34));
    c.rect(x - 21, y - 28, 42, 57, 14, DRONE);
    c.rect(x - 16, y - 23, 32, 47, 9, EDGE);
    c.rect(x - 6, y - 24, 12, 12, 6, ACCENT);
    for (dx, dy) in [(-47, -38), (47, -38), (-47, 38), (47, 38)] {
        c.outline(x + dx - rotor, y + dy - rotor, 2 * rotor, 2 * rotor, Edge { radius: rotor, width: 5 }, DRONE);
    }
}
