use super::*;
use crate::testing::{BATTERY, PIDS, RATES, VTX};
use crate::values::{Battery, Pids, Rates, VtxState};

fn craft() -> Craft {
    Craft {
        // two levels with one label, as some tables have them
        powers: vec!["25".into(), "MAX".into(), "MAX".into()],
        ..Craft::default()
    }
}

fn values(rates: &[u8], pids: &[u8], battery: &[u8]) -> Values {
    Values {
        name: Some("quad".into()),
        vtx: Some(VtxState::read(&VTX).unwrap().vtx),
        battery: Battery::read(battery),
        rate_profile: Some(1),
        pid_profile: Some(0),
        rates: [(1, Rates::read(rates).unwrap())].into(),
        pids: [(0, Pids::read(pids).unwrap())].into(),
    }
}

fn texts(from: &Values, to: &Values) -> Vec<String> {
    let all = changes(&craft(), from, to);
    all.iter().map(|(a, b)| format!("{a}: {b}")).collect()
}

/// What is written and what is on the page are the same, byte for byte.
#[test]
fn every_byte_that_differs_is_named() {
    let now = values(&RATES, &PIDS, &BATTERY);
    assert_eq!(texts(&now, &now), [""; 0]);
    let turned = |block: &[u8], at: usize| {
        let mut other = block.to_vec();
        other[at] ^= 1;
        other
    };
    for at in 0..RATES.len() {
        let to = values(&turned(&RATES, at), &PIDS, &BATTERY);
        assert_eq!(texts(&now, &to).len(), 1, "byte {at} of the rates");
    }
    for at in 0..PIDS.len() {
        let to = values(&RATES, &turned(&PIDS, at), &BATTERY);
        assert_eq!(texts(&now, &to).len(), 1, "byte {at} of the PIDs");
    }
    // the first three say the voltages again and are never compared
    for at in 3..BATTERY.len() {
        let to = values(&RATES, &PIDS, &turned(&BATTERY, at));
        assert_eq!(texts(&now, &to).len(), 1, "byte {at} of the battery");
    }
    for at in [1, 2, 3, 4, 8, 9, 10] {
        let mut vtx = VTX;
        vtx[at] = if at == 4 { 1 } else { vtx[at] + 1 };
        let to = Values {
            vtx: Some(VtxState::read(&vtx).unwrap().vtx),
            ..now.clone()
        };
        assert_eq!(texts(&now, &to).len(), 1, "byte {at} of the VTX");
    }
}

#[test]
fn hidden_values_have_names() {
    let now = values(&RATES, &PIDS, &BATTERY);
    let (mut rates, mut pids) = (RATES, PIDS);
    (rates[22], rates[6], pids[9]) = (0, 60, 55);
    (rates[16], rates[17]) = (1, 2);
    let to = values(&rates, &pids, &BATTERY);
    assert_eq!(
        texts(&now, &to),
        [
            "Throttle mid, profile 2: 50 to 60",
            "Roll rate limit, profile 2: 1998 to 513",
            "Rates type, profile 2: Actual to Betaflight",
            "Angle strength, profile 1: 50 to 55",
        ]
    );
}

#[test]
fn the_same_label_is_no_same_value() {
    let level = |power| Values {
        vtx: Some(Vtx {
            power,
            ..VtxState::read(&VTX).unwrap().vtx
        }),
        ..Values::default()
    };
    assert_eq!(texts(&level(1), &level(2)), ["VTX power: 25 mW to MAX"]);
    assert_eq!(
        texts(&level(2), &level(3)),
        ["VTX power: level 2 to level 3"]
    );
}

#[test]
fn what_was_not_known_is_listed_too() {
    let to = values(&RATES, &PIDS, &BATTERY);
    let all = texts(&Values::default(), &to);
    for part in Values::default().parts(&to) {
        let word = match part {
            Part::Name(_) => "Craft name: ? to quad",
            Part::Vtx(_) => "VTX: ? to",
            Part::Battery(_) => "Capacity: ? to",
            Part::RateProfile(_) => "Rate profile: ? to 2",
            Part::PidProfile(_) => "PID profile: ? to 1",
            Part::Rates(..) => "Rates type, profile 2: ? to Actual",
            Part::Pids(..) => "Yaw D, profile 1: ? to 0",
        };
        assert!(all.iter().any(|t| t.starts_with(word)), "{word} in {all:?}");
    }
    let no_name = Values {
        name: Some(String::new()),
        ..Values::default()
    };
    assert_eq!(
        texts(&Values::default(), &no_name),
        ["Craft name: ? to no name"]
    );
}
