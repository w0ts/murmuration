//! One whole picture of the video's layer: for a photo with the front cameras.
//!
//! The display's user goes on meanwhile and writes over its pictures in turn. So the rows are copied as they are, which is fast, with a
//! look at the picture's number after each few, and only then made into colours.

use std::io;
use std::time::{Duration, Instant};

use crate::display::{shape, Kind, Layer, Screen, VIDEO};
use crate::picture::Memory;
use crate::{Panel, Plane};

/// While it is copied, so many newer pictures may have come: one is in the making, one on the panel, and this one is the next to be written
/// over. Not proven for DJI's camera view, so a copy without a newer one is better.
const NEWER: u64 = 1;
const TRIES: usize = 4;
/// So many rows are copied between two looks.
const ROWS: usize = 90;

/// 16:9, RGB565, line by line. What the layer does not fill is black.
#[derive(Clone, Debug, PartialEq)]
pub struct Still {
    pub w: usize,
    pub h: usize,
    pub pixels: Vec<u16>,
    /// How long the copy took, which try it was, and how many newer pictures came meanwhile: for the log.
    pub took: Duration,
    /// All tries together.
    pub all: Duration,
    pub tries: usize,
    pub newer: u64,
}

/// The layer's rows, brightness and colours, each with its place.
struct Rows([(u64, Vec<u8>); 2]);

struct Copied {
    screen: Screen,
    rows: Rows,
    took: Duration,
}

impl Memory for Rows {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        for (from, rows) in &self.0 {
            let start = at.checked_sub(*from).and_then(|n| usize::try_from(n).ok());
            let end = start.and_then(|n| n.checked_add(into.len()));
            if let Some(found) = start.zip(end).and_then(|(a, b)| rows.get(a..b)) {
                into.copy_from_slice(found);
                return Ok(());
            }
        }
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

impl Panel {
    /// `Err`: there is no video, or it changed each time.
    pub fn still(&mut self) -> io::Result<Still> {
        let begin = Instant::now();
        let (one, newer, tries) = best(|| self.copy())?;
        let all = begin.elapsed();
        Ok(Still {
            w: one.screen.w,
            h: one.screen.h,
            pixels: self.painter.whole(&one.rows, &one.screen)?,
            took: one.took,
            all,
            tries,
            newer,
        })
    }

    fn copy(&mut self) -> io::Result<Option<(Copied, u64)>> {
        // never what was read before: the layer may have had another program's picture then
        self.registers_at = None;
        let before = self.planes(Some(VIDEO))?;
        let none = || io::Error::other("no video layer");
        let shown = self.layers(Some(VIDEO))?.ok_or_else(none)?;
        let [layer] = &shown.layers[..] else {
            return Err(none());
        };
        if layer.kind != Kind::Video {
            return Err(none());
        }
        let begin = Instant::now();
        let look = || Ok(newer(&before, &self.planes(Some(VIDEO))?));
        let Some((rows, newer)) = copy_rows(&self.memory, layer, look)? else {
            return Ok(None);
        };
        let took = begin.elapsed();
        let screen = wide(layer, &shown);
        Ok(Some((Copied { screen, rows, took }, newer)))
    }
}

/// The first one that nothing came after; else the one with the fewest. With the number of tries.
fn best<T>(mut once: impl FnMut() -> io::Result<Option<(T, u64)>>) -> io::Result<(T, u64, usize)> {
    let mut why = io::Error::other("the video's layer changed");
    let mut kept: Option<(T, u64, usize)> = None;
    for n in 1..=TRIES {
        match once() {
            Ok(Some((one, 0))) => return Ok((one, 0, n)),
            Ok(Some((one, newer))) => {
                if kept.as_ref().is_none_or(|(_, least, _)| newer < *least) {
                    kept = Some((one, newer, n));
                }
            }
            Ok(None) => {}
            Err(e) => why = e,
        }
    }
    kept.ok_or(why)
}

/// `newer`: how many pictures came since. `None`: too many, or it is another layer now. Then the rest is not read.
fn copy_rows(
    memory: &impl Memory,
    l: &Layer,
    mut newer: impl FnMut() -> io::Result<Option<u64>>,
) -> io::Result<Option<(Rows, u64)>> {
    // whole pairs, for the colour
    let first = l.crop.1 & !1;
    let rows = l.crop.1 + l.size.1 - first;
    let mut last = 0;
    let mut part = |from: usize, rows: usize| -> io::Result<Option<(u64, Vec<u8>)>> {
        let from = l.at + from as u64;
        let (mut all, mut at) = (vec![0; rows * l.stride], from);
        for piece in all.chunks_mut(ROWS * l.stride) {
            memory.read(piece, at)?;
            at += piece.len() as u64;
            match newer()? {
                Some(n) if n <= NEWER => last = n,
                _ => return Ok(None),
            }
        }
        Ok(Some((from, all)))
    };
    let Some(light) = part(first * l.stride, rows)? else {
        return Ok(None);
    };
    let colour = usize::try_from(l.colour).map_err(io::Error::other)?;
    let Some(colour) = part(colour + first / 2 * l.stride, rows.div_ceil(2))? else {
        return Ok(None);
    };
    Ok(Some((Rows([light, colour]), last)))
}

/// How many pictures were handed over since, by their numbers. A display without them: none, as long as the same one is on the panel.
/// `None`: nobody can tell, or it is another layer.
fn newer(before: &[Plane], after: &[Plane]) -> Option<u64> {
    let ([a], [b]) = (before, after) else {
        return None;
    };
    if shape(before) != shape(after) {
        return None;
    }
    match (a.count, b.count) {
        (Some(a), Some(b)) => b.checked_sub(a),
        _ => (a.at == b.at).then_some(0),
    }
}

/// The layer alone, in the middle of the smallest 16:9 that has all of it, wherever it is on the panel.
fn wide(layer: &Layer, of: &Screen) -> Screen {
    let (w, h) = layer.size;
    // in steps of 16 by 9, and those even: the colour goes in pairs
    let steps = w.div_ceil(32).max(h.div_ceil(18));
    let (w, h) = (steps * 32, steps * 18);
    Screen {
        w,
        h,
        layers: vec![Layer {
            place: ((w - layer.size.0) / 2, (h - layer.size.1) / 2),
            ..layer.clone()
        }],
        matrix: of.matrix,
    }
}

#[cfg(test)]
#[path = "still_tests.rs"]
mod tests;
