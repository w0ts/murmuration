//! Analog video by its line sync: the frequency is lowest for 4.7 us once a line. The lines are laid upon each other at the length a line
//! has in PAL and in NTSC; a dip as wide as the pulse grows out of the noise long before a picture could be seen.
use crate::num::{alike, C};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Norm {
    Pal,
    Ntsc,
}
#[derive(Clone, Copy, Debug)]
pub struct Sync {
    pub norm: Norm,
    pub score: f32,
    /// How much of the frequency's movement repeats from line to line, 0 to 1
    pub share: f32,
}

const LINE_US: [(Norm, f64); 2] = [(Norm::Pal, 64.0), (Norm::Ntsc, 63.555_56)];
const PLACES: usize = 64;
const PULSE: usize = 4;

/// `x`: the signal in the middle, some 8 to 20 MHz wide
pub fn sync(x: &[C], rate_mhz: f64) -> Option<Sync> {
    let every = rate_mhz.round() as usize; // about 1 us
    let slow: Vec<f32> = (0..x.len().saturating_sub(1) / every)
        .map(|k| (k * every, (k + 1) * every))
        .map(|(from, to)| alike(&x[from + 1..=to], &x[from..to]))
        .map(|s| s.im.atan2(s.re))
        .collect();
    let step = every as f64 / rate_mhz;
    LINE_US
        .iter()
        .filter_map(|(norm, line)| at(&slow, step, *line).map(|(score, share)| Sync { norm: *norm, score, share }))
        .max_by(|a, b| a.score.total_cmp(&b.score))
}

fn at(slow: &[f32], step: f64, line: f64) -> Option<(f32, f32)> {
    let mut sum = [0.0f32; PLACES];
    let mut squares = 0.0f32;
    let mut count = [0u32; PLACES];
    for (i, v) in slow.iter().enumerate() {
        let k = ((i as f64 * step / line).fract() * PLACES as f64) as usize % PLACES;
        sum[k] += v;
        squares += v * v;
        count[k] += 1;
    }
    if count.iter().any(|c| *c < 4) {
        return None;
    }
    let mean: Vec<f32> = sum.iter().zip(&count).map(|(s, c)| s / *c as f32).collect();
    let all = mean.iter().sum::<f32>() / PLACES as f32;
    let total = squares / slow.len() as f32 - all * all;
    let between = mean.iter().map(|m| (m - all) * (m - all)).sum::<f32>() / PLACES as f32;
    let within = (total - between).max(1e-9);
    let pulse = |k: usize| (0..PULSE).map(|i| mean[(k + i) % PLACES]).sum::<f32>() / PULSE as f32;
    let low = (0..PLACES).min_by(|a, b| pulse(*a).total_cmp(&pulse(*b)))?;
    // the pulse has to be lower than what is right beside it, not only than the picture's mean
    let beside = [pulse((low + PULSE + 1) % PLACES), pulse((low + PLACES - PULSE - 1) % PLACES)];
    let depth = beside[0].min(beside[1]) - pulse(low);
    let error = within / (slow.len() as f32 / PLACES as f32) / PULSE as f32 * 2.0;
    let z = if depth > 0.0 { depth * depth / error } else { 0.0 };
    Some(((z - (PLACES as f32).ln()).max(0.0), (between / total).clamp(0.0, 1.0)))
}
