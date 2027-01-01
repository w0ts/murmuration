//! The background blurred, for what lies on it: the ground of a tile is this and nothing sharp, and the tile's colour lies on that. The
//! radius is one standard deviation in pixels of the screen, as behind a panel over a receiver's picture (view/panel_blur.h) and behind the
//! buttons over the front camera (mods/home/over/behind.h). It is computed once, on a small copy of the background.

use crate::grain::{self, channels, covered, opaque, seen};
use crate::sky::{Sky, HEIGHT, WIDTH};

/// Pixels of the screen, across and down, that are one in the small copy. For a picture and a radius below 5 the finer ones: a sky has
/// nothing fine in it
const CELL: usize = 4;
const FINE_CELL: usize = 2;
const COARSE: i32 = 5;
/// A wider bell than this, in cells, and the copy is halved first: nobody sees a difference
const WIDEST: f32 = 4.4;
/// So large a cell becomes at most, for a radius of RADIUS_MOST
const WIDEST_CELL: usize = 16;
const RADIUS_MOST: i32 = 70;
/// What the cells (1/12) and the straight lines between them (1/6) soften already: of the square of the radius, in cells
const SOFT_ALREADY: f32 = 0.25;

struct Small<const N: usize> {
    cells: Vec<[f32; N]>,
    cols: usize,
    /// Pixels of the screen in a cell
    step: usize,
}

impl<const N: usize> Small<N> {
    fn rows(&self) -> usize {
        self.cells.len() / self.cols
    }

    fn halved(&self) -> Self {
        let (cols, rows) = (self.cols.div_ceil(2), self.rows().div_ceil(2));
        let at = |x: usize, y: usize| self.cells[y.min(self.rows() - 1) * self.cols + x.min(self.cols - 1)];
        let four = |i: usize| {
            let (x, y) = (i % cols * 2, i / cols * 2);
            let all = [at(x, y), at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)];
            std::array::from_fn(|c| all.iter().map(|cell| cell[c]).sum::<f32>() / 4.0)
        };
        Self { cells: (0..cols * rows).map(four).collect(), cols, step: self.step * 2 }
    }

    /// `radius`: in pixels of the screen. `widest`: as WIDEST
    fn soft(self, radius: i32, widest: f32) -> Self {
        let radius = radius.max(1) as f32;
        let mut small = self;
        while radius / small.step as f32 > widest {
            small = small.halved();
        }
        small.blurred(radius / small.step as f32)
    }

    /// `radius`: in cells
    fn blurred(&self, radius: f32) -> Self {
        let bell = bell(radius);
        let (reach, cols, rows) = (bell.len() / 2, self.cols, self.rows());
        let mut down = vec![[0.0; N]; self.cells.len()];
        for (y, line) in down.chunks_exact_mut(cols).enumerate() {
            for (i, part) in bell.iter().enumerate() {
                let from = mirrored(y + i, reach, rows) * cols;
                add(line, &self.cells[from..from + cols], *part);
            }
        }
        let mut cells = vec![[0.0; N]; self.cells.len()];
        let mut wide = vec![[0.0; N]; cols + 2 * reach];
        for (line, from) in cells.chunks_exact_mut(cols).zip(down.chunks_exact(cols)) {
            wide.iter_mut().enumerate().for_each(|(x, to)| *to = from[mirrored(x, reach, cols)]);
            for (i, part) in bell.iter().enumerate() {
                add(line, &wide[i..i + cols], *part);
            }
        }
        Self { cells, cols, step: self.step }
    }
}

fn add<const N: usize>(to: &mut [[f32; N]], from: &[[f32; N]], part: f32) {
    to.as_flattened_mut().iter_mut().zip(from.as_flattened()).for_each(|(to, from)| *to += from * part);
}

/// Beyond the edge it goes on as in a mirror. `at` counts from `reach` before the first one
fn mirrored(at: usize, reach: usize, size: usize) -> usize {
    let at = if at < reach { reach - at - 1 } else { at - reach };
    if at < size { at } else { (2 * size).saturating_sub(at + 1) }.min(size - 1)
}

