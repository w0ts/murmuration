use super::*;
use crate::msp::other_side::reply_v2;

fn said(facts: &[Fact]) -> Vec<String> {
    facts
        .iter()
        .map(|f| format!("{}: {}", f.what, f.value))
        .collect()
}

/// As Betaflight 4.5 sends it with its defaults, and one fixed notch.
fn filters() -> Vec<u8> {
    let mut p = vec![250];
    let words = |p: &mut Vec<u8>, all: &[u16]| p.extend(all.iter().flat_map(|n| n.to_le_bytes()));
    words(&mut p, &[75, 100, 0, 0, 0, 0, 240, 180]);
    p.extend([0, 0, 0]);
    words(&mut p, &[250, 500]);
    p.extend([0, 0]);
    words(&mut p, &[150]);
    p.push(0);
    words(&mut p, &[250, 500, 75, 150]);
    p.extend([0, 0]);
    words(&mut p, &[300, 100]);
    p.extend([3, 100]);
    words(&mut p, &[600]);
    p.extend([5, 3]);
    p
}

#[test]
fn filters_in_words() {
    let look = Look {
        api: 46,
        filters: Some(filters()),
        ..Look::default()
    };
    let want = [
        "RPM filter: 3 harmonics, from 100 Hz",
        "Dynamic notch: 3 per axis, 100 to 600 Hz",
        "Gyro low-pass 1: 250 to 500 Hz",
        "Gyro low-pass 2: 500 Hz",
        "Gyro notch 1: off",
        "Gyro notch 2: 240 Hz, cutoff 180 Hz",
        "D-term low-pass 1: 75 to 150 Hz",
        "D-term low-pass 2: 150 Hz",
        "D-term notch: off",
        "Yaw low-pass: 100 Hz",
    ];
    assert_eq!(said(&look.filters()), want);
    // 4.1 ends before the highest frequency, and has the notches as a feature
    let short = filters()[..45].to_vec();
    let old = Look {
        api: 42,
        filters: Some(short.clone()),
        features: NOTCHES,
        ..Look::default()
    };
    assert_eq!(said(&old.filters())[1], "Dynamic notch: from 100 Hz");
    assert_eq!(
        said(&Look { features: 0, ..old }.filters())[1],
        "Dynamic notch: off"
    );
    for cut in 0..45 {
        let look = Look {
            api: 46,
            filters: Some(short[..cut].to_vec()),
            ..Look::default()
        };
        assert!(look.filters().is_empty());
    }
}

#[test]
fn modes_with_their_switches() {
    let mut ranges = vec![0, 0, 32, 48, 1, 1, 0, 20, 35, 1, 32, 48, 13, 0, 0, 0];
    ranges.extend([0; 64]);
    let mut logic = vec![20, 0, 0, 0, 1, 0, 0, 35, 1, 0, 13, 0, 1];
    logic.extend([0; 48]);
    let look = Look {
        ranges: Some(ranges),
        logic: Some(logic),
        channels: vec![1500, 1500, 1500, 1000, 1000, 1000],
        ..Look::default()
    };
    let want = [
        "ARM: AUX 1, 1700 to 2100",
        "ANGLE: AUX 2, 900 to 1400",
        "FLIP OVER AFTER CRASH: AND AUX 2, 1700 to 2100",
        "BEEPER: ANGLE",
    ];
    assert_eq!(said(&look.modes()), want);
    let on: Vec<_> = look.modes().iter().map(|f| !f.state.is_empty()).collect();
    assert_eq!(on, [false, true, false, false]);
    assert!(Look::default().modes().is_empty());
    let odd = Look {
        ranges: Some(vec![1, 255, 0, 255, 9]),
        ..Look::default()
    };
    assert_eq!(said(&odd.modes()), ["ANGLE: AUX 256, 900 to 7275"]);
}

