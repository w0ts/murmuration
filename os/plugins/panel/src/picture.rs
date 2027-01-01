//! The layers made into one smaller picture, on the goggles: a whole one would be too much for the way to the browser.

use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;

use crate::display::{Kind, Layer, Matrix, Screen};

/// Rows of the small picture that are made, compared and sent together.
/// Three rows of JPEG units.
pub const STRIP: usize = 48;

/// What the layers are read from.
pub trait Memory {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()>;
}

impl Memory for File {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        self.read_exact_at(into, at)
    }
}

/// Brightness, then blue and red at half the width and height (JPEG's kind).
#[derive(Clone, Default, PartialEq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub strips: Vec<Vec<u8>>,
}

/// What lies over the video. Each strip is a picture of its own, twice as high as a strip and always whole: above its colours, as
/// strong as they are opaque, below its opacity as brightness. Empty: all of it is clear.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Over {
    pub w: usize,
    pub h: usize,
    pub strips: Vec<Vec<u8>>,
}

/// Points of the small picture that are worked on together: the processor does them at once.
const BLOCK: usize = 16;
/// Rows of the panel read at once: few enough to stay in the processor's own memory.
const READ: usize = 8;

/// What is needed again for each picture.
#[derive(Default)]
pub struct Painter {
    light: Vec<u8>,
    colour: Vec<u8>,
    /// A strip: red, green, blue.
    rgb: [Vec<u8>; 3],
    /// The same strip's opacity. Empty: it is not needed.
    opacity: Vec<u8>,
}

/// Rows of the small picture: the first one and how many. All small sizes are even.
#[derive(Clone, Copy)]
struct Part {
    top: usize,
    rows: usize,
    w: usize,
    scale: usize,
}

impl Painter {
    pub fn paint(&mut self, memory: &File, screen: &Screen, scale: usize) -> io::Result<Picture> {
        self.opacity.clear();
        let (w, h) = small(screen, scale);
        let mut strips = Vec::with_capacity(h.div_ceil(STRIP));
        for top in (0..h).step_by(STRIP) {
            let end = h.min(top + STRIP);
            self.strip(memory, screen, scale, (top, end), end - top)?;
            strips.push(planar(&self.rgb, w));
        }
        Ok(Picture { w, h, strips })
    }

    /// Each point as it is, in RGB565, line by line. Both sides are even.
    pub fn whole(&mut self, memory: &impl Memory, screen: &Screen) -> io::Result<Vec<u16>> {
        self.opacity.clear();
        let mut all = Vec::with_capacity(screen.w * screen.h);
        for top in (0..screen.h).step_by(STRIP) {
            let end = screen.h.min(top + STRIP);
            self.strip(memory, screen, 1, (top, end), end - top)?;
            let [red, green, blue] = &self.rgb;
            all.extend(
                red.iter()
                    .zip(green)
                    .zip(blue)
                    .map(|((r, g), b)| short(*r, *g, *b)),
            );
        }
        Ok(all)
    }

    /// `screen`: without the video.
    pub fn over(&mut self, memory: &File, screen: &Screen, scale: usize) -> io::Result<Over> {
        let (w, h) = small(screen, scale);
        let mut strips = Vec::with_capacity(h.div_ceil(STRIP));
        for top in (0..h).step_by(STRIP) {
            self.opacity.clear();
            self.opacity.resize(w * STRIP, 0);
            let end = h.min(top + STRIP);
            self.strip(memory, screen, scale, (top, end), STRIP)?;
            let is_clear = self.opacity.iter().all(|a| *a == 0);
            strips.push(if is_clear { vec![] } else { self.stacked(w) });
        }
        Ok(Over { w, h, strips })
    }

    fn stacked(&self, w: usize) -> Vec<u8> {
        let colours = planar(&self.rgb, w);
        let (light, colour) = colours.split_at(w * STRIP);
        let (blue, red) = colour.split_at(colour.len() / 2);
        let none = vec![128; blue.len()];
        [light, &self.opacity, blue, &none, red, &none].concat()
    }

