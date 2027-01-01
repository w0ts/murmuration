//! The pictures of the top bar, drawn as lines with smooth edges.

use std::rc::Rc;

use home_ui::redraw;
use home_ui::{Canvas, HEIGHT, WIDTH};

use crate::kit;

/// From the middle, y down
enum Shape {
    Line([f32; 4]),
    /// x, y, radius, from and to in degrees: 0 right, 90 down
    Arc([f32; 5]),
    /// x, y, radius
    Disc([f32; 3]),
    /// Three corners, clockwise
    Triangle([f32; 6]),
    /// Five points, one up: how far they are from the middle
    Star(f32),
}
use Shape::{Arc, Disc, Line, Star, Triangle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Resume,
    Network,
    Browser,
    Folder,
    Cast,
    Tv,
    Settings,
    Play,
    Star,
    Card,
    Room,
}

/// About 48 x 48 around the middle
const HALF: i32 = 28;
/// Half the width of a line
const STROKE: f32 = 2.1;
const DEGREE: f32 = 0.017_453_293;
/// The ring round an icon: once round in so many steps
pub const STEPS: i32 = 20;
const RING: f32 = 35.0;
const RING_HALF: i32 = 38;
/// In degrees
const RING_LONG: f32 = 100.0;

const RESUME: &[Shape] =
    &[Arc([0.0, 0.0, 20.0, -50.0, 230.0]), Line([12.9, -15.3, 14.0, -24.0]), Line([12.9, -15.3, 21.5, -14.0]), Triangle([-5.0, -9.0, 9.0, 0.0, -5.0, 9.0])];
const NETWORK: &[Shape] =
    &[Arc([0.0, 15.0, 12.0, 225.0, 315.0]), Arc([0.0, 15.0, 22.0, 225.0, 315.0]), Arc([0.0, 15.0, 32.0, 225.0, 315.0]), Disc([0.0, 15.0, 4.0])];
/// A globe
const BROWSER: &[Shape] =
    &[Arc([0.0, 0.0, 20.0, 0.0, 360.0]), Arc([16.0, 0.0, 25.6, 128.7, 231.3]), Arc([-16.0, 0.0, 25.6, -51.3, 51.3]), Line([-20.0, 0.0, 20.0, 0.0])];
const FOLDER: &[Shape] = &[
    Line([-21.0, 16.0, -21.0, -15.0]),
    Line([-21.0, -15.0, -7.0, -15.0]),
    Line([-7.0, -15.0, -2.0, -9.0]),
    Line([-2.0, -9.0, 21.0, -9.0]),
    Line([21.0, -9.0, 21.0, 16.0]),
    Line([21.0, 16.0, -21.0, 16.0]),
];
/// With an exclamation mark
const CARD: &[Shape] = &[
    Line([-15.0, 20.0, -15.0, -20.0]),
    Line([-15.0, -20.0, 7.0, -20.0]),
    Line([7.0, -20.0, 15.0, -12.0]),
    Line([15.0, -12.0, 15.0, 20.0]),
    Line([15.0, 20.0, -15.0, 20.0]),
    Line([0.0, -9.0, 0.0, 4.0]),
    Disc([0.0, 11.5, 2.8]),
];
const CAST: &[Shape] = &[
    Line([-22.0, -8.0, -22.0, -17.0]),
    Line([-22.0, -17.0, 22.0, -17.0]),
    Line([22.0, -17.0, 22.0, 17.0]),
    Line([22.0, 17.0, 4.0, 17.0]),
    Arc([-22.0, 17.0, 9.0, 270.0, 360.0]),
    Arc([-22.0, 17.0, 17.0, 270.0, 360.0]),
    Disc([-21.0, 16.0, 3.0]),
];
/// A screen on its foot, and an arrow up into it
const TV: &[Shape] = &[
    Line([-9.0, 11.0, -22.0, 11.0]),
    Line([-22.0, 11.0, -22.0, -17.0]),
    Line([-22.0, -17.0, 22.0, -17.0]),
    Line([22.0, -17.0, 22.0, 11.0]),
    Line([22.0, 11.0, 9.0, 11.0]),
    Triangle([0.0, 2.0, 13.0, 20.0, -13.0, 20.0]),
];
/// An eye
const ROOM: &[Shape] = &[Arc([0.0, 14.0, 26.0, 212.6, 327.4]), Arc([0.0, -14.0, 26.0, 32.6, 147.4]), Arc([0.0, 0.0, 6.5, 0.0, 360.0]), Disc([0.0, 0.0, 2.6])];
const PLAY: &[Shape] = &[Arc([0.0, 0.0, 22.0, 0.0, 360.0]), Triangle([-6.0, -10.0, 11.0, 0.0, -6.0, 10.0])];
const STAR: &[Shape] = &[Star(17.0)];
const SETTINGS: &[Shape] = &[
    Arc([0.0, 0.0, 14.0, 0.0, 360.0]),
    Arc([0.0, 0.0, 5.0, 0.0, 360.0]),
    Line([0.0, -15.0, 0.0, -21.0]),
    Line([0.0, 15.0, 0.0, 21.0]),
    Line([-15.0, 0.0, -21.0, 0.0]),
    Line([15.0, 0.0, 21.0, 0.0]),
    Line([10.6, 10.6, 14.8, 14.8]),
    Line([-10.6, 10.6, -14.8, 14.8]),
    Line([10.6, -10.6, 14.8, -14.8]),
    Line([-10.6, -10.6, -14.8, -14.8]),
];