#[test]
fn failsafe_in_words() {
    let drop = Look {
        api: 46,
        failsafe: Some(vec![15, 10, 0xe8, 3, 0, 100, 0, 1]),
        ..Look::default()
    };
    let want = [
        "Action: Drop",
        "Delay: 1.5 s",
        "Low throttle time: 10.0 s",
        "Failsafe switch: Stage 1, channel values",
    ];
    assert_eq!(said(&drop.failsafe()), want);
    let land = |api| Look {
        api,
        failsafe: Some(vec![15, 60, 0xe8, 3, 2, 100, 0, 0]),
        ..Look::default()
    };
    assert!(said(&land(47).failsafe()).contains(&"Landing time: 60 s".into()));
    assert!(said(&land(46).failsafe()).contains(&"Landing time: 6.0 s".into()));
    assert!(said(&land(46).failsafe()).contains(&"Landing throttle: 1000".into()));
}

#[test]
fn receiver_in_words() {
    let look = Look {
        api: 46,
        receiver: Some(vec![9, 0x6c, 7, 0xdc, 5, 0x1a, 4]),
        order: Some(vec![1, 2, 3, 0, 4, 5, 6, 7]),
        rssi: Some(12),
        features: 1 << 3 | 1 << 10,
        channels: vec![1500, 1501, 1502, 1000, 2000, 988],
        ..Look::default()
    };
    let want = [
        "Input: Serial",
        "Protocol: CRSF",
        "Channel order: TAER1234",
        "Stick limits: 1050 / 1900",
        "RSSI channel: AUX 8",
        "Telemetry: on",
        "Sticks now: 1500 1501 1502 1000",
        "AUX now: 2000 988",
    ];
    assert_eq!(said(&look.receiver()), want);
    assert_eq!(
        (
            look.protocol(0),
            Look {
                api: 45,
                ..look.clone()
            }
            .protocol(0)
        ),
        ("none", "Spektrum 1024")
    );
    assert_eq!(look.protocol(200), "?");
    assert_eq!(
        said(&Look::default().receiver()),
        ["Input: none", "Telemetry: off"]
    );
}

#[test]
fn ports_in_words() {
    let mut p = vec![4];
    for (id, bits) in [(20u8, 1u32), (0, 64), (52, 1 | 1 << 17), (30, 0)] {
        p.push(id);
        p.extend(bits.to_le_bytes());
        p.extend([5, 4, 0, 5]);
    }
    let answer = reply_v2(COMMON_SERIAL_CONFIG, &p);
    let ports = ports(answer_v2(COMMON_SERIAL_CONFIG, &answer).unwrap(), 1, true);
    let look = Look {
        api: 47,
        ports,
        ..Look::default()
    };
    let want = [
        "USB: MSP",
        "UART 1: Receiver",
        "UART 2: MSP, MSP DisplayPort",
        "SoftSerial 1: not used",
    ];
    assert_eq!(said(&look.ports()), want);
    assert_eq!(
        super::ports(&[20, 1, 0, 5, 4, 0, 5], 0, false),
        Some(vec![(20, 1)])
    );
    let at = |api| {
        Look {
            api,
            ..Look::default()
        }
        .function(19)
    };
    assert_eq!((at(48), at(49)), ("Lidar", "OSD text"));
}

impl Look {
    /// Of every page there is.
    pub fn every_help() -> Vec<&'static str> {
        let all = Look {
            api: 46,
            filters: Some(filters()),
            ranges: Some(vec![0, 0, 32, 48, 1, 1, 0, 20, 13, 0, 0, 0]),
            logic: Some(vec![3, 0, 0, 0, 1, 1, 0, 13, 0, 1]),
            failsafe: Some(vec![15, 60, 0xe8, 3, 2, 100, 0, 0]),
            receiver: Some(vec![9, 0x6c, 7, 0xdc, 5, 0x1a, 4]),
            order: Some(vec![1, 2, 3, 0, 4, 5, 6, 7]),
            rssi: Some(12),
            features: 1 << 3,
            channels: vec![1500; 8],
            ports: Some(vec![(20, 1), (0, 64)]),
        };
        let pages = [
            all.filters(),
            all.modes(),
            all.failsafe(),
            all.receiver(),
            all.ports(),
        ];
        pages.concat().iter().map(|f| f.help).collect()
    }
}