    /// `rows`: how many it gets. The last ones may stay black.
    fn strip(
        &mut self,
        memory: &impl Memory,
        screen: &Screen,
        scale: usize,
        (top, end): (usize, usize),
        rows: usize,
    ) -> io::Result<()> {
        let (w, _) = small(screen, scale);
        for c in &mut self.rgb {
            c.clear();
            c.resize(w * rows, 0);
        }
        for layer in &screen.layers {
            for at in (top..end).step_by(READ / scale) {
                let part = Part {
                    top: at,
                    rows: (READ / scale).min(end - at),
                    w,
                    scale,
                };
                self.layer(memory, layer, &screen.matrix, part, at - top)?;
            }
        }
        Ok(())
    }

    /// `row`: where the part begins in the strip.
    fn layer(
        &mut self,
        memory: &impl Memory,
        l: &Layer,
        m: &Matrix,
        part: Part,
        row: usize,
    ) -> io::Result<()> {
        // the rows of the panel that both have
        let from = l.place.1.max(part.top * part.scale);
        let to = (l.place.1 + l.size.1).min((part.top + part.rows) * part.scale);
        if from >= to {
            return Ok(());
        }
        // whole pairs, for the colour
        let first = (from - l.place.1 + l.crop.1) & !1;
        let last = (to - l.place.1 + l.crop.1).next_multiple_of(2);
        let last = last.min(l.crop.1 + l.size.1);
        let read = |into: &mut Vec<u8>, at: u64, rows: usize| {
            into.resize(rows * l.stride, 0);
            memory.read(into, l.at + at)
        };
        read(&mut self.light, (first * l.stride) as u64, last - first)?;
        if l.kind == Kind::Video {
            let at = l.colour + (first / 2 * l.stride) as u64;
            read(&mut self.colour, at, (last - first).div_ceil(2))?;
        }
        let (columns, start) = columns(part.w, l, part.scale);
        for y in 0..part.rows {
            let above = (part.top + y) * part.scale;
            if above < from || above + part.scale > to {
                continue;
            }
            let own = above - l.place.1 + l.crop.1 - first;
            let out = ((row + y) * part.w + columns.start)..((row + y) * part.w + columns.end);
            let opacity = self.opacity.get_mut(out.clone());
            let out = self.rgb.each_mut().map(|c| &mut c[out.clone()]);
            let light = &self.light[own * l.stride..];
            // the next row, or the same again
            let next = &light[(part.scale - 1) * l.stride..];
            if l.kind == Kind::Video {
                let colour = &self.colour[own / 2 * l.stride..];
                video(out, [light, next], colour, start, l.alpha, m, part.scale);
            } else {
                let rows = [&light[start * 4..], &next[start * 4..]];
                if let Some(opacity) = opacity {
                    covered(opacity, rows, l.alpha, part.scale);
                }
                match part.scale {
                    1 => points::<4>(out, rows, l.alpha),
                    _ => points::<8>(out, rows, l.alpha),
                }
            }
        }
        Ok(())
    }
}

/// Of the small picture. Even, for the colour.
fn small(screen: &Screen, scale: usize) -> (usize, usize) {
    ((screen.w / scale) & !1, (screen.h / scale) & !1)
}

/// The small picture's columns that the layer has, and where the first one is in the layer.
fn columns(w: usize, l: &Layer, scale: usize) -> (std::ops::Range<usize>, usize) {
    let from = l.place.0.div_ceil(scale).min(w);
    let to = ((l.place.0 + l.size.0) / scale).min(w);
    (
        from..to.max(from),
        (from * scale + l.crop.0).saturating_sub(l.place.0),
    )
}

/// RGB565, to the nearest.
fn short(r: u8, g: u8, b: u8) -> u16 {
    let to = |v: u8, most: u16| (u16::from(v) * most + 127) / 255;
    to(r, 31) << 11 | to(g, 63) << 5 | to(b, 31)
}

fn clamp(v: i32) -> u8 {
    v.clamp(0, 255) as u8
}

fn mix(under: u8, over: u8, alpha: u32) -> u8 {
    ((u32::from(over) * alpha + u32::from(under) * (255 - alpha) + 127) / 255) as u8
}