fn to_line(x: f32, y: f32, [x0, y0, x1, y1]: [f32; 4]) -> f32 {
    let (dx, dy) = (x1 - x0, y1 - y0);
    let along = (((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (x - x0 - along * dx).hypot(y - y0 - along * dy)
}

fn to_arc(x: f32, y: f32, [cx, cy, r, from, to]: [f32; 5]) -> f32 {
    let at = (y - cy).atan2(x - cx) / DEGREE;
    if [-360.0, 0.0, 360.0].iter().any(|turn| (from..=to).contains(&(at + turn))) {
        return ((x - cx).hypot(y - cy) - r).abs();
    }
    let end = |angle: f32| (x - cx - r * (angle * DEGREE).cos()).hypot(y - cy - r * (angle * DEGREE).sin());
    end(from).min(end(to))
}

/// Inside is below 0; good enough outside for one pixel of edge
fn to_triangle(x: f32, y: f32, a: [f32; 6]) -> f32 {
    let side = |i: usize| {
        let (x0, y0) = (a[2 * i], a[2 * i + 1]);
        let (dx, dy) = (a[(2 * i + 2) % 6] - x0, a[(2 * i + 3) % 6] - y0);
        ((x - x0) * dy - (y - y0) * dx) / dx.hypot(dy)
    };
    side(0).max(side(1)).max(side(2))
}

/// To the line from a point to the corner beside it; the other nine are the same, turned
fn to_star(x: f32, y: f32, r: f32) -> f32 {
    let turn = 72.0 * DEGREE;
    let angle = x.atan2(-y);
    let angle = (angle - turn * (angle / turn).round()).abs();
    let (x, y) = (x.hypot(y) * angle.sin(), x.hypot(y) * angle.cos());
    let (dx, dy) = (0.45 * r * (turn / 2.0).sin(), 0.45 * r * (turn / 2.0).cos() - r);
    (dx * (y - r) - dy * x) / dx.hypot(dy)
}

impl Shape {
    /// How far a point is from its edge
    fn far(&self, x: f32, y: f32) -> f32 {
        match *self {
            Line(a) => to_line(x, y, a) - STROKE,
            Arc(a) => to_arc(x, y, a) - STROKE,
            Disc([cx, cy, r]) => (x - cx).hypot(y - cy) - r,
            Triangle(a) => to_triangle(x, y, a),
            Star(r) => to_star(x, y, r),
        }
    }
}

fn mix(under: u32, over: u32, part: f32) -> u32 {
    kit::cover(under, over, (part * 256.0).round_ties_even() as u32)
}

pub fn draw(c: &mut impl Canvas, icon: Icon, x: i32, y: i32, color: u32) {
    let shapes = match icon {
        Icon::Resume => RESUME,
        Icon::Network => NETWORK,
        Icon::Browser => BROWSER,
        Icon::Folder => FOLDER,
        Icon::Card => CARD,
        Icon::Cast => CAST,
        Icon::Tv => TV,
        Icon::Settings => SETTINGS,
        Icon::Room => ROOM,
        Icon::Play => PLAY,
        Icon::Star => STAR,
    };
    if x < HALF || y < HALF || x >= WIDTH - HALF || y >= HEIGHT - HALF {
        return;
    }
    let paint = move |x: i32, y: i32, under: u32| {
        let (x, y) = ((x - HALF) as f32 + 0.5, (y - HALF) as f32 + 0.5);
        let far = shapes.iter().map(|s| s.far(x, y)).fold(1e9, f32::min);
        let part = (0.5 - far).min(1.0);
        if part > 0.0 {
            mix(under, color, part)
        } else {
            under
        }
    };
    c.paint(redraw::mix(1 + icon as u64, color.into()), [x - HALF, y - HALF, 2 * HALF, 2 * HALF], Rc::new(paint));
}

/// Something starts: a part of a ring that turns, between the icon and the edge of its tile
pub fn ring(c: &mut impl Canvas, x: i32, y: i32, step: i32, color: u32) {
    let from = (step * 360 / STEPS) as f32 - 90.0;
    let arc = Arc([0.0, 0.0, RING, from, from + RING_LONG]);
    let paint = move |x: i32, y: i32, under: u32| {
        let (x, y) = ((x - RING_HALF) as f32 + 0.5, (y - RING_HALF) as f32 + 0.5);
        // most of it is beside the ring
        if (x.hypot(y) - RING).abs() > STROKE + 0.5 {
            return under;
        }
        let part = (0.5 - arc.far(x, y)).min(1.0);
        if part > 0.0 {
            mix(under, color, part)
        } else {
            under
        }
    };
    let what = redraw::mix(1000 + u64::from(step.cast_unsigned()), color.into());
    c.paint(what, [x - RING_HALF, y - RING_HALF, 2 * RING_HALF, 2 * RING_HALF], Rc::new(paint));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far() {
        assert_eq!(to_line(0.0, 5.0, [-3.0, 0.0, 3.0, 0.0]), 5.0);
        assert_eq!(to_line(6.0, 4.0, [-3.0, 0.0, 3.0, 0.0]), 5.0);
        // a quarter from the right to below, and past its end
        assert!(to_arc(0.0, 12.0, [0.0, 0.0, 10.0, 0.0, 90.0]) - 2.0 < 1e-4);
        assert!((to_arc(-3.0, 10.0, [0.0, 0.0, 10.0, 0.0, 90.0]) - 3.0).abs() < 1e-4);
        assert!(to_triangle(0.0, 0.0, [-5.0, -9.0, 9.0, 0.0, -5.0, 9.0]) < 0.0);
        assert!(to_star(0.0, 0.0, 10.0) < 0.0 && to_star(0.0, -9.5, 10.0) < 0.0 && to_star(0.0, 9.5, 10.0) > 0.0 && to_star(5.6, 7.7, 10.0) < 0.0);
        assert!(to_triangle(-6.0, 0.0, [-5.0, -9.0, 9.0, 0.0, -5.0, 9.0]) > 0.0);
    }

    #[test]
    fn colours() {
        assert_eq!(mix(0xff00_0000, 0xffff_ff00, 1.0), 0xffff_ff00);
        assert_eq!(mix(0xff10_2030, 0xffff_ffff, 0.0), 0xff10_2030);
        // over a picture that is seen through
        assert_eq!(mix(0x0010_2030, 0xffff_ffff, 0.0), 0x0010_2030);
        assert_eq!(mix(0, 0xff40_8020, 0.5), 0x8040_8020);
        assert_eq!(mix(0x8000_0000, 0xffff_ffff, 1.0), 0xffff_ffff);
        assert_eq!(mix(0xff00_0000, 0xff00_00ff, 0.5), 0xff00_0080);
    }
}
