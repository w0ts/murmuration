//! How loud each part of the band was in a round, put together from its takes. A signal can be wider than one take, so where its
//! middle is can only be told from here: where a stretch of its width stands out most from what is right beside it.
use crate::num::C;
use crate::round::RATE;
use crate::spectrum::{spectrum, BINS};

const PER_MHZ: f64 = 4.0;
/// The radio's filter lets this much through evenly, MHz to each side
const EVEN: f64 = 9.0;
const BESIDE_MHZ: f64 = 3.0;
const STEP_MHZ: f64 = 0.5;

/// Every quarter of a MHz, dB; NaN: not listened to
#[derive(Default)]
pub struct Profile {
    from: f64,
    db: Vec<f32>,
}

impl Profile {
    pub fn new(from: f64, to: f64) -> Self {
        Self { from, db: vec![f32::NAN; ((to - from) * PER_MHZ).ceil().max(0.0) as usize] }
    }

    /// `gain`: what the radio amplified it with, dB. The louder antenna counts, and the louder take where two overlap
    pub fn add(&mut self, x: &[C], mhz: f64, gain: f32) {
        let power = spectrum(x);
        let mut sums = vec![(0.0f32, 0u32); self.db.len()];
        for (i, p) in power.iter().enumerate() {
            let offset = (i as f64 / BINS as f64 - 0.5) * RATE;
            let at = ((mhz + offset - self.from) * PER_MHZ).floor();
            if offset.abs() < EVEN && at >= 0.0 {
                if let Some(s) = sums.get_mut(at as usize) {
                    *s = (s.0 + p, s.1 + 1);
                }
            }
        }
        for (db, (sum, n)) in self.db.iter_mut().zip(sums).filter(|(_, s)| s.1 > 0) {
            // f32::max: of a NaN and a number it is the number
            *db = db.max(10.0 * (sum / n as f32).max(1e-6).log10() - gain);
        }
    }

    fn mean(&self, from: f64, to: f64) -> Option<f32> {
        let at = |mhz: f64| (((mhz - self.from) * PER_MHZ).round().max(0.0) as usize).min(self.db.len());
        let known: Vec<f32> = self.db.get(at(from)..at(to))?.iter().copied().filter(|v| !v.is_nan()).collect();
        (!known.is_empty()).then(|| known.iter().sum::<f32>() / known.len() as f32)
    }

    /// dB that a stretch of this width around `mhz` is louder than what is beside it. None: too little of it was listened to
    fn stands_out(&self, mhz: f64, width: f64) -> Option<f32> {
        let (left, right) = (mhz - width / 2.0, mhz + width / 2.0);
        // both sides, or an edge of the band would count for an edge of the signal
        let beside = (self.mean(left - BESIDE_MHZ, left)? + self.mean(right, right + BESIDE_MHZ)?) / 2.0;
        Some(self.mean(left, right)? - beside)
    }

    /// The middle and the width of a signal that is about there and has one of these widths
    pub fn middle(&self, near: f64, widths: &[f64]) -> Option<(f64, f64)> {
        let places = |w: &f64| {
            let (w, reach) = (*w, (RATE + w) / 2.0); // a take hears it as soon as its edge is in it
            (0..=(2.0 * reach / STEP_MHZ) as i32).map(move |k| (near - reach + f64::from(k) * STEP_MHZ, w))
        };
        let all = widths.iter().flat_map(places).filter_map(|(at, w)| Some((at, w, self.stands_out(at, w)?)));
        all.max_by(|a, b| a.2.total_cmp(&b.2)).map(|(at, w, _)| (at, w))
    }
}