/// `rows`: the brightness, `colour`: both from the start of their row; `start`: the first point in them.
fn video(
    out: [&mut [u8]; 3],
    rows: [&[u8]; 2],
    colour: &[u8],
    start: usize,
    alpha: Option<u8>,
    matrix: &Matrix,
    scale: usize,
) {
    let alpha = u32::from(alpha.unwrap_or(255));
    let Matrix { m, off } = matrix;
    let [red, green, blue] = out;
    let blocks = red
        .chunks_mut(BLOCK)
        .zip(green.chunks_mut(BLOCK))
        .zip(blue.chunks_mut(BLOCK));
    for (i, ((red, green), blue)) in blocks.enumerate() {
        let (mut y, mut u, mut v) = ([0i32; BLOCK], [0i32; BLOCK], [0i32; BLOCK]);
        let (from, count) = (start + i * BLOCK * scale, red.len());
        if scale == 2 && start.is_multiple_of(2) && count == BLOCK {
            // the usual way, at once
            let part = |of: &[u8]| -> [u8; BLOCK * 2] { std::array::from_fn(|i| of[i]) };
            let (a, b) = (
                part(&rows[0][from..][..BLOCK * 2]),
                part(&rows[1][from..][..BLOCK * 2]),
            );
            let c = part(&colour[from..][..BLOCK * 2]);
            for x in 0..BLOCK {
                let sum = |r: &[u8; BLOCK * 2]| u16::from(r[x * 2]) + u16::from(r[x * 2 + 1]);
                y[x] = i32::from((sum(&a) + sum(&b) + 2) / 4) - off.0;
                u[x] = i32::from(c[x * 2]) - off.1;
                v[x] = i32::from(c[x * 2 + 1]) - off.1;
            }
        } else {
            for x in 0..count {
                let at = from + x * scale;
                let sum = |r: &[u8]| i32::from(r[at]) + i32::from(r[at + scale - 1]);
                y[x] = (sum(rows[0]) + sum(rows[1]) + 2) / 4 - off.0;
                u[x] = i32::from(colour[at & !1]) - off.1;
                v[x] = i32::from(colour[(at & !1) + 1]) - off.1;
            }
        }
        for (out, m) in [red, green, blue].into_iter().zip(m.as_chunks::<3>().0) {
            let new: [u8; BLOCK] = std::array::from_fn(|x| {
                clamp((m[0] * y[x] + m[1] * u[x] + m[2] * v[x] + 512) >> 10)
            });
            if alpha == 255 {
                out.copy_from_slice(&new[..count]);
            } else {
                for (out, new) in out.iter_mut().zip(new) {
                    *out = mix(*out, new, alpha);
                }
            }
        }
    }
}

/// Four bytes a point: blue, green, red, opacity. `LONG`: the bytes of a row that become one point, 4 or 8.
fn points<const LONG: usize>(out: [&mut [u8]; 3], rows: [&[u8]; 2], alpha: Option<u8>) {
    let [red, green, blue] = out;
    let blocks = red
        .chunks_mut(BLOCK)
        .zip(green.chunks_mut(BLOCK))
        .zip(blue.chunks_mut(BLOCK));
    let whole = rows.map(|r| r.chunks(BLOCK * LONG));
    let [first, next] = whole;
    for (((red, green), blue), (a, b)) in blocks.zip(first.zip(next)) {
        let long = red.len() * LONG;
        let (a, b) = (&a[..long], &b[..long]);
        let out = [blue, green, red];
        // most of a menu is all clear or all solid
        let (some, all) = match alpha {
            Some(alpha) => (alpha, alpha),
            None => opacity(a, b),
        };
        match (some, all) {
            (0, _) => {}
            (_, 255) => solid::<LONG>(out, a, b),
            _ => mixed::<LONG>(out, a, b, alpha),
        }
    }
}

/// How opaque it is with this layer over the others. As [`points`], which mixes the colours in the same way.
fn covered(out: &mut [u8], rows: [&[u8]; 2], alpha: Option<u8>, scale: usize) {
    const WHOLE: u32 = 4 * 255;
    let long = scale * 4;
    let points = rows[0].chunks_exact(long).zip(rows[1].chunks_exact(long));
    for (out, (a, b)) in out.iter_mut().zip(points) {
        let four = [a[3], a[long - 1], b[3], b[long - 1]];
        let sum: u32 = four.iter().map(|p| u32::from(alpha.unwrap_or(*p))).sum();
        let under = u32::from(*out) * (WHOLE - sum);
        *out = ((sum * 255 + under + WHOLE / 2) / WHOLE) as u8;
    }
}