/// All of it is 1
fn bell(radius: f32) -> Vec<f32> {
    let square = (radius * radius - SOFT_ALREADY).max(0.01);
    let reach = (square.sqrt() * 3.0).ceil() as i32;
    let parts: Vec<f32> = (-reach..=reach).map(|i| (-((i * i) as f32) / (2.0 * square)).exp()).collect();
    let all: f32 = parts.iter().sum();
    parts.into_iter().map(|part| part / all).collect()
}

/// The two cells that a pixel lies between, and how much of 256 the second one has
fn between(at: usize, step: usize, cells: usize) -> (usize, usize, u32) {
    let at = (((2 * at + 1) * 128 / step) as i32 - 128).max(0) as usize;
    let first = (at >> 8).min(cells - 1);
    (first, (first + 1).min(cells - 1), (at & 255) as u32)
}

/// A line of the screen, red, green and blue each for itself, and a part of a cell more at both ends
type Wide = [[u32; WIDTH + 2 * WIDEST_CELL]; 3];

pub struct Soft {
    /// As in `Small`, in whole numbers: 256 steps for each of the screen's
    cells: Vec<[u32; 3]>,
    cols: usize,
    step: usize,
}

impl Soft {
    /// `row`: the small copy, row by row, `step` pixels in each cell
    fn new(radius: i32, step: usize, row: impl Fn(usize, &mut [[f32; 3]])) -> Self {
        let cols = WIDTH / step;
        let mut small = Small::<3> { cells: vec![[0.0; 3]; cols * (HEIGHT / step)], cols, step };
        small.cells.chunks_exact_mut(cols).enumerate().for_each(|(y, line)| row(y, line));
        let Small { cells, cols, step } = small.soft(radius.min(RADIUS_MOST), WIDEST);
        Self { cells: cells.into_iter().map(|cell| cell.map(|c| (c + 0.5) as u32)).collect(), cols, step }
    }

    pub fn of_sky(sky: &Sky, radius: i32) -> Self {
        Self::new(radius, CELL, |y, line| sky.cells(CELL, y, line))
    }

    /// A picture as large as the screen
    pub fn of_picture(px: &[u32], radius: i32) -> Self {
        let step = if radius < COARSE { FINE_CELL } else { CELL };
        Self::new(radius, step, |y, line| {
            for (x, cell) in line.iter_mut().enumerate() {
                let of = |r: usize| px[(y * step + r) * WIDTH + x * step..][..step].iter().map(|p| channels(*p));
                let sum = (0..step).flat_map(of).fold([0; 3], |all: [u32; 3], c| std::array::from_fn(|k| all[k] + c[k]));
                *cell = sum.map(|c| c as f32 * 256.0 / (step * step) as f32);
            }
        })
    }

    /// From (x, y) on, `n` pixels without a grain. Those between the middles of two cells, `STEP` of them, are a straight line. Where in
    /// `out` the first one is
    fn across<const STEP: usize>(&self, out: &mut Wide, (x, y): (usize, usize), n: usize) -> usize {
        let (upper, lower, part) = between(y, STEP, self.cells.len() / self.cols);
        let (upper, lower) = (&self.cells[upper * self.cols..][..self.cols], &self.cells[lower * self.cols..][..self.cols]);
        let (first, lead) = ((x + STEP / 2) / STEP, (x + STEP / 2) % STEP);
        for (c, out) in out.iter_mut().enumerate() {
            let down = |i: usize| {
                let i = i.min(self.cols - 1);
                ((upper[i][c] * (256 - part) + lower[i][c] * part) >> 8) as i32
            };
            let mut from = down(first.saturating_sub(1));
            for (i, some) in out.as_chunks_mut::<STEP>().0.iter_mut().enumerate().take((lead + n).div_ceil(STEP)) {
                let to = down(first + i);
                *some = std::array::from_fn(|k| (from + ((to - from) * ((2 * k + 1) * 128 / STEP) as i32 >> 8)) as u32);
                from = to;
            }
        }
        lead
    }

