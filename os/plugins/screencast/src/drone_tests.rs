use super::*;
use crate::testing::{picture, Fake};

const NOW: Duration = Duration::ZERO;

fn newest(drone: &Drone) -> Option<Unit> {
    match drone.next(NOW) {
        Next::Unit(unit) => Some(unit),
        _ => None,
    }
}

/// At this time; when it was taken, its stamp.
fn frame_at(drone: &Drone, at: u64) -> Option<u64> {
    drone.came_at(&picture(4, 4), at);
    newest(drone).map(|unit| unit.at)
}

/// Any N periods have at most N+1 frames, measured against the rate that was asked for.
fn has_no_burst(got: &[u64], fps: u64) -> bool {
    (1..=30).all(|n| {
        got.windows(n + 2)
            .all(|w| (w[n + 1] - w[0]) * fps >= n as u64 * 1_000_000)
    })
}

#[test]
fn a_late_frame_does_not_move_the_next_slot() {
    let drone = Drone::new(1, 1);
    drone.shared.lock().pace.next = 20_000_000;
    let times = [
        20_999_000, 21_000_000, 21_750_000, 22_000_000, 22_999_999, 23_000_000,
    ];
    let got: Vec<_> = times.iter().filter_map(|t| frame_at(&drone, *t)).collect();
    assert!(got.len() == 4 && has_no_burst(&got, 1), "{got:?}");
}

#[test]
fn fifty_frames_a_second_with_jitter_become_thirty() {
    let drone = Drone::new(1, 30);
    let mut seed = 12345u32;
    let mut got = vec![];
    for i in 0..500 {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        got.extend(frame_at(
            &drone,
            100_000_000 + i * 20_000 + u64::from(seed >> 16) % 4001,
        ));
    }
    assert!(
        has_no_burst(&got, 30) && (298..=301).contains(&got.len()),
        "{}",
        got.len()
    );
}

#[test]
fn a_source_that_hits_every_slot_has_no_burst() {
    let drone = Drone::new(1, 30);
    drone.shared.lock().pace.next = 200_000_000;
    let late = 200_000_000 + drone.shared.lock().pace.period - 1;
    let mut got: Vec<_> = frame_at(&drone, late).into_iter().collect();
    for _ in 0..40 {
        let next = drone.shared.lock().pace.next;
        got.extend(frame_at(&drone, next));
    }
    assert!(got.len() == 41 && has_no_burst(&got, 30));
}

#[test]
fn a_frame_that_comes_to_nothing_leaves_its_slot() {
    let drone = Drone::new(1, 1);
    let mut other = picture(4, 4);
    if let What::Picture(p) = &mut other.what {
        p.format = NV12 + 1;
    }
    drone.came_at(&other, 300_000_000);
    drone.came_at(
        &Fake {
            reachable: false,
            ..picture(4, 4)
        },
        300_000_001,
    );
    assert!(newest(&drone).is_none());
    assert_eq!(frame_at(&drone, 300_000_002), Some(300_000_002));
    assert_eq!(frame_at(&drone, 300_000_003), None);
    let counters = drone.counters();
    assert_eq!((counters.came, counters.dropped), (4, 2));
}

#[test]
fn rows_and_colours_are_picked_without_the_gaps() {
    let whole = Drone::new(1, 30);
    whole.came_at(&picture(4, 4), 1);
    let unit = newest(&whole).unwrap();
    let light = [0, 1, 2, 3, 16, 17, 18, 19, 32, 33, 34, 35, 48, 49, 50, 51];
    assert_eq!((unit.size, &unit.data[..16]), (Some((4, 4)), &light[..]));
    assert_eq!(unit.data[16..], [100, 101, 102, 103, 116, 117, 118, 119]);
    let half = Drone::new(2, 30);
    half.came_at(&picture(8, 8), 1);
    let unit = newest(&half).unwrap();
    assert_eq!(unit.size, Some((4, 4)));
    assert_eq!(unit.data[..8], [0, 2, 4, 6, 32, 34, 36, 38]);
    // a colour is two bytes, and they stay together
    assert_eq!(unit.data[16..], [100, 101, 104, 105, 132, 133, 136, 137]);
}

#[test]
fn what_does_not_fit_is_not_read() {
    let good = Picture {
        format: NV12,
        width: 8,
        height: 8,
        stride: 8,
        uv_stride: 8,
        uv_at: 64,
    };
    assert!(fits(&good, 4));
    let bad = [
        Picture { width: 7, ..good },
        Picture { height: 6, ..good },
        Picture {
            width: SIDE_MAX + 2,
            stride: 9000,
            uv_stride: 9000,
            uv_at: 90_000,
            ..good
        },
        Picture { stride: 6, ..good },
        Picture {
            uv_stride: 6,
            ..good
        },
        Picture { uv_at: 63, ..good },
        Picture {
            width: 4096,
            height: 4096,
            stride: 4096,
            uv_stride: 4096,
            uv_at: 4096 * 4096,
            ..good
        },
    ];
    for p in bad {
        assert!(!fits(&p, 4), "{p:?}");
    }
}

#[test]
fn only_the_newest_waits() {
    let drone = Drone::new(1, 30);
    drone.came_at(&picture(4, 4), 1_000_000);
    drone.came_at(&picture(4, 4), 2_000_000);
    assert_eq!(drone.counters().dropped, 1);
    assert_eq!(newest(&drone).unwrap().at, 2_000_000);
    assert!(newest(&drone).is_none());
}

/// Counts the channels; the one with this number has a picture.
struct Service2(usize, usize, std::sync::Arc<Drone>);

impl Service for Service2 {
    fn receive(&mut self, _: &Channel) -> Result<(), String> {
        self.0 += 1;
        if self.0 == self.1 {
            self.2.came(&picture(8, 8));
        }
        Ok(())
    }
}

fn quick() -> std::sync::Arc<Drone> {
    Drone {
        first_wait: Duration::from_millis(300),
        ..Drone::new(2, 30)
    }
    .into()
}

#[test]
fn it_looks_on_both_channels() {
    let drone = quick();
    let mut second = Service2(0, 2, drone.clone());
    assert_eq!(
        drone.find(&mut second, &Stop::default()).unwrap().size,
        Some((4, 4))
    );
    let mut none = Service2(0, 0, drone.clone());
    assert!(drone
        .find(&mut none, &Stop::default())
        .err()
        .unwrap()
        .starts_with("No video"));
    assert_eq!(none.0, 2);
}

#[test]
fn a_stop_ends_the_look_at_once() {
    let drone = quick();
    let stop = Stop::default();
    let mut none = Service2(0, 0, drone.clone());
    std::thread::scope(|threads| {
        threads.spawn(|| {
            std::thread::sleep(Duration::from_millis(100));
            stop.set("over");
        });
        assert_eq!(drone.find(&mut none, &stop).err().unwrap(), "over");
    });
    assert_eq!(none.0, 1);
}
