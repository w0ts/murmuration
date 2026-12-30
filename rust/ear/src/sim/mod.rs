//! Transmitters made on the computer, for the tests and the tables. None of this goes on the goggles.
pub mod digital;
pub mod mix;
pub mod trial;
pub mod video;
pub mod wifi;

/// A generator of numbers that is the same every time
#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    /// 0 to 1
    pub fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    pub fn sign(&mut self) -> f32 {
        if self.next() >> 63 == 0 {
            1.0
        } else {
            -1.0
        }
    }
    /// Both parts of a noise sample of power 1
    pub fn noise(&mut self) -> crate::num::C {
        let r = (-(1.0 - self.unit()).ln()).sqrt();
        crate::num::C::turn((self.unit() * std::f64::consts::TAU) as f32).by(r as f32)
    }
}

/// Every transmitter there is a model for. `dir`: fpvOS's samples (air/make.sh); left out if they are not there.
pub fn all(dir: &std::path::Path, rng: &mut Rng) -> Vec<mix::Signal> {
    const US: f64 = 70_000.0;
    let s = |name: &str, x: (Vec<crate::num::C>, f64), width: f64| mix::Signal::new(name, &x.0, x.1, width);
    let mut out = vec![
        s("PAL", video::analog(true, 30.72, US), 10.0),
        s("NTSC", video::analog(false, 30.72, US), 10.0),
        s("HDZero", digital::hdzero(rng, false, US), 23.4),
        s("HDZero narrow", digital::hdzero(rng, true, US), 14.7),
    ];
    for (file, name, width) in
        [("idle", "fpvOS idle", 4.7), ("5", "fpvOS 5", 4.7), ("20", "fpvOS 20", 18.9), ("40", "fpvOS 40", 37.8), ("pairing", "fpvOS pairing", 2.4)]
    {
        let (Ok(bytes), Ok(rate)) = (std::fs::read(dir.join(format!("{file}.f32"))), std::fs::read_to_string(dir.join(format!("{file}.rate")))) else {
            continue;
        };
        let v: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let x: Vec<_> = v.chunks_exact(2).map(|p| crate::num::C::new(p[0], p[1])).collect();
        out.push(s(name, (x, rate.trim().parse().unwrap_or(5.6)), width));
    }
    out.extend([
        s("LTE-like 10", digital::lte_like(rng, 10, 11, 14, US), 9.0),
        s("LTE-like 20", digital::lte_like(rng, 20, 11, 14, US), 18.0),
        s("LTE-like 40", digital::lte_like(rng, 40, 11, 14, US), 36.0),
        s("Wi-Fi video", wifi::video(rng, 2.0 * US), 17.8),
        s("Wi-Fi in use", wifi::network(rng, US), 17.8),
        s("Wi-Fi beacons", wifi::beacons(rng, 6.0 * US), 17.8),
        s("stranger", digital::stranger(rng, US), 12.0),
        s("carrier", (vec![crate::num::C::new(1.0, 0.0); (US * 30.72) as usize], 30.72), 1.0),
    ]);
    out
}