    /// Pixels of a line from (x, y) on, with `argb` over them. 256 steps for each of the screen's become one with the grain (grain.rs)
    fn line(&self, out: &mut [u32], wide: &mut Wide, (x, y): (usize, usize), argb: u32) {
        let across = match self.step {
            2 => Self::across::<2>,
            4 => Self::across::<4>,
            8 => Self::across::<8>,
            _ => Self::across::<WIDEST_CELL>,
        };
        let lead = across(self, wide, (x, y), out.len());
        let (alpha, grains) = (argb >> 24, grain::turned((x, y)));
        let ([r, g, b], left) = (channels(argb).map(|c| c * alpha), 255 - alpha);
        for (i, some) in out.chunks_mut(grain::SIZE).enumerate() {
            let [reds, greens, blues] = wide.each_ref().map(|c| &c[lead + i * grain::SIZE..][..some.len()]);
            for ((((p, red), green), blue), grain) in some.iter_mut().zip(reds).zip(greens).zip(blues).zip(&grains) {
                let one = |over: u32, under: u32| {
                    let all = over + ((under * left) >> 8) + grain;
                    // by 255, exactly
                    (all + 1 + (all >> 8)) >> 8
                };
                *p = 0xff00_0000 | one(r, *red) << 16 | one(g, *green) << 8 | one(b, *blue);
            }
        }
    }

    /// A tile with round corners, as grain::tile, but its ground is the blurred background up to its edge. Nothing of what was there is
    /// seen through it, and no pixel of it is by chance the one that was there: who draws on the open background only knows by that where
    /// it is (sky.rs, Painter)
    pub fn tile(&self, px: &mut [u32], within: [i32; 4], [x, y, w, h]: [i32; 4], radius: i32, argb: u32) {
        let radius = radius.min(w / 2).min(h / 2).max(0);
        let [left, top, right, end] = seen(within, [x, y, w, h]);
        if left >= right {
            return;
        }
        let (mut line, mut wide) = ([0; WIDTH], [[0; WIDTH + 2 * WIDEST_CELL]; 3]);
        for at in top..end {
            let Some(page) = px.get_mut(at as usize * WIDTH..).and_then(|p| p.get_mut(left as usize..right as usize)) else { return };
            let line = &mut line[..page.len()];
            self.line(line, &mut wide, (left as usize, at as usize), argb);
            let is_round = at < y + radius || at >= y + h - radius;
            let ends = if is_round { radius } else { 0 };
            // between its corners
            let from = (x + ends).clamp(left, right);
            let to = (x + w - ends).clamp(from, right);
            for column in (left..from).chain(to..right) {
                let i = (column - left) as usize;
                page[i] = match covered(column - x, at - y, (w, h), radius) {
                    0 => continue,
                    255 => other(page[i], line[i]),
                    cover => mixed(page[i], line[i], cover),
                };
            }
            let middle = (from - left) as usize..(to - left) as usize;
            page[middle.clone()].iter_mut().zip(&line[middle]).for_each(|(p, new)| *p = other(*p, *new));
        }
    }
}

/// The new one, and never by chance the one that was there
fn other(was: u32, new: u32) -> u32 {
    new ^ u32::from(was == new)
}

