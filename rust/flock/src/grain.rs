//! What becomes 8 bits a second time, over the background, loses the fine grain of the sky, and wide steps are seen instead: a tile that
//! lets it through, a picture made darker. So the rest of each division is not rounded but decides with a grain of its own, one step at
//! most and always the same at the same place. It has no pattern and no patches: blue noise, see blue.py.

use crate::blue::HEX;
use crate::sky::{HEIGHT, WIDTH};

pub(crate) const SIZE: usize = 64;
/// Each value 16 times. 4 KB, in the program
static BLUE: [u8; SIZE * SIZE] = {
    const fn digit(c: u8) -> u8 {
        if c <= b'9' {
            c - b'0'
        } else {
            c - b'a' + 10
        }
    }
    let (mut all, mut i) = ([0; SIZE * SIZE], 0);
    while i < all.len() {
        all[i] = digit(HEX[2 * i]) << 4 | digit(HEX[2 * i + 1]);
        i += 1;
    }
    all
};
/// A tile may lie on a picture that has this grain already: it takes it from another place
pub(crate) const TILE_AT: (usize, usize) = (37, 23);

pub(crate) fn row(y: usize) -> &'static [u8; SIZE] {
    let (rows, _) = BLUE.as_chunks::<SIZE>();
    &rows[y % SIZE]
}

pub(crate) fn channels(c: u32) -> [u32; 3] {
    [16, 8, 0].map(|shift| c >> shift & 255)
}

pub(crate) fn opaque([r, g, b]: [u32; 3]) -> u32 {
    0xff00_0000 | r << 16 | g << 8 | b
}

/// A picture as wide as the screen: `part` / 256 of its light. All of it stays as it is
pub fn darken(px: &mut [u32], part: u32) {
    for (y, line) in px.chunks_mut(WIDTH).enumerate() {
        for some in line.chunks_mut(SIZE) {
            for (p, grain) in some.iter_mut().zip(row(y)) {
                *p = opaque(channels(*p).map(|c| (c * part + u32::from(*grain)) >> 8));
            }
        }
    }
}

/// What a tile's pixels get from (x, y) on, again and again: up to one step, times 255
pub(crate) fn turned((x, y): (usize, usize)) -> [u32; SIZE] {
    let (grains, from) = (row(y + TILE_AT.1), (x + TILE_AT.0) % SIZE);
    std::array::from_fn(|i| u32::from(grains[(from + i) % SIZE]) * 255 / 256)
}

/// Whole pixels of a line, from (x, y) on. `over`: the colour, already times `alpha`
fn span(px: &mut [u32], at: (usize, usize), over: [u32; 3], alpha: u32) {
    let (turned, left) = (turned(at), 255 - alpha);
    for some in px.chunks_mut(SIZE) {
        for (p, grain) in some.iter_mut().zip(turned) {
            let under = channels(*p);
            *p = opaque(std::array::from_fn(|i| {
                let all = over[i] + under[i] * left + grain;
                // by 255, exactly
                (all + 1 + (all >> 8)) >> 8
            }));
        }
    }
}

/// A pixel at a round corner, `cover` of 255 of it: as the toolkit has it (draw.c, blend)
fn edge(p: &mut u32, argb: u32, cover: u32) {
    let alpha = ((argb >> 24) * cover + 127) / 255;
    let (over, under) = (channels(argb), channels(*p));
    *p = opaque(std::array::from_fn(|i| (over[i] * alpha + under[i] * (255 - alpha) + 127) / 255));
}

/// How much of 255 of a pixel a round corner covers, as the toolkit has it (draw.c, corner_cov). `x`, `y`: from the tile's corner
pub(crate) fn covered(x: i32, y: i32, (w, h): (i32, i32), radius: i32) -> u32 {
    let out = |at: i32, size: i32| {
        let at = at as f32 + 0.5;
        ((radius as f32 - at).max(at - (size - radius) as f32)).max(0.0)
    };
    let (dx, dy) = (out(x, w), out(y, h));
    if dx <= 0.0 || dy <= 0.0 {
        return 255;
    }
    ((radius as f32 + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0) * 255.0) as u32
}