/// All opacities or-ed, and and-ed.
fn opacity(a: &[u8], b: &[u8]) -> (u8, u8) {
    let (mut some, mut all) = (0u32, u32::MAX);
    for p in a.as_chunks::<4>().0.iter().chain(b.as_chunks::<4>().0) {
        let p = u32::from_le_bytes(*p);
        some |= p;
        all &= p;
    }
    ((some >> 24) as u8, (all >> 24) as u8)
}

/// Blue and red are added in one number, with room between them: so the processor does many points at once.
fn solid<const LONG: usize>(out: [&mut [u8]; 3], a: &[u8], b: &[u8]) {
    const APART: u32 = 0x00ff_00ff;
    let number = |p: &[u8]| u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
    let (mut outer, mut green) = ([0u32; BLOCK], [0u32; BLOCK]);
    let rows = a.as_chunks::<LONG>().0.iter().zip(b.as_chunks::<LONG>().0);
    for ((a, b), (outer, green)) in rows.zip(outer.iter_mut().zip(&mut green)) {
        let four = [&a[..4], &a[LONG - 4..], &b[..4], &b[LONG - 4..]].map(number);
        *outer = four.iter().map(|p| p & APART).sum();
        *green = four.iter().map(|p| (p >> 8) & 255).sum();
    }
    let [blue, middle, red] = out;
    for (out, sum) in blue.iter_mut().zip(&outer) {
        *out = (((sum & 0xffff) + 2) >> 2) as u8;
    }
    for (out, sum) in middle.iter_mut().zip(&green) {
        *out = ((sum + 2) >> 2) as u8;
    }
    for (out, sum) in red.iter_mut().zip(&outer) {
        *out = (((sum >> 16) + 2) >> 2) as u8;
    }
}

fn mixed<const LONG: usize>(out: [&mut [u8]; 3], a: &[u8], b: &[u8], alpha: Option<u8>) {
    const WHOLE: u32 = 4 * 255;
    let last = LONG - 4;
    let rows = a.as_chunks::<LONG>().0.iter().zip(b.as_chunks::<LONG>().0);
    let [blue, green, red] = out;
    for (i, (a, b)) in rows.enumerate() {
        let four = [&a[..4], &a[last..], &b[..4], &b[last..]];
        let over = four.map(|p| alpha.map_or(u32::from(p[3]), u32::from));
        let opacity: u32 = over.iter().sum();
        for (c, out) in [&mut *blue, &mut *green, &mut *red].into_iter().enumerate() {
            let sum: u32 = four
                .iter()
                .zip(over)
                .map(|(p, o)| u32::from(p[c]) * o)
                .sum();
            let under = u32::from(out[i]) * (WHOLE - opacity);
            out[i] = ((sum + under + WHOLE / 2) / WHOLE) as u8;
        }
    }
}

fn planar([red, green, blue]: &[Vec<u8>; 3], w: usize) -> Vec<u8> {
    let long = red.len();
    let mut out = vec![0; long * 3 / 2];
    let (light, colour) = out.split_at_mut(long);
    for (((out, r), g), b) in light.iter_mut().zip(red).zip(green).zip(blue) {
        let sum = 77 * u16::from(*r) + 150 * u16::from(*g) + 29 * u16::from(*b);
        *out = ((sum + 128) >> 8) as u8;
    }
    let sums = [red, green, blue].map(|c| fours(c, w));
    let (u, v) = colour.split_at_mut(long / 4);
    for (out, m) in [(u, [-43, -85, 128]), (v, [128, -107, -21])] {
        for (((out, r), g), b) in out.iter_mut().zip(&sums[0]).zip(&sums[1]).zip(&sums[2]) {
            let sum = m[0] * i32::from(*r) + m[1] * i32::from(*g) + m[2] * i32::from(*b);
            *out = clamp(((sum + 512) >> 10) + 128);
        }
    }
    out
}

/// Each two by two points added up.
fn fours(of: &[u8], w: usize) -> Vec<i16> {
    let mut out = vec![0; of.len() / 4];
    for (out, two) in out.chunks_exact_mut(w / 2).zip(of.chunks_exact(w * 2)) {
        let (a, b) = two.split_at(w);
        let pairs = a.as_chunks::<2>().0.iter().zip(b.as_chunks::<2>().0);
        for (out, (a, b)) in out.iter_mut().zip(pairs) {
            *out = i16::from(a[0]) + i16::from(a[1]) + i16::from(b[0]) + i16::from(b[1]);
        }
    }
    out
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
