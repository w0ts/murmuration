//! Analog video on FM: a test card, at any rate.
use crate::num::C;
use std::f64::consts::TAU;

fn level(pal: bool, t: f64) -> f64 {
    let colour = if pal { 4_433_618.75 } else { 1e6 * 315.0 / 88.0 };
    let line = if pal { 64e-6 } else { 227.5 / colour };
    let (field, w) = (if pal { 312.5 } else { 262.5 } * line, TAU * colour * t);
    let (tf, us) = (t % field, t % line * 1e6);
    let (broad, half) = (if pal { 2.5 } else { 3.0 } * line, tf % (line / 2.0));
    if tf < broad {
        return if half < line / 2.0 - 4.7e-6 { -40.0 } else { 0.0 };
    }
    if tf < 2.0 * broad || tf >= field - broad {
        return if half < 2.35e-6 { -40.0 } else { 0.0 };
    }
    if us < 4.7 {
        return -40.0;
    }
    if us > 5.6 && us < 7.8 {
        return -20.0 * w.cos();
    }
    if tf < 20.0 * line || !(10.5..=62.0).contains(&us) {
        return 0.0;
    }
    let (x, no) = ((us - 10.5) / 51.5, (tf / line) as i32);
    if no * 2 < 262 {
        const Y: [f64; 7] = [75.0, 66.0, 52.0, 44.0, 30.0, 22.0, 8.0];
        const A: [f64; 7] = [0.0, 30.0, 45.0, 40.0, 40.0, 45.0, 30.0];
        let b = ((x * 7.0) as usize).min(6);
        return Y[b] + A[b] * (w + b as f64).cos();
    }
    if no * 4 < 3 * 262 {
        7.5 + 92.0 * x
    } else {
        40.0 + 30.0 * (TAU * x * 9.0).sin()
    }
}

pub fn analog(pal: bool, rate: f64, us: f64) -> (Vec<C>, f64) {
    let mut phase = 0.0f64;
    let x = (0..(us * rate) as usize)
        .map(|i| {
            phase = (phase + (-0.3 + 0.858 / 40.0 * level(pal, i as f64 / rate / 1e6)) * 15.36 / rate) % TAU;
            C::turn(phase as f32)
        })
        .collect();
    (x, rate)
}