/// What of a tile lies inside of `within`, on the canvas: left, top, right, bottom
pub(crate) fn seen(within: [i32; 4], [x, y, w, h]: [i32; 4]) -> [i32; 4] {
    let cut =
        |at: i32, size: i32, from: i32, wide: i32, all: usize| (at.max(from).max(0), at.saturating_add(size).min(from.saturating_add(wide)).min(all as i32));
    let ((left, right), (top, end)) = (cut(x, w, within[0], within[2], WIDTH), cut(y, h, within[1], within[3], HEIGHT));
    [left, top, right, end]
}

/// A tile with round corners that lets the background through: `[x, y, w, h]` of the canvas, straight alpha. What lies below is opaque.
/// Its edge is the toolkit's, to the pixel. Only inside of `within` it is drawn, and there it is the same as when all of it is
pub fn tile(px: &mut [u32], within: [i32; 4], [x, y, w, h]: [i32; 4], radius: i32, argb: u32) {
    let radius = radius.min(w / 2).min(h / 2).max(0);
    let alpha = argb >> 24;
    let over = channels(argb).map(|c| c * alpha);
    let [left, top, right, end] = seen(within, [x, y, w, h]);
    for at in top..end {
        let Some(line) = px.get_mut(at as usize * WIDTH..).and_then(|p| p.get_mut(..WIDTH)) else { return };
        let is_round = at < y + radius || at >= y + h - radius;
        let ends = if is_round { radius } else { 0 };
        for column in (left..right.min(x + ends)).chain(left.max(x + w - ends)..right) {
            let p = &mut line[column as usize];
            match covered(column - x, at - y, (w, h), radius) {
                0 => {}
                255 => span(std::slice::from_mut(p), (column as usize, at as usize), over, alpha),
                cover => edge(p, argb, cover),
            }
        }
        let (from, to) = (left.max(x + ends), right.min(x + w - ends));
        if from < to {
            span(&mut line[from as usize..to as usize], (from as usize, at as usize), over, alpha);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::{Sky, LOOKS};

    const TILE: u32 = 0xb41b_1e34;
    const LIT: u32 = 0xd029_2e50;
    const ALL: [i32; 4] = [0, 0, WIDTH as i32, HEIGHT as i32];

    fn sky(i: usize) -> Vec<u32> {
        let mut px = vec![0; WIDTH * HEIGHT];
        Sky::new(&LOOKS[i]).fill(&mut px);
        px
    }

    /// The middle of each square of `size` pixels is what it would be without any steps: this far off at most, of one step
    fn furthest(is: &[u32], exact: impl Fn(usize, usize) -> f64, size: usize, [x, y, w, h]: [usize; 4]) -> f64 {
        let mut most = 0.0f64;
        for (top, left) in (y..=y + h - size).step_by(size).flat_map(|top| (x..=x + w - size).step_by(size).map(move |left| (top, left))) {
            for channel in 0..3 {
                let all = (top..top + size).flat_map(|r| (left..left + size).map(move |c| r * WIDTH + c));
                let off: f64 = all.map(|at| f64::from(channels(is[at])[channel]) - exact(at, channel)).sum();
                most = most.max((off / (size * size) as f64).abs());
            }
        }
        most
    }

    #[test]
    fn each_value_as_often_as_the_others() {
        let mut often = [0; 256];
        BLUE.iter().for_each(|v| often[usize::from(*v)] += 1);
        assert_eq!(often, [16; 256]);
        // and nowhere a patch that is brighter
        for (y, x) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (y, x))) {
            let sum: usize = (0..64).map(|i| usize::from(BLUE[(y + i / 8) % SIZE * SIZE + (x + i % 8) % SIZE])).sum();
            assert!((115..=140).contains(&(sum / 64)), "{y} {x}: {}", sum / 64);
        }
    }

    #[test]
    fn a_tile_has_no_steps() {
        for (i, argb) in (0..LOOKS.len()).flat_map(|i| [(i, TILE), (i, LIT)]) {
            let (under, mut px) = (sky(i), sky(i));
            let place = [100, 60, 1600, 960];
            tile(&mut px, ALL, place.map(|n| n as i32), 0, argb);
            let (alpha, over) = (f64::from(argb >> 24), channels(argb));
            let exact = |at: usize, c: usize| (f64::from(over[c]) * alpha + f64::from(channels(under[at])[c]) * (255.0 - alpha)) / 255.0;
            for at in (0..px.len()).filter(|at| (100..1700).contains(&(at % WIDTH)) && (60..1020).contains(&(at / WIDTH))) {
                assert!((0..3).all(|c| (f64::from(channels(px[at])[c]) - exact(at, c)).abs() < 1.0), "{at}");
            }
            assert!(furthest(&px, exact, 16, place) < 0.1, "{}", furthest(&px, exact, 16, place));
            // rounded, as it was, it has
            let rounded: Vec<u32> = under
                .iter()
                .map(|p| {
                    let mut p = *p;
                    edge(&mut p, argb, 255);
                    p
                })
                .collect();
            assert!(furthest(&rounded, exact, 16, place) > 0.35);
            // the same each time
            let mut again = under.clone();
            tile(&mut again, ALL, place.map(|n| n as i32), 0, argb);
            assert!(again == px);
        }
    }

    #[test]
    fn only_the_tile_is_drawn() {
        let under = sky(0);
        for (place, radius) in [([-20, -9, 90, 60], 20), ([1880, 1050, 90, 60], 20), ([300, 300, 76, 76], 38), ([5, 5, 0, 9], 4), ([3000, 9, 9, 9], 4)] {
            let mut px = under.clone();
            tile(&mut px, ALL, place, radius, TILE);
            let [x, y, w, h] = place;
            for (at, _) in px.iter().zip(&under).enumerate().filter(|(_, (a, b))| a != b) {
                let (column, line) = ((at % WIDTH) as i32, (at / WIDTH) as i32);
                assert!((x..x + w).contains(&column) && (y..y + h).contains(&line), "{place:?}: {column} {line}");
            }
        }
    }

    /// Whoever draws only what has changed gets the same pixels
    #[test]
    fn a_part_is_as_the_whole() {
        let (under, place) = (sky(0), [531, 194, 417, 285]);
        let mut whole = under.clone();
        tile(&mut whole, ALL, place, 24, TILE);
        for within in [[600, 200, 1, 90], [500, 180, 50, 40], [930, 450, 77, 300], [0, 0, 10, 10]] {
            let mut px = under.clone();
            tile(&mut px, within, place, 24, TILE);
            let [x, y, w, h] = within;
            for at in 0..px.len() {
                let is_in = (x..x + w).contains(&((at % WIDTH) as i32)) && (y..y + h).contains(&((at / WIDTH) as i32));
                assert_eq!(px[at], if is_in { whole[at] } else { under[at] }, "{within:?} {at}");
            }
        }
    }

    #[test]
    fn a_darker_picture_has_no_steps() {
        // a step each 40 lines, as in a file of 8 bits
        let file: Vec<u32> = (0..WIDTH * HEIGHT).map(|at| opaque([at / WIDTH / 40, 90 + at / WIDTH / 40, 255 - at / WIDTH / 40].map(|c| c as u32))).collect();
        for part in [92, 100, 200, 255] {
            let mut px = file.clone();
            darken(&mut px, part);
            let exact = |at: usize, c: usize| f64::from(channels(file[at])[c] * part) / 256.0;
            assert!(furthest(&px, exact, 16, [0, 0, WIDTH, HEIGHT]) < 0.1, "{part}");
        }
        let mut px = file.clone();
        darken(&mut px, 256);
        assert!(px == file, "one that is not too bright stays the User's own");
    }
}
