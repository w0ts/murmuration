//! Home's shapes, as ui/kit.c draws them.

use home_ui::{Canvas, Edge, Font, HEIGHT, WIDTH};

use crate::theme::DRONE;
pub use crate::theme::{ACCENT, BACK, BAD, DIM, EDGE, GOOD, GREY, HEADING, LIT, TEXT, TILE, WARN};

/// Switched on, wherever that is shown: icons, their dots, services
pub const ON: u32 = ACCENT;
pub const BUSY: u32 = 0xffff_4d4d;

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
    c.wipe([0, 0, WIDTH, HEIGHT]);
    c.rect(0, 0, WIDTH, HEIGHT, 0, ground);
}

pub fn clear(c: &mut impl Canvas) {
    c.rect(0, 0, WIDTH, HEIGHT, 0, BACK);
}

/// From a tile to the frame of the one in focus, with it
pub const FRAME: i32 = 8;

/// Around the tile that the joystick is on
pub fn border(c: &mut impl Canvas, b: Area, radius: i32) {
    c.outline(b.x - FRAME, b.y - FRAME, b.w + 2 * FRAME, b.h + 2 * FRAME, Edge { radius: radius + FRAME, width: 5 }, ACCENT);
}

pub fn tile(c: &mut impl Canvas, b: Area, radius: i32, focus: bool) {
    c.rect(b.x, b.y, b.w, b.h, radius, if focus { LIT } else { TILE });
    if focus {
        border(c, b, radius);
    } else {
        c.outline(b.x, b.y, b.w, b.h, Edge { radius, width: 1 }, EDGE);
    }
}

/// See [`Canvas::spot`]
pub fn spot(c: &mut impl Canvas, b: Area, line: u8, at: usize, what: &str) {
    c.spot([b.x, b.y, b.w, b.h], line, at, what);
}

/// So much of ACCENT lies over a tile that is pressed: little enough that small letters on it are read
const PRESSED: u32 = 0x2c << 24 | (ACCENT & 0xff_ffff);

/// The joystick is down on it: lighter, and its frame closes in on it, `gap` pixels. Over all that is there, so that nothing of it moves.
/// `b`, `radius`: of the tile
pub fn pressed(c: &mut impl Canvas, b: Area, radius: i32, gap: i32) {
    c.rect(b.x, b.y, b.w, b.h, radius, PRESSED);
    c.outline(b.x - gap, b.y - gap, b.w + 2 * gap, b.h + 2 * gap, Edge { radius: radius + gap, width: gap + 1 }, ACCENT);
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The small letters of a tile that is pressed, and that it is another one than before (WCAG 2.2, 1.4.3)
    #[test]
    fn a_pressed_tile_is_read() {
        let light = |color: u32| {
            let one = |shift: u32| {
                let c = f64::from(color >> shift & 255) / 255.0;
                if c <= 0.04045 {
                    c / 12.92
                } else {
                    ((c + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * one(16) + 0.7152 * one(8) + 0.0722 * one(0) + 0.05
        };
        let pressed = |color| light(cover(color, ACCENT, PRESSED >> 24));
        for color in [TEXT, DIM, GOOD, WARN] {
            let is = pressed(color) / pressed(LIT);
            assert!(is >= 4.5, "{color:x}: {is:.2}");
        }
        assert!(pressed(LIT) / light(LIT) > 1.25, "{:.2}", pressed(LIT) / light(LIT));
    }

    /// On, good, a warning, a fault and the channel a receiver listens to: also for who sees no red or no green (Machado, Oliveira and Fernandes 2009, in linear light). How far
    /// apart: 100 times the distance in OKLab
    #[test]
    fn what_colours_say_stays_apart() {
        type By = [[f64; 3]; 3];
        const EYES: By = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        const NO_RED: By = [[0.152286, 1.052583, -0.204868], [0.114503, 0.786281, 0.099216], [-0.003882, -0.048116, 1.051998]];
        const NO_GREEN: By = [[0.367322, 0.860646, -0.227968], [0.280085, 0.672501, 0.047413], [-0.011820, 0.042940, 0.968881]];
        const CONES: By = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
        const LAB: By = [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]];
        let by = |m: &By, v: [f64; 3]| m.map(|row| row.iter().zip(v).map(|(a, b)| a * b).sum::<f64>());
        let linear = |c: f64| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let lab = |color: u32, eyes: &By| {
            let seen = by(eyes, [16, 8, 0].map(|shift: u32| linear(f64::from(color >> shift & 255) / 255.0))).map(|c| c.clamp(0.0, 1.0));
            by(&LAB, by(&CONES, seen).map(f64::cbrt))
        };
        let apart = |a: u32, b: u32, eyes: &By| 100.0 * lab(a, eyes).iter().zip(lab(b, eyes)).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt();
        let all = [("on", ON), ("good", GOOD), ("warning", WARN), ("fault", BAD), ("scanned", crate::theme::SCANNED)];
        for (i, (one, a)) in all.iter().enumerate() {
            for (other, b) in &all[i + 1..] {
                // on and a fault without green: a fault is always said in a word or has a shape of its own as well
                let least = if (*one, *other) == ("on", "fault") { 8.5 } else { 10.0 };
                for (eyes, least) in [(&EYES, 15.0), (&NO_RED, 10.0), (&NO_GREEN, least)] {
                    let is = apart(*a, *b, eyes);
                    assert!(is >= least, "{one}, {other}: {is:.1} of {least}");
                }
            }
        }
    }
}
