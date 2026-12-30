//! Wi-Fi packets of 20 MHz, by the standard: the short pattern, the long pattern, then symbols of 3.2 + 0.8 us. What they carry is random.
use super::Rng;
use crate::num::{fft, C};

pub const RATE: f64 = 20.0;
const LONG: [i8; 53] = [
    1, 1, -1, -1, 1, 1, -1, 1, -1, 1, 1, 1, 1, 1, 1, -1, -1, 1, 1, -1, 1, -1, 1, 1, 1, 1, 0, 1, -1, -1, 1, 1, -1, 1, -1, 1, -1, -1, -1, -1, -1, 1, 1, -1, -1,
    1, -1, 1, -1, 1, 1, 1, 1,
];

fn time(put: impl Fn(i32) -> C) -> Vec<C> {
    let mut x = vec![C::default(); 64];
    for k in -28i32..=28 {
        x[k.rem_euclid(64) as usize] = put(k);
    }
    fft(&mut x, true);
    x.iter().map(|v| v.by(1.0 / 52f32.sqrt())).collect()
}

fn packet(rng: &mut Rng, us: f64, out: &mut Vec<C>) {
    const PLUS: [i32; 7] = [-24, -16, -4, 12, 16, 20, 24];
    const MINUS: [i32; 5] = [-20, -12, -8, 4, 8];
    let short = time(|k| {
        if PLUS.contains(&k) {
            C::new(1.47, 1.47)
        } else if MINUS.contains(&k) {
            C::new(-1.47, -1.47)
        } else {
            C::default()
        }
    });
    let long = time(|k| if k.abs() <= 26 { C::new(f32::from(LONG[(k + 26) as usize]), 0.0) } else { C::default() });
    out.extend(short.iter().cycle().take(160));
    out.extend(long[32..].iter().chain(&long).chain(&long));
    for _ in 0..((us - 16.0) / 4.0).max(1.0) as usize {
        let mut bits = [C::default(); 57];
        bits.iter_mut().for_each(|b| *b = C::new(rng.sign(), rng.sign()).by(0.707));
        let s = time(|k| if k == 0 { C::default() } else { bits[(k + 28) as usize] });
        out.extend(s[48..].iter().chain(&s));
    }
}
fn pause(us: f64, out: &mut Vec<C>) {
    out.resize(out.len() + (us * RATE) as usize, C::default());
}

/// Video sent the way of wfb-ng: a picture's packets of 1 ms or so, 60 pictures a second, nobody confirms them
pub fn video(rng: &mut Rng, us: f64) -> (Vec<C>, f64) {
    let mut x = Vec::new();
    while (x.len() as f64) < us * RATE {
        let begin = x.len();
        for _ in 0..9 {
            let long = 850.0 + 100.0 * rng.unit();
            packet(rng, long, &mut x);
            let gap = 40.0 + 80.0 * rng.unit();
            pause(gap, &mut x);
        }
        let used = (x.len() - begin) as f64 / RATE;
        pause((16_667.0 - used).max(0.0), &mut x);
    }
    (x, RATE)
}

/// A network in use: packets of all lengths, each confirmed 16 us later
pub fn network(rng: &mut Rng, us: f64) -> (Vec<C>, f64) {
    let mut x = Vec::new();
    while (x.len() as f64) < us * RATE {
        let long = 100.0 + 1400.0 * rng.unit() * rng.unit();
        packet(rng, long, &mut x);
        pause(16.0, &mut x);
        packet(rng, 32.0, &mut x);
        let gap = 40.0 + 900.0 * rng.unit() * rng.unit();
        pause(gap, &mut x);
    }
    (x, RATE)
}

/// A network with nobody on it: a beacon every 102.4 ms
pub fn beacons(rng: &mut Rng, us: f64) -> (Vec<C>, f64) {
    let mut x = Vec::new();
    while (x.len() as f64) < us * RATE {
        packet(rng, 400.0, &mut x);
        pause(102_000.0, &mut x);
    }
    (x, RATE)
}
