//! SPDX-License-Identifier: AGPL-3.0-or-later
//! The fpvOS samples come from air/make.sh; EAR_SAMPLES names their directory.
use home_ear::listen::{listen, Kind, Quiet};
use home_ear::sim::trial::{judge, one, wanted, Said};
use home_ear::sim::{all, mix, Rng};
use std::path::PathBuf;

const MS: f64 = 12.0;

fn setup(seed: u64) -> (Rng, Quiet, Vec<mix::Signal>) {
    let dir = PathBuf::from(std::env::var("EAR_SAMPLES").expect("EAR_SAMPLES: the directory air/make.sh wrote"));
    let mut rng = Rng::new(seed);
    let quiet = mix::quiet(&mut rng);
    let signals = all(&dir, &mut rng);
    assert!(signals.iter().filter(|s| s.name.starts_with("fpvOS")).count() == 5, "fpvOS samples are missing in {dir:?}");
    (rng, quiet, signals)
}
fn of<'a>(s: &'a [mix::Signal], name: &str) -> &'a mix::Signal {
    s.iter().find(|s| s.name == name).expect("a signal of that name")
}
fn kinds(x: &[home_ear::num::C], q: Quiet) -> Vec<Kind> {
    listen(x, mix::RATE, Some(q)).iter().map(|h| h.kind).collect()
}

#[test]
fn noise_alone_is_nothing() {
    let (mut rng, quiet, _) = setup(1);
    for _ in 0..40 {
        assert_eq!(kinds(&mix::radio(&[], MS, &mut rng, true), quiet), []);
    }
}

#[test]
fn every_strong_signal_is_named() {
    let (mut rng, quiet, signals) = setup(2);
    for s in signals.iter().filter(|s| !wanted(&s.name).is_empty() && s.name != "Wi-Fi beacons") {
        for _ in 0..6 {
            let heard = one(s, 20.0, MS, &mut rng, Some(quiet));
            let said = judge(wanted(&s.name), &heard);
            // 12 ms can fall between two pictures: then it is Wi-Fi, but not yet known to be video
            let enough = said == Said::Right || (s.name == "Wi-Fi video" && said == Said::OtherWifi);
            assert!(enough, "{}: {said:?} {heard:?}", s.name);
        }
    }
}

#[test]
fn a_longer_look_tells_wifi_video_from_a_network() {
    let (mut rng, quiet, signals) = setup(6);
    for name in ["Wi-Fi video", "Wi-Fi in use"] {
        for _ in 0..10 {
            let heard = one(of(&signals, name), 15.0, 20.0, &mut rng, Some(quiet));
            assert_eq!(judge(wanted(name), &heard), Said::Right, "{name}: {heard:?}");
        }
    }
}

#[test]
fn what_it_does_not_know_gets_no_name() {
    let (mut rng, quiet, signals) = setup(3);
    for name in ["stranger", "carrier"] {
        for _ in 0..10 {
            let heard = one(of(&signals, name), 20.0, MS, &mut rng, Some(quiet));
            assert!(matches!(judge(&[], &heard), Said::Nothing | Said::Something), "{name}: {heard:?}");
        }
    }
}

#[test]
fn two_side_by_side_are_both_named() {
    let (mut rng, quiet, signals) = setup(4);
    let place = |name: &str, offset: f64| mix::Placed { signal: of(&signals, name), offset, snr_db: 20.0 };
    let x = mix::radio(&[place("fpvOS idle", -8.0), place("HDZero narrow", 6.0)], MS, &mut rng, true);
    let k = kinds(&x, quiet);
    assert!(k.contains(&Kind::Fpvos) && k.contains(&Kind::HdzeroNarrow), "{k:?}");
}

#[test]
fn it_says_where_a_narrow_signal_is() {
    let (mut rng, quiet, signals) = setup(5);
    let x = mix::radio(&[mix::Placed { signal: of(&signals, "fpvOS idle"), offset: 6.5, snr_db: 20.0 }], MS, &mut rng, true);
    let heard = listen(&x, mix::RATE, Some(quiet));
    assert!(heard.iter().any(|h| h.kind == Kind::Fpvos && (h.offset - 6.5).abs() < 1.5), "{heard:?}");
}

#[test]
fn too_few_samples_are_nothing() {
    assert!(listen(&[], mix::RATE, None).is_empty());
    assert!(listen(&vec![home_ear::num::C::default(); 900], mix::RATE, None).is_empty());
}
