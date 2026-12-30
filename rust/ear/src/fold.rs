//! Digital signals by the length of their symbols. Each symbol begins with a copy of its own end, so the samples are alike `lag` apart,
//! for a short time once a symbol. The products x[n] conj(x[n - lag]) are laid upon each other symbol upon symbol: where the
//! copies are, a peak grows; noise, a plain carrier and other signals leave it flat. Carrier offset does not matter.
use crate::num::{alike, C};

/// How a kind of transmitter builds its symbols, in microseconds
#[derive(Clone, Copy, Debug)]
pub struct Build {
    pub lag: f64,
    pub copy: f64,
    /// So many symbols are laid upon each other in one go; 0: the whole look (it sends without a pause)
    pub together: usize,
    /// Its symbols keep their beat over pauses, so the copies stay at one place for the whole look. Not so for packets
    pub steady: bool,
}
impl Build {
    pub fn symbol(&self) -> f64 {
        self.lag + self.copy
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Peak {
    /// How far the peak stands out of what noise does; what counts is `score` over a threshold found with noise
    pub score: f32,
    /// How much of the power is a signal of this build, 0 to 1
    pub share: f32,
    /// Of the time
    pub present: f32,
}

const PER_COPY: f64 = 3.0;

/// The power of all samples up to each one: every build needs it
pub fn powers(x: &[C]) -> Vec<f64> {
    let sum = x.iter().scan(0.0f64, |s, x| {
        *s += f64::from(x.power());
        Some(*s)
    });
    [0.0].into_iter().chain(sum).collect()
}

/// `power`: powers(x)
pub fn fold(x: &[C], power: &[f64], rate_mhz: f64, b: &Build) -> Peak {
    let lag = (b.lag * rate_mhz).round() as usize;
    let symbol = b.symbol() * rate_mhz;
    let bins = (b.symbol() / b.copy * PER_COPY).round() as usize;
    if x.len() < lag + 4 * symbol as usize {
        return Peak::default();
    }
    let symbols = ((x.len() - lag) as f64 / symbol) as usize;
    let together = if b.together == 0 { symbols } else { b.together.min(symbols) };
    let blocks: Vec<(Vec<C>, f32)> =
        (0..symbols / together).map(|k| one(x, power, lag, symbol, bins, k * together, together)).filter(|(_, power)| *power > 0.0).collect();
    if b.steady {
        stays(&blocks, bins)
    } else {
        jumps(&blocks, bins)
    }
}

/// The products of `together` symbols from symbol `first` on, by their place in the symbol, as a share of the block's power
fn one(x: &[C], sums: &[f64], lag: usize, symbol: f64, bins: usize, first: usize, together: usize) -> (Vec<C>, f32) {
    let mut sum = vec![C::default(); bins];
    let (mut power, mut count) = (0.0f64, 0usize);
    let edge = |k: usize| lag + ((first * bins + k) as f64 * symbol / bins as f64).round() as usize;
    let mut from = edge(0);
    for k in 0..together * bins {
        let to = edge(k + 1).min(x.len());
        sum[k % bins] = sum[k % bins] + alike(&x[from..to], &x[from - lag..to - lag]);
        power += (sums[to] - sums[from] + sums[to - lag] - sums[from - lag]) / 2.0;
        count += to - from;
        from = to;
    }
    let mean = sum.iter().fold(C::default(), |s, x| s + *x).by(1.0 / bins as f32);
    let per_bin = (power / bins as f64) as f32;
    if per_bin <= 0.0 || count == 0 {
        return (sum, 0.0);
    }
    (sum.iter().map(|s| (*s - mean).by(1.0 / per_bin)).collect(), per_bin)
}

const WIDE: usize = PER_COPY as usize;

/// Three bins side by side: the copy's length
fn threes(blocks: &[(Vec<C>, f32)], bins: usize) -> Vec<Vec<C>> {
    blocks.iter().map(|(s, _)| (0..bins).map(|k| (0..WIDE).fold(C::default(), |t, i| t + s[(k + i) % bins])).collect()).collect()
}

/// One place for all blocks. How far it stands out is measured by how much the other places differ among themselves: that is small
/// for noise, and large for a signal that has a beat of another length
fn stays(blocks: &[(Vec<C>, f32)], bins: usize) -> Peak {
    let threes = threes(blocks, bins);
    let sum: Vec<f32> = (0..bins).map(|k| threes.iter().map(|t| t[k].power()).sum()).collect();
    let Some(top) = (0..bins).max_by(|a, b| sum[*a].total_cmp(&sum[*b])) else { return Peak::default() };
    let far: Vec<f32> = (0..bins).filter(|k| (WIDE + 1..bins - WIDE).contains(&((k + bins - top) % bins))).map(|k| sum[k]).collect();
    let n = far.len() as f32;
    let mean = far.iter().sum::<f32>() / n;
    let spread = (far.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n).sqrt().max(mean / (blocks.len() as f32).sqrt());
    if !(spread > 0.0) {
        return Peak::default();
    }
    let least = 6.0 * mean / blocks.len() as f32;
    let there: Vec<f32> = threes.iter().map(|t| t[top].power()).filter(|p| *p > least).map(f32::sqrt).collect();
    Peak {
        score: (sum[top] - mean) / spread,
        share: there.iter().sum::<f32>() / there.len().max(1) as f32 / WIDE as f32,
        present: there.len() as f32 / blocks.len() as f32,
    }
}

/// A place of its own for each block
fn jumps(blocks: &[(Vec<C>, f32)], bins: usize) -> Peak {
    let wide = WIDE;
    let threes = threes(blocks, bins);
    let tops: Vec<(usize, f32)> =
        threes.iter().map(|t| t.iter().enumerate().fold((0, 0.0), |m, (k, v)| if v.power() > m.1 { (k, v.power()) } else { m })).collect();
    // the noise: everything that is not near a peak, over all blocks; and in a block with a signal of another beat, that block's own
    let far: Vec<(f32, f32)> = threes
        .iter()
        .zip(&tops)
        .map(|(t, top)| {
            let far: Vec<f32> = (0..bins).filter(|k| (wide + 1..bins - wide).contains(&((k + bins - top.0) % bins))).map(|k| t[k].power()).collect();
            let n = far.len().max(1) as f32;
            let mean = far.iter().sum::<f32>() / n;
            (mean, (far.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / n).sqrt())
        })
        .collect();
    let noise = far.iter().map(|f| f.0).sum::<f32>() / far.len().max(1) as f32;
    if !(noise > 0.0) {
        return Peak::default();
    }
    let usual = (bins as f32).ln() + 3.0;
    let mut out = Peak::default();
    let mut seen = 0usize;
    for (top, far) in tops.iter().zip(&far) {
        let over = top.1 / noise.max(far.0).max(far.1) - usual;
        if over > 0.0 {
            out.score += over;
            out.share += top.1.sqrt() / wide as f32;
            seen += 1;
        }
    }
    out.share /= seen.max(1) as f32;
    out.present = seen as f32 / blocks.len() as f32;
    out
}
