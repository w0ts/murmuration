//! A decoded picture made small: RGB565, each pixel the mean of what it covers.

use crate::enlarge::stretched;
use crate::preview::Decoded;

/// At most; for 16:9 it is 328 x 184. The picture's shape stays
pub const W: usize = 328;
pub const H: usize = 185;
/// Brightness, and how much it differs: such a picture says nothing
const DARK: i64 = 24;
const FLAT: i64 = 6;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Small {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<u8>,
    /// There is something to see
    pub says: bool,
}

/// One of the three planes of a picture
#[derive(Clone, Copy)]
pub struct Plane<'a> {
    pub bytes: &'a [u8],
    pub stride: usize,
}

/// From, and up to
type Range = (usize, usize);

impl Plane<'_> {
    fn mean(&self, (x0, x1): Range, (y0, y1): Range) -> i32 {
        let rows = (y0..y1).map(|y| &self.bytes[y * self.stride..][x0..x1]);
        let sum: u32 = rows.map(|row| row.iter().map(|b| u32::from(*b)).sum::<u32>()).sum();
        (sum / ((x1 - x0) * (y1 - y0)) as u32) as i32
    }
}

/// Part `i` of `parts` of so many pixels, at least one
fn covered(i: usize, parts: usize, pixels: usize) -> Range {
    let from = i * pixels / parts;
    (from, ((i + 1) * pixels / parts).max(from + 1))
}

/// The same in the colours, which have half the pixels
fn halved((from, to): Range, pixels: usize) -> Range {
    let half = (from / 2).min(pixels / 2 - 1);
    (half, (to / 2).max(half + 1))
}

/// BT.709, or BT.601 for small pictures, in 1/1024
fn colour(y: i32, u: i32, v: i32, full: bool, hd: bool) -> [u8; 2] {
    let (l, c) = if full { (y * 1024, 1024) } else { ((y - 16) * 1192, 1166) };
    let (a, b) = ((u - 128) * c / 1024, (v - 128) * c / 1024);
    let [red, green_a, green_b, blue] = if hd { [1613, 192, 479, 1900] } else { [1436, 352, 731, 1815] };
    let clip = |v: i32| (v / 1024).clamp(0, 255) as u16;
    let (red, green, blue) = (clip(l + b * red), clip(l - a * green_a - b * green_b), clip(l + a * blue));
    (red >> 3 << 11 | green >> 2 << 5 | blue >> 3).to_le_bytes()
}

/// `shape`: of one of its pixels
pub fn small(p: &Decoded, shape: (i32, i32)) -> Small {
    let (x, y) = stretched(p.w as i32, p.h as i32, shape);
    let (w, h) = if x * H as i64 >= y * W as i64 { (W, (W as i64 * y / x) as usize) } else { ((H as i64 * x / y) as usize, H) };
    let (w, h) = (w.max(2), h.max(2));
    let mut rgb = Vec::with_capacity(w * h * 2);
    let (mut sum, mut squares) = (0i64, 0i64);
    for j in 0..h {
        let ys = covered(j, h, p.h);
        for i in 0..w {
            let xs = covered(i, w, p.w);
            let light = p.y.mean(xs, ys);
            let (half_x, half_y) = (halved(xs, p.w), halved(ys, p.h));
            rgb.extend(colour(light, p.u.mean(half_x, half_y), p.v.mean(half_x, half_y), p.full, p.h >= 720));
            sum += i64::from(light);
            squares += i64::from(light * light);
        }
    }
    let n = (w * h) as i64;
    let middle = sum / n;
    Small { w, h, rgb, says: middle > DARK && squares / n - middle * middle > FLAT * FLAT }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grey(w: usize, h: usize, light: impl Fn(usize, usize) -> u8, shape: (i32, i32)) -> Small {
        let y: Vec<u8> = (0..w * h).map(|i| light(i % w, i / w)).collect();
        let colours = vec![128; (w / 2) * (h / 2)];
        let half = Plane { bytes: &colours, stride: w / 2 };
        small(&Decoded { y: Plane { bytes: &y, stride: w }, u: half, v: half, w, h, full: true }, shape)
    }

    #[test]
    fn its_shape_stays() {
        let size = |w, h, shape| {
            let s = grey(w, h, |_, _| 99, shape);
            assert_eq!(s.rgb.len(), s.w * s.h * 2);
            (s.w, s.h)
        };
        assert_eq!(size(1280, 720, (0, 0)), (328, 184));
        assert_eq!(size(720, 576, (16, 15)), (246, 185));
        assert_eq!(size(720, 576, (0, 9)), (231, 185));
        assert_eq!((size(2, 1080, (1, 1)), size(1920, 2, (1, 1)), size(3, 3, (1, 1))), ((2, 185), (328, 2), (185, 185)));
    }

    #[test]
    fn what_says_something() {
        assert!(!grey(640, 360, |_, _| 200, (1, 1)).says);
        assert!(!grey(640, 360, |x, _| (x / 40) as u8, (1, 1)).says);
        assert!(grey(640, 360, |x, _| (x / 3) as u8, (1, 1)).says);
    }

    #[test]
    fn colours() {
        assert_eq!(colour(255, 128, 128, true, true), 0xffffu16.to_le_bytes());
        assert_eq!(colour(16, 128, 128, false, false), [0, 0]);
        assert_eq!(colour(63, 102, 240, false, true), 0xf800u16.to_le_bytes());
    }
}
