//! The table behind Home's search: whole rounds over the band with one made-up transmitter on a channel, through a made-up radio.
//! rounds <folder with fpvOS samples (air/make.sh)> <seed> <rounds> <threads>
use home_ear::num::C;
use home_ear::round::{Found, Round, Which};
use home_ear::sim::{all, mix, Rng};
use std::sync::atomic::{AtomicUsize, Ordering};

const MS: f64 = 13.0;
const CHANNELS: [f64; 10] = [5658.0, 5695.0, 5732.0, 5769.0, 5806.0, 5843.0, 5880.0, 5917.0, 5740.0, 5800.0];
const SNR: [f64; 5] = [-6.0, 0.0, 5.0, 10.0, 25.0];

fn steps() -> impl Iterator<Item = f64> {
    (0..17).map(|k| if k == 16 { 5936.5 } else { 5654.5 + 18.0 * f64::from(k) })
}

/// 16 bits, and both antennas alike but for their noise
fn round(on_air: Option<(&mix::Signal, f64, f64)>, rng: &mut Rng) -> Vec<Found> {
    let mut heard = Round::new(5645.0, 5945.0);
    for mhz in steps() {
        let near = on_air.filter(|(s, at, _)| (at - mhz).abs() < 11.2 + s.width / 2.0);
        if on_air.is_some_and(|(_, at, _)| (at - mhz).abs() > 45.0) {
            continue; // noise has a row of its own
        }
        let placed: Vec<_> = near.iter().map(|(signal, at, snr_db)| mix::Placed { signal, offset: at - mhz, snr_db: *snr_db }).collect();
        for _ in 0..2 {
            let x: Vec<C> = mix::radio(&placed, MS, rng, false).iter().map(|v| v.by(300.0)).map(|v| C::new(v.re.round(), v.im.round())).collect();
            heard.hears(&x, mhz, 0.0);
        }
    }
    heard.all()
}

fn spread<T: Send>(n: usize, threads: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let next = AtomicUsize::new(0);
    std::thread::scope(|s| {
        let hands: Vec<_> = (0..threads)
            .map(|_| s.spawn(|| std::iter::from_fn(|| Some(next.fetch_add(1, Ordering::Relaxed)).filter(|i| *i < n)).map(&job).collect::<Vec<_>>()))
            .collect();
        hands.into_iter().flat_map(|h| h.join().expect("a thread")).collect()
    })
}

fn wanted(name: &str) -> Option<Which> {
    match name {
        "PAL" | "NTSC" => Some(Which::Analog),
        "HDZero" | "HDZero narrow" => Some(Which::Hdzero),
        n if n.starts_with("fpvOS") && n != "fpvOS pairing" => Some(Which::Fpvos),
        _ => None,
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n = |i: usize| a[i].parse::<usize>().expect("a number");
    let (seed, rounds, threads) = (n(2) as u64 * 7_919_000_003, n(3), n(4));
    let signals = all(std::path::Path::new(&a[1]), &mut Rng::new(seed));
    let noise: usize = spread(rounds, threads, |t| round(None, &mut Rng::new(seed + 900_000_000 + t as u64)).len()).iter().sum();
    println!("noise alone, {rounds} rounds of 17 looks, two antennas: {noise} drones");
    println!("found / a wrong name / the same one twice, % of {rounds} rounds; MHz off: half of them, 9 of 10, most");
    for (k, s) in signals.iter().enumerate() {
        print!("{:14}", s.name);
        let want = wanted(&s.name);
        let mut off: Vec<f64> = Vec::new();
        for (m, snr) in SNR.iter().enumerate() {
            let got = spread(rounds, threads, |t| {
                let mut rng = Rng::new(seed + (k * 1_000_000 + m * 10_000 + t) as u64);
                let at = CHANNELS[t % CHANNELS.len()];
                (at, round(Some((s, at, *snr)), &mut rng))
            });
            let part = |f: &dyn Fn(&[Found]) -> bool| 100 * got.iter().filter(|g| f(&g.1)).count() / rounds;
            let right = |f: &&Found| Some(f.which) == want;
            print!(
                "  {snr:>3} dB {:>3}/{:>3}/{:>3}",
                part(&|g| g.iter().any(|f| right(&f))),
                part(&|g| g.iter().any(|f| !right(&f))),
                part(&|g| g.iter().filter(right).count() > 1)
            );
            off.extend(got.iter().flat_map(|(at, g)| g.iter().filter(right).map(move |f| f.mhz - at)));
        }
        off.sort_by(|a, b| a.abs().total_cmp(&b.abs()));
        let at = |p: usize| off.get((off.len() * p / 100).min(off.len().saturating_sub(1))).copied().unwrap_or(0.0);
        println!("   {:+.1} {:+.1} {:+.1}", at(50), at(90), at(100));
    }
}
