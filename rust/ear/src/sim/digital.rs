//! Digital links. HDZero's, by the numbers in open_ofdm's documents; one with LTE's numbers in DJI's place, whose real signal we do not
//! know; and one of a build that nobody uses. fpvOS's bursts come from its own test generator (air/fpvos_air.c).
use super::Rng;
use crate::num::{fft, C};

pub struct Carriers {
    pub size: usize,
    pub copy: usize,
    pub used: usize,
    /// Carriers around the middle that stay empty
    pub hole: std::ops::RangeInclusive<i32>,
    /// Every so many carriers a fixed one, a third stronger
    pub pilots: i32,
}

pub fn symbol(c: &Carriers, rng: &mut Rng, no: usize, out: &mut Vec<C>) {
    let mut x = vec![C::default(); c.size];
    let half = c.used as i32 / 2;
    for k in (-half..=half).filter(|k| !c.hole.contains(k)) {
        let at = k.rem_euclid(c.size as i32) as usize;
        let level = |r: &mut Rng| r.sign() * if r.next() >> 63 == 0 { 1.0 } else { 2.0 };
        x[at] = if c.pilots > 0 && (k - 8 * (no as i32 % 4)).rem_euclid(c.pilots) == 4 {
            C::new(if k & 16 == 0 { 2.1 } else { -2.1 }, 0.0)
        } else {
            C::new(level(rng), level(rng))
        };
    }
    fft(&mut x, true);
    let k = 1.0 / (c.used as f32).sqrt() / 2.24;
    out.extend(x[c.size - c.copy..].iter().chain(&x).map(|v| v.by(k)));
}

/// HDZero: 27 (or 17) million samples a second, no pauses
pub fn hdzero(rng: &mut Rng, narrow: bool, us: f64) -> (Vec<C>, f64) {
    let rate = if narrow { 17.0 } else { 27.0 };
    let c = Carriers { size: 1024, copy: 32, used: 889, hole: -8..=3, pilots: 32 };
    let mut x = Vec::new();
    for no in 0..=(us * rate / 1056.0) as usize {
        symbol(&c, rng, no, &mut x);
    }
    (x, rate)
}

/// LTE's numbers: 15 kHz, 14 symbols a millisecond, `mhz` 10, 20 or 40 wide. It sends `on` of every `of` symbols.
pub fn lte_like(rng: &mut Rng, mhz: usize, on: usize, of: usize, us: f64) -> (Vec<C>, f64) {
    let m = mhz / 10;
    let c = Carriers { size: 1024 * m, copy: 72 * m, used: 600 * m, hole: 0..=0, pilots: 0 };
    let rate = 15.36 * m as f64;
    let mut x = Vec::new();
    let mut no = 0;
    while (x.len() as f64) < us * rate {
        let copy = if no % 7 == 0 { 80 * m } else { 72 * m };
        if no % of < on {
            symbol(&Carriers { copy, hole: 0..=0, ..c }, rng, no, &mut x);
        } else {
            x.resize(x.len() + c.size + copy, C::default());
        }
        no += 1;
    }
    (x, rate)
}

/// 20 kHz between the carriers: no kind that the listener knows
pub fn stranger(rng: &mut Rng, us: f64) -> (Vec<C>, f64) {
    let c = Carriers { size: 1024, copy: 64, used: 600, hole: 0..=0, pilots: 0 };
    let mut x = Vec::new();
    for no in 0..=(us * 20.48 / 1088.0) as usize {
        symbol(&c, rng, no, &mut x);
    }
    (x, 20.48)
}
