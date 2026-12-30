//! When it is on and when not: the power in pieces of about 4 us, and the packets in it.
use crate::num::C;

pub const PIECE_US: f64 = 4.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Packets {
    /// Start and length of each, us
    pub at: Vec<(f64, f64)>,
    /// Of the time that something is on, 0 to 1
    pub duty: f64,
    /// Packets that a short one follows at once: somebody confirms them
    pub answered: usize,
}

/// `noise`: the power with nothing on, when it is known; else the quietest twentieth of the pieces
pub fn packets(x: &[C], rate_mhz: f64, noise: Option<f32>) -> Packets {
    let n = (PIECE_US * rate_mhz).round() as usize;
    let us = n as f64 / rate_mhz;
    let power: Vec<f32> = x.chunks_exact(n).map(|c| c.iter().map(|x| x.power()).sum::<f32>() / n as f32).collect();
    if power.len() < 20 {
        return Packets::default();
    }
    let mut sorted = power.clone();
    sorted.sort_by(f32::total_cmp);
    let floor = noise.unwrap_or(sorted[sorted.len() / 20]);
    let mut out = Packets::default();
    let mut from: Option<usize> = None;
    for (i, on) in power.iter().map(|p| *p > 1.8 * floor).chain([false]).enumerate() {
        match (from, on) {
            (None, true) => from = Some(i),
            (Some(f), false) => {
                if i - f >= 4 {
                    out.at.push((f as f64 * us, (i - f) as f64 * us));
                }
                from = None;
            }
            _ => {}
        }
    }
    out.duty = out.at.iter().map(|p| p.1).sum::<f64>() / (power.len() as f64 * us);
    out.answered = out.at.windows(2).filter(|w| w[1].1 <= 72.0 && w[0].1 > w[1].1 && w[1].0 - w[0].0 - w[0].1 <= 26.0).count();
    out
}
