//! From transmitters to what the radio gives: moved to their place in the band, cut to what it takes in, noise, its few bits.
use super::Rng;
use crate::num::{band, C};

/// The radio's own, and twice that to build the band from
pub const RATE: f64 = crate::round::RATE;
pub const FINE: f64 = 2.0 * RATE;

/// Another rate, by a windowed sinc
pub fn at_rate(x: &[C], from: f64, to: f64) -> Vec<C> {
    const HALF: i64 = 12;
    const PARTS: usize = 256;
    let cut = (to / from).min(1.0);
    let table: Vec<Vec<f32>> = (0..=PARTS)
        .map(|p| {
            (1 - HALF..=HALF)
                .map(|k| {
                    let t = k as f64 - p as f64 / PARTS as f64;
                    let a = std::f64::consts::PI * cut * t;
                    let sinc = if a.abs() < 1e-9 { 1.0 } else { a.sin() / a };
                    (cut * sinc * (0.5 + 0.5 * (std::f64::consts::PI * t / (HALF + 1) as f64).cos())) as f32
                })
                .collect()
        })
        .collect();
    let n = (x.len() as f64 * to / from) as usize;
    (0..n)
        .map(|i| {
            let at = i as f64 * from / to;
            let c = at as i64;
            let row = &table[((at - c as f64) * PARTS as f64).round() as usize];
            row.iter().enumerate().fold(C::default(), |s, (k, w)| match x.get((c + 1 - HALF + k as i64) as usize) {
                Some(v) if c + 1 - HALF + k as i64 >= 0 => s + v.by(*w),
                _ => s,
            })
        })
        .collect()
}

/// A transmitter on the air: its samples at `FINE` with power 1 while it sends, and the width it fills
pub struct Signal {
    pub name: String,
    pub x: Vec<C>,
    pub width: f64,
}
impl Signal {
    pub fn new(name: &str, x: &[C], rate: f64, width: f64) -> Signal {
        let mut y = at_rate(x, rate, FINE);
        // the power while it is on: over the pieces that are louder than a tenth of the loudest
        let pieces: Vec<f32> = y.chunks(256).map(|c| c.iter().map(|v| v.power()).sum::<f32>() / c.len() as f32).collect();
        let top = pieces.iter().copied().fold(0.0, f32::max);
        let on: Vec<f32> = pieces.iter().copied().filter(|p| *p > top / 10.0).collect();
        let k = (on.len() as f32 / on.iter().sum::<f32>()).sqrt();
        y.iter_mut().for_each(|v| *v = v.by(k));
        Signal { name: name.to_owned(), x: y, width }
    }
}

/// `snr_db`: its power over the noise in its own width, while it sends
pub struct Placed<'a> {
    pub signal: &'a Signal,
    pub offset: f64,
    pub snr_db: f64,
}

/// `ms` of the radio's samples, 4 + 4 bits each when `few`, as DJI's hook and ours send them at this rate
pub fn radio(placed: &[Placed], ms: f64, rng: &mut Rng, few: bool) -> Vec<C> {
    let n = (ms * 1000.0 * RATE) as usize;
    let more = 2 * n + 256;
    let mut fine = vec![C::default(); more];
    for p in placed {
        let k = (10f64.powf(p.snr_db / 10.0) * p.signal.width / RATE).sqrt() as f32;
        let from = (rng.unit() * (p.signal.x.len().saturating_sub(more)) as f64) as usize;
        let first = rng.unit();
        let ppm = 1.0 + (rng.unit() - 0.5) * 60e-6; // both crystals, on the carrier alone
                                                    // one reflection, up to 200 ns late and 3 to 20 dB weaker
        let late = (rng.unit() * 0.2 * FINE) as usize;
        let echo = C::turn((rng.unit() * std::f64::consts::TAU) as f32).by(10f32.powf(-(3.0 + 17.0 * rng.unit() as f32) / 20.0));
        let part = &p.signal.x[from..];
        for (i, to) in fine.iter_mut().enumerate().take(part.len()) {
            let v = if i >= late { part[i] + part[i - late] * echo } else { part[i] };
            let turn = (first + (p.offset * ppm + 5_800.0 * (ppm - 1.0)) / FINE * i as f64).fract();
            *to = *to + v * C::turn((turn * std::f64::consts::TAU) as f32).by(k);
        }
    }
    let mut x = band(&fine, 0.0, 0.235, 2);
    x.truncate(n);
    x.iter_mut().for_each(|v| *v = *v + rng.noise() + C::new(0.2, -0.1));
    if few {
        coarse(&x)
    } else {
        x
    }
}

/// The gain puts the mean at about a quarter of full scale; then 4 bits each
fn coarse(x: &[C]) -> Vec<C> {
    let rms = (x.iter().map(|v| v.power()).sum::<f32>() / x.len() as f32 / 2.0).sqrt();
    let k = 2.5 / rms;
    let q = |v: f32| ((v * k).floor().clamp(-8.0, 7.0) + 0.5) / k;
    x.iter().map(|v| C::new(q(v.re), q(v.im))).collect()
}

/// What an empty band gives through the same radio
pub fn quiet(rng: &mut Rng) -> crate::listen::Quiet {
    let x = radio(&[], 12.0, rng, false);
    let s = crate::spectrum::spectrum(&x);
    let mut inner = s[60..s.len() - 60].to_vec();
    inner.sort_by(f32::total_cmp);
    crate::listen::Quiet { bin: inner[inner.len() / 2], sample: x.iter().map(|v| v.power()).sum::<f32>() / x.len() as f32 }
}