fn mixed(under: u32, over: u32, part: u32) -> u32 {
    let (under, over) = (channels(under), channels(over));
    opaque(std::array::from_fn(|i| (over[i] * part + under[i] * (255 - part) + 127) / 255))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::LOOKS;

    const ALL: [i32; 4] = [0, 0, WIDTH as i32, HEIGHT as i32];
    const WHITE: u32 = 0xffff_ffff;
    const NIGHT: u32 = 0xff00_0000;

    /// Fine and coarse, bright and dark
    fn picture() -> Vec<u32> {
        (0..WIDTH * HEIGHT)
            .map(|at| (at % WIDTH, at / WIDTH))
            .map(|(x, y)| opaque([(x / 9 % 2 * 220) as u32, (y / 40 * 9) as u32, ((x ^ y) & 255) as u32]))
            .collect()
    }

    /// The integral of the bell
    fn normal(x: f64) -> f64 {
        let steps = 400;
        let one = |t: f64| (-t * t / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt();
        let wide = x / f64::from(steps);
        0.5 + (0..steps).map(|i| one((f64::from(i) + 0.5) * wide) * wide).sum::<f64>()
    }

    /// Pixel by pixel, and nothing of it is for speed
    fn plain_line(soft: &Soft, out: &mut [u32], (x, y): (usize, usize), argb: u32) {
        let (upper, lower, part) = between(y, soft.step, soft.cells.len() / soft.cols);
        let (upper, lower) = (&soft.cells[upper * soft.cols..][..soft.cols], &soft.cells[lower * soft.cols..][..soft.cols]);
        let (alpha, grains) = (argb >> 24, grain::row(y + grain::TILE_AT.1));
        let (over, left) = (channels(argb).map(|c| c * alpha), 255 - alpha);
        let down = |i: usize| -> [i32; 3] { std::array::from_fn(|c| ((upper[i][c] * (256 - part) + lower[i][c] * part) >> 8) as i32) };
        let (mut x, mut out) = (x, out);
        while !out.is_empty() {
            // up to the middle of the next cell it is a straight line
            let (first, second, part) = between(x, soft.step, soft.cols);
            let now = if x < soft.step / 2 { soft.step / 2 - x } else { soft.step - (x - soft.step / 2) % soft.step }.min(out.len());
            let (these, rest) = out.split_at_mut(now);
            let (from, to, each) = (down(first), down(second), if x < soft.step / 2 { 0 } else { 256 / soft.step as i32 });
            let slope: [i32; 3] = std::array::from_fn(|c| to[c] - from[c]);
            for (i, p) in these.iter_mut().enumerate() {
                let (part, grain) = (part as i32 + each * i as i32, u32::from(grains[(x + i + grain::TILE_AT.0) % grain::SIZE]) * 255 / 256);
                let one = |c: usize| {
                    let all = over[c] + (((from[c] + (slope[c] * part >> 8)) as u32 * left) >> 8) + grain;
                    // by 255, exactly
                    (all + 1 + (all >> 8)) >> 8
                };
                *p = 0xff00_0000 | one(0) << 16 | one(1) << 8 | one(2);
            }
            (x, out) = (x + now, rest);
        }
    }

    #[test]
    fn a_line_is_what_it_is_pixel_by_pixel() {
        let px = picture();
        for (radius, argb) in [(1, 0xb41b_1e34), (4, 0x001b_1e34), (10, 0xd029_2e50), (30, 0xff29_2e50), (60, 0x0100_0000)] {
            let soft = Soft::of_picture(&px, radius);
            let mut wide = [[0; WIDTH + 2 * WIDEST_CELL]; 3];
            for ((x, n), y) in [(0, WIDTH), (1, 7), (2, 1), (3, 200), (5, 64), (1000, 129), (WIDTH - 1, 1), (WIDTH - 67, 67)]
                .into_iter()
                .zip([0, 1, 2, 3, 539, 540, 1078, 1079])
            {
                let (mut is, mut want) = (vec![0; n], vec![0; n]);
                soft.line(&mut is, &mut wide, (x, y), argb);
                plain_line(&soft, &mut want, (x, y), argb);
                assert!(is == want, "{radius} {argb:x} {x} {y}");
            }
        }
    }

    #[test]
    fn an_edge_is_as_wide_as_the_radius_says() {
        for across in [true, false] {
            let middle = if across { WIDTH / 2 + 3 } else { HEIGHT / 2 + 1 };
            let px: Vec<u32> = (0..WIDTH * HEIGHT).map(|at| if (if across { at % WIDTH } else { at / WIDTH }) < middle { NIGHT } else { WHITE }).collect();
            let mut before = 0.0;
            for radius in 1..=15 {
                let (soft, mut out) = (Soft::of_picture(&px, radius), px.clone());
                soft.tile(&mut out, ALL, ALL, 0, 0);
                let is = |off: i32| {
                    let at = (middle as i32 + off) as usize;
                    f64::from(channels(out[if across { 500 * WIDTH + at } else { at * WIDTH + 700 }])[0])
                };
                let book = |off: i32| 255.0 * normal((f64::from(off) + 0.5) / f64::from(radius));
                let most = (-100..100).map(|off| (is(off) - book(off)).abs()).fold(0.0, f64::max);
                // the edge's slope is a bell: its width, from the steps between the pixels
                let steps = || (-100..99).map(|off| (f64::from(off) + 1.0, (is(off + 1) - is(off)) / 255.0));
                let mean: f64 = steps().map(|(at, part)| at * part).sum();
                let wide = steps().map(|(at, part)| (at - mean).powi(2) * part).sum::<f64>().sqrt();
                eprintln!("{radius} px: {wide:.2} wide, at most {most:.1} off");
                // cells of 2 pixels cannot follow the bell of 1
                assert!(most < if radius < 2 { 20.0 } else { 5.0 }, "{radius} px: {most} of 255 off");
                assert!((wide - f64::from(radius)).abs() < 0.7 && wide > before + 0.4, "{radius} px: {wide} after {before}");
                before = wide;
            }
        }
    }

    /// Whatever was there, and whatever the colour lets through: below it is always the same
    #[test]
    fn all_of_its_ground_is_blurred() {
        let under = picture();
        for radius in [1, 4, 5, 10, 25] {
            let soft = Soft::of_picture(&under, radius);
            let place = [300, 200, 500, 300];
            let drawn = |on: &[u32], argb: u32| {
                let mut px = on.to_vec();
                soft.tile(&mut px, ALL, place, 24, argb);
                px
            };
            let night = vec![NIGHT; WIDTH * HEIGHT];
            let (clear, half, full) = (drawn(&under, 0x001b_1e34), drawn(&under, 0x801b_1e34), drawn(&under, 0xff1b_1e34));
            let on_night = drawn(&night, 0x001b_1e34);
            for (x, y) in (300..800).flat_map(|x| (200..500).map(move |y| (x, y))) {
                if covered(x - 300, y - 200, (500, 300), 24) < 255 {
                    continue;
                }
                let at = y as usize * WIDTH + x as usize;
                let near = |a: u32, b: u32, most: u32| channels(a).iter().zip(channels(b)).all(|(a, b)| a.abs_diff(b) <= most);
                assert!(near(clear[at], on_night[at], 1), "{radius}: the page is seen through it at {x} {y}");
                assert!(near(full[at], 0xff1b_1e34, 1));
                let below: [u32; 3] = std::array::from_fn(|c| (channels(0xff1b_1e34)[c] * 128 + channels(clear[at])[c] * 127) / 255);
                assert!(near(half[at], opaque(below), 2), "{radius}: {x} {y}");
                assert!(clear[at] != under[at]);
            }
        }
    }

    #[test]
    fn a_part_is_as_the_whole_and_nothing_beside_it() {
        let (under, place) = (picture(), [531, 194, 417, 285]);
        let soft = Soft::of_picture(&under, 10);
        let mut whole = under.clone();
        soft.tile(&mut whole, ALL, place, 24, 0xb41b_1e34);
        assert_eq!(whole[194 * WIDTH + 531], under[194 * WIDTH + 531], "the corner is round");
        for within in [ALL, [600, 200, 1, 90], [500, 180, 50, 40], [930, 450, 77, 300], [0, 0, 10, 10], [-50, -9, 700, 300]] {
            let mut px = under.clone();
            soft.tile(&mut px, within, place, 24, 0xb41b_1e34);
            let is_in = |[x, y, w, h]: [i32; 4], at: usize| (x..x + w).contains(&((at % WIDTH) as i32)) && (y..y + h).contains(&((at / WIDTH) as i32));
            for at in 0..px.len() {
                assert_eq!(px[at], if is_in(within, at) && is_in(place, at) { whole[at] } else { under[at] }, "{within:?} {at}");
            }
        }
        for place in [[-20, -9, 90, 60], [1880, 1050, 90, 60], [5, 5, 0, 9], [3000, 9, 9, 9], [9, 2000, 9, 9]] {
            soft.tile(&mut under.clone(), ALL, place, 20, 0xb41b_1e34);
        }
    }

    /// The sky's own cells are those of its picture
    #[test]
    fn a_sky_is_blurred_as_its_picture() {
        for look in &LOOKS {
            let sky = Sky::new(look);
            let mut px = vec![0; WIDTH * HEIGHT];
            sky.fill(&mut px);
            for radius in [5, 20] {
                let (a, b) = (Soft::of_sky(&sky, radius), Soft::of_picture(&px, radius));
                let most = a.cells.as_flattened().iter().zip(b.cells.as_flattened()).map(|(a, b)| a.abs_diff(*b)).max();
                assert!(most < Some(64), "{} {radius} px: {most:?} of 256 for one step", look.name);
            }
        }
    }
}
