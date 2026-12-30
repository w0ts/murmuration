//! SPDX-License-Identifier: AGPL-3.0-or-later
//! Whole rounds from made-up transmitters, through the pipe that tg-listen writes. EAR_SAMPLES: the folder air/make.sh wrote
use home_ear::hear::{listen_to, run, text, Said};
use home_ear::round::Which;
use home_ear::sim::{all, mix, Rng};
use std::path::PathBuf;

const MS: f64 = 13.0;

fn signals(rng: &mut Rng) -> Vec<mix::Signal> {
    let dir = PathBuf::from(std::env::var("EAR_SAMPLES").expect("EAR_SAMPLES: the folder air/make.sh wrote"));
    let all = all(&dir, rng);
    assert!(all.iter().filter(|s| s.name.starts_with("fpvOS")).count() == 5, "fpvOS samples are missing in {dir:?}");
    all
}

fn head(words: [u32; 7]) -> Vec<u8> {
    [u32::from_le_bytes(*b"TGEA")].iter().chain(&words).flat_map(|w| w.to_le_bytes()).collect()
}

/// What tg-listen sends for a band with these transmitters: name, MHz, dB
fn pipe(on_air: &[(&str, f64, f64)], end: bool, seed: u64) -> Vec<u8> {
    let mut rng = Rng::new(seed);
    let signals = signals(&mut rng);
    let mut out = head([1, 5645, 5945, 0, 0, 0, 0]);
    for k in 0..17u32 {
        let khz = if k == 16 { 5_936_500 } else { 5_654_500 + 18_000 * k };
        let step = 10 + k % 3;
        let placed: Vec<_> = on_air
            .iter()
            .map(|(name, mhz, snr_db)| mix::Placed {
                signal: signals.iter().find(|s| s.name == *name).unwrap(),
                offset: mhz - f64::from(khz) / 1000.0,
                snr_db: *snr_db,
            })
            .filter(|p| p.offset.abs() < 11.2 + p.signal.width / 2.0)
            .collect();
        let louder = 10f32.powf((45.0 - 2.0 * step as f32) / 20.0) * 10.0;
        let [a, b] = [0; 2].map(|_| mix::radio(&placed, MS, &mut rng, false));
        let samples: Vec<u8> = a.iter().zip(&b).flat_map(|(a, b)| [a.re, a.im, b.re, b.im]).flat_map(|v| ((v * louder).round() as i16).to_le_bytes()).collect();
        // the change of frequency comes first, and is as loud as it gets
        let change = [0x7fu8; 800];
        out.extend(head([2, khz, step, (samples.len() + change.len()) as u32, change.len() as u32, 0, 0]));
        out.extend(change);
        out.extend(samples);
    }
    if end {
        out.extend(head([3, 1, 0, 0, 0, 0, 0]));
    }
    out
}

fn heard(on_air: &[(&str, f64, f64)], seed: u64) -> Vec<(Which, i32)> {
    let said = listen_to(&*pipe(on_air, true, seed)).unwrap();
    assert!(said.whole && said.looks == 17);
    said.found.iter().map(|f| (f.which, f.mhz.round() as i32)).collect()
}

fn near(got: &[(Which, i32)], want: &[(Which, i32)]) {
    let same = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| g.0 == w.0 && (g.1 - w.1).abs() <= 5);
    assert!(same, "{got:?} for {want:?}");
}

#[test]
fn noise_wifi_and_dji_are_no_drones() {
    for on_air in [
        &[][..],
        &[("Wi-Fi in use", 5745.0, 25.0), ("Wi-Fi video", 5825.0, 25.0)],
        &[("LTE-like 20", 5786.5, 25.0), ("stranger", 5700.0, 20.0), ("carrier", 5850.0, 20.0)],
    ] {
        assert_eq!(heard(on_air, 11), []);
    }
}

#[test]
fn three_at_once_each_in_its_place() {
    near(
        &heard(&[("PAL", 5658.0, 15.0), ("HDZero", 5732.0, 15.0), ("fpvOS idle", 5839.0, 15.0), ("NTSC", 5917.0, 10.0)], 12),
        &[(Which::Analog, 5658), (Which::Hdzero, 5732), (Which::Fpvos, 5839), (Which::Analog, 5917)],
    );
    // side by side, as in a race
    near(
        &heard(&[("HDZero", 5695.0, 20.0), ("HDZero", 5732.0, 14.0), ("HDZero narrow", 5769.0, 17.0)], 13),
        &[(Which::Hdzero, 5695), (Which::Hdzero, 5732), (Which::Hdzero, 5769)],
    );
}

#[test]
fn an_fpvos_link_of_somebody_is_not_a_drone_that_waits() {
    assert_eq!(heard(&[("fpvOS 40", 5805.0, 20.0)], 14), []);
    assert_eq!(heard(&[("fpvOS 20", 5770.0, 20.0)], 15), []);
}

#[test]
fn a_pipe_that_ends_early() {
    let whole = pipe(&[("PAL", 5658.0, 20.0)], false, 16);
    let of = |n: usize| listen_to(&whole[..n]).unwrap();
    // in the middle of the last take, and before the first
    let cut = of(whole.len() - 1000);
    assert_eq!((cut.whole, cut.looks, cut.found.len()), (false, 16, 1));
    assert_eq!(of(40), Said { found: vec![], looks: 0, whole: false });
    assert_eq!(of(0), Said { found: vec![], looks: 0, whole: false });
}

#[test]
fn nonsense_is_an_error() {
    let mut other = head([1, 5645, 5945, 0, 0, 0, 0]);
    other[0] = b'X';
    for bytes in [
        other,
        head([9, 0, 0, 0, 0, 0, 0]),
        head([1, 5945, 5645, 0, 0, 0, 0]),
        head([2, 5_654_500, 10, 0x7fff_fff8, 0, 0, 0]),
        head([2, 5_654_500, 10, 12, 0, 0, 0]),
    ] {
        assert!(listen_to(&*bytes).is_err());
    }
    // too short, or nothing left behind the change of frequency: no look, and no crash
    for (len, skip) in [(8, 0), (80_000, 80_000), (80_000, 160_000), (0, 0)] {
        let bytes = [head([2, 5_654_500, 10, len, skip, 0, 0]), vec![1; len as usize]].concat();
        assert_eq!(listen_to(&*bytes).unwrap().looks, 0);
    }
}

#[test]
fn the_file() {
    let dir = std::env::temp_dir().join(format!("home-ear-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("heard");
    run(&*pipe(&[("PAL", 5806.0, 20.0)], true, 17), &file, "b-1", "77").unwrap();
    let said = std::fs::read_to_string(&file).unwrap();
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!((lines.len(), lines[0], lines[1], lines[3]), (4, "boot=b-1", "run=77", "end=ok looks=17"), "{said}");
    assert!(lines[2].starts_with("heard=analog mhz=58"), "{said}");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(text(&Said { found: vec![], looks: 3, whole: false }, "b", "1"), "boot=b\nrun=1\nend=stopped looks=3\n");
}
