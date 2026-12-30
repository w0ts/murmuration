//! Where in the band something is: the averaged spectrum and the stretches that stand out of its floor.
use crate::num::{fft, C};

pub const BINS: usize = 512;
const OVER_FLOOR: f32 = 1.26; // 1 dB
const BRIDGE_MHZ: f64 = 0.7;
const LEAST_MHZ: f64 = 1.5;

/// A stretch of the band that is louder than the floor; MHz from the middle of what the radio takes in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub from: f64,
    pub to: f64,
    /// Its mean power over the floor's, dB
    pub over_db: f32,
}
impl Stretch {
    pub fn middle(&self) -> f64 {
        (self.from + self.to) / 2.0
    }
    pub fn width(&self) -> f64 {
        self.to - self.from
    }
}

/// The mean power of each bin, lowest frequency first
pub fn spectrum(x: &[C]) -> Vec<f32> {
    spectrum_of(x, BINS)
}

pub fn spectrum_of(x: &[C], bins: usize) -> Vec<f32> {
    let window: Vec<f32> = (0..bins).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / bins as f32).cos()).collect();
    let mut sum = vec![0.0; bins];
    let mut y = vec![C::default(); bins];
    for part in x.chunks_exact(bins) {
        y.iter_mut().zip(part).zip(&window).for_each(|((y, x), w)| *y = x.by(*w));
        fft(&mut y, false);
        let (right, left) = y.split_at(bins / 2);
        sum.iter_mut().zip(left.iter().chain(right)).for_each(|(s, y)| *s += y.power());
    }
    let n = (x.len() / bins).max(1) as f32;
    sum.iter().map(|s| s / n).collect()
}

/// The spectrum of the whole look, and of its pieces
pub struct Spectra {
    pub whole: Vec<f32>,
    pieces: Vec<Vec<f32>>,
}

pub fn spectra(x: &[C]) -> Spectra {
    let pieces: Vec<Vec<f32>> = x.chunks_exact(PIECE).map(spectrum).collect();
    let rest = x.chunks_exact(PIECE).remainder();
    let (parts, last) = ((x.len() / BINS).max(1) as f32, (rest.len() / BINS) as f32);
    let end = spectrum(rest);
    let per_piece = (PIECE / BINS) as f32;
    let whole = (0..BINS).map(|i| (pieces.iter().map(|p| p[i]).sum::<f32>() * per_piece + end[i] * last) / parts).collect();
    Spectra { whole, pieces }
}

/// What 4 bits a value add to every bin, of the mean of all: a twelfth of a step squared, at 2.5 steps rms
const ROUNDING: f32 = 1.0 / 75.0;

fn smooth(power: &[f32]) -> Vec<f32> {
    (0..power.len())
        .map(|i| {
            let near = &power[i.saturating_sub(2)..(i + 3).min(power.len())];
            near.iter().sum::<f32>() / near.len() as f32
        })
        .collect()
}

/// `known`: the noise a bin has with nothing on the air; else the quietest tenth of this spectrum
fn floor(power: &[f32], known: Option<f32>) -> f32 {
    let mut sorted = smooth(power);
    sorted.sort_by(f32::total_cmp);
    let mean = power.iter().sum::<f32>() / power.len() as f32;
    known.map_or(sorted[sorted.len() / 10], |k| k + mean * ROUNDING)
}

fn above(power: &[f32], limit: f32, floor: f32, rate_mhz: f64) -> Vec<Stretch> {
    let bin = rate_mhz / power.len() as f64;
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (i, _) in smooth(power).iter().enumerate().filter(|(_, p)| **p > limit) {
        match runs.last_mut() {
            Some(r) if (i - r.1) as f64 * bin <= BRIDGE_MHZ => r.1 = i + 1,
            _ => runs.push((i, i + 1)),
        }
    }
    runs.iter()
        .map(|r| Stretch {
            from: r.0 as f64 * bin - rate_mhz / 2.0,
            to: r.1 as f64 * bin - rate_mhz / 2.0,
            over_db: 10.0 * (power[r.0..r.1].iter().sum::<f32>() / (r.1 - r.0) as f32 / floor).log10(),
        })
        .filter(|s| s.width() >= LEAST_MHZ)
        .collect()
}

/// What is louder than the floor; and where a strong signal's skirts reach over to the next one, each of them alone
pub fn stretches(power: &[f32], rate_mhz: f64, known: Option<f32>) -> Vec<Stretch> {
    let floor = floor(power, known);
    if !(floor > 0.0) {
        return Vec::new();
    }
    let mut out = above(power, floor * OVER_FLOOR, floor, rate_mhz);
    for limit in [floor * 4.0, floor * 16.0] {
        for s in above(power, limit, floor, rate_mhz) {
            if !out.iter().any(|o| o.from <= s.middle() && s.middle() <= o.to && o.width() < 1.4 * s.width() + 1.0) {
                out.push(s);
            }
        }
    }
    out
}

const PIECE: usize = 16 * BINS; // about 0.27 ms
const BURST: f32 = 2.2;

/// What is loud only for a moment: per bin the loudest piece of the look
pub fn bursts(s: &Spectra, rate_mhz: f64, known: Option<f32>) -> Vec<Stretch> {
    let pieces: Vec<Vec<f32>> = s.pieces.iter().map(|p| smooth(p)).collect();
    if pieces.is_empty() {
        return Vec::new();
    }
    let floor = floor(&s.whole, known);
    let top: Vec<f32> = (0..BINS).map(|i| pieces.iter().map(|p| p[i]).fold(0.0, f32::max)).collect();
    if floor > 0.0 {
        above(&top, floor * BURST, floor, rate_mhz)
    } else {
        Vec::new()
    }
}
