//! Complex numbers, a transform, a filter: just what the listener needs.
use std::f32::consts::PI;
use std::ops::{Add, Mul, Sub};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct C {
    pub re: f32,
    pub im: f32,
}
impl C {
    pub const fn new(re: f32, im: f32) -> C {
        C { re, im }
    }
    pub fn turn(a: f32) -> C {
        C::new(a.cos(), a.sin())
    }
    pub fn conj(self) -> C {
        C::new(self.re, -self.im)
    }
    pub fn power(self) -> f32 {
        self.re * self.re + self.im * self.im
    }
    pub fn by(self, k: f32) -> C {
        C::new(self.re * k, self.im * k)
    }
}
impl Add for C {
    type Output = C;
    fn add(self, o: C) -> C {
        C::new(self.re + o.re, self.im + o.im)
    }
}
impl Sub for C {
    type Output = C;
    fn sub(self, o: C) -> C {
        C::new(self.re - o.re, self.im - o.im)
    }
}
impl Mul for C {
    type Output = C;
    fn mul(self, o: C) -> C {
        C::new(self.re * o.re - self.im * o.im, self.re * o.im + self.im * o.re)
    }
}

/// So many sums side by side: the compiler makes vector instructions of them
const LANES: usize = 8;

/// The sum of a[i] conj(b[i])
pub fn alike(a: &[C], b: &[C]) -> C {
    let (mut re, mut im) = ([0.0f32; LANES], [0.0f32; LANES]);
    let (ca, cb) = (a.chunks_exact(LANES), b.chunks_exact(LANES));
    let rest = ca.remainder().iter().zip(cb.remainder()).fold(C::default(), |s, (a, b)| s + *a * b.conj());
    for (a, b) in ca.zip(cb) {
        for i in 0..LANES {
            re[i] += a[i].re * b[i].re + a[i].im * b[i].im;
            im[i] += a[i].im * b[i].re - a[i].re * b[i].im;
        }
    }
    C::new(re.iter().sum(), im.iter().sum()) + rest
}

fn weighed(x: &[C], w: &[f32]) -> C {
    let (mut re, mut im) = ([0.0f32; LANES], [0.0f32; LANES]);
    let (cx, cw) = (x.chunks_exact(LANES), w.chunks_exact(LANES));
    let rest = cx.remainder().iter().zip(cw.remainder()).fold(C::default(), |s, (x, w)| s + x.by(*w));
    for (x, w) in cx.zip(cw) {
        for i in 0..LANES {
            re[i] += x[i].re * w[i];
            im[i] += x[i].im * w[i];
        }
    }
    C::new(re.iter().sum(), im.iter().sum()) + rest
}

const LONGEST: usize = 1 << 15;

/// The turns of all stages one after the other: those of the stage with `half` begin at `half`
fn turns() -> &'static [C] {
    static TURNS: OnceLock<Vec<C>> = OnceLock::new();
    TURNS.get_or_init(|| {
        let stages = (0..LONGEST.trailing_zeros()).map(|s| 1usize << s);
        [C::default()].into_iter().chain(stages.flat_map(|half| (0..half).map(move |k| C::turn(-PI * k as f32 / half as f32)))).collect()
    })
}

/// A transform of a power of two, in place. `back`: the inverse, without the 1/n.
pub fn fft(x: &mut [C], back: bool) {
    let n = x.len();
    assert!(n.is_power_of_two() && (2..=LONGEST).contains(&n));
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            x.swap(i, j);
        }
    }
    if back {
        x.iter_mut().for_each(|x| *x = x.conj());
    }
    let turns = turns();
    let mut half = 1;
    while half < n {
        let w = &turns[half..2 * half];
        for part in x.chunks_exact_mut(2 * half) {
            let (a, b) = part.split_at_mut(half);
            for ((a, b), w) in a.iter_mut().zip(b).zip(w) {
                let t = *b * *w;
                (*a, *b) = (*a + t, *a - t);
            }
        }
        half *= 2;
    }
    if back {
        x.iter_mut().for_each(|x| *x = x.conj());
    }
}

const BLOCK: usize = 256;

/// Mixes what lies `shift` (in turns a sample) off the middle to the middle, keeps `+-cut` of it and every `step`th sample.
pub fn band(x: &[C], shift: f64, cut: f32, step: usize) -> Vec<C> {
    let half = (24 * step) as i32 / 2 + 4;
    let taps: Vec<f32> = (-half..=half)
        .map(|i| {
            let t = i as f32;
            let sinc = if i == 0 { 2.0 * cut } else { (2.0 * PI * cut * t).sin() / (PI * t) };
            let window = 0.5 + 0.5 * (PI * t / (half + 1) as f32).cos();
            sinc * window
        })
        .collect();
    // turned to the middle first: a block's start exactly, within it from a table
    let turn = |n: usize| C::turn((-2.0 * std::f64::consts::PI * (shift * n as f64).fract()) as f32);
    let within: Vec<C> = (0..BLOCK).map(turn).collect();
    let middle: Vec<C> = x
        .chunks(BLOCK)
        .enumerate()
        .flat_map(|(k, part)| {
            let start = turn(k * BLOCK);
            part.iter().zip(&within).map(move |(x, w)| *x * (start * *w))
        })
        .collect();
    middle.windows(taps.len()).step_by(step).map(|part| weighed(part, &taps)).collect()
}
