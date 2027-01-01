use std::fs;
use std::path::PathBuf;

use super::*;
use crate::display::tests::{PLANES, REGISTERS};
use crate::display::{planes, BT709};

const AT: u64 = 0x0100_0000;

/// `/` with the display's texts and a memory that has this brightness in each row, and no colour.
fn goggles(name: &str, list: &str, row: &dyn Fn(usize) -> u8) -> PathBuf {
    use std::os::unix::fs::FileExt;
    let root = std::env::temp_dir().join(format!("tg-still-{}-{name}", std::process::id()));
    fs::create_dir_all(root.join("proc/display")).unwrap();
    fs::create_dir_all(root.join("dev")).unwrap();
    fs::write(
        root.join("proc/display/plane"),
        list.replace("0x23554000", "0x1000000"),
    )
    .unwrap();
    fs::write(root.join("proc/display/regcfg"), REGISTERS).unwrap();
    let memory = fs::File::create(root.join("dev/mem")).unwrap();
    let light: Vec<u8> = (0..1280 * 720).map(|i| row(i % 1280)).collect();
    for (y, line) in light.chunks(1280).enumerate() {
        memory.write_all_at(line, AT + y as u64 * 1792).unwrap();
    }
    memory
        .write_all_at(&vec![128; 1792 * 360], AT + 1792 * 720)
        .unwrap();
    root
}

#[test]
fn a_photo_is_the_video_alone_as_it_is_in_the_middle_of_16_to_9() {
    // white on its left half, black on its right one; 1132 of its 1280 columns are shown
    let root = goggles("one", PLANES, &|x| if x < 566 { 235 } else { 16 });
    let still = Panel::open(&root).unwrap().still().unwrap();
    assert_eq!(
        (still.w, still.h, still.pixels.len()),
        (1280, 720, 1280 * 720)
    );
    let row = &still.pixels[300 * 1280..][..1280];
    assert_eq!((row[73], row[74], row[639]), (0, 0xffff, 0xffff));
    assert_eq!((still.tries, still.newer), (1, 0));
    assert!(still.all >= still.took);
    assert_eq!((row[640], row[1205], row[1279]), (0, 0, 0));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn without_a_video_there_is_none() {
    for (name, list) in [
        ("none", String::new()),
        ("other", PLANES.replacen("yuv420sp-8", "argb8888", 1)),
        ("off", PLANES.replacen("phy: 0x23554000", "phy: 0x0", 1)),
    ] {
        let root = goggles(name, &list, &|_| 90);
        assert!(Panel::open(&root).unwrap().still().is_err(), "{name}");
        fs::remove_dir_all(root).unwrap();
    }
}

#[test]
fn one_that_was_written_over_meanwhile_is_not_taken() {
    let of = |at: &str, count: Option<u64>| {
        let said = count.map_or(String::new(), |n| {
            format!("\n\t\t           frame cnt: {n}, in queue: 0")
        });
        let mut all = planes(&PLANES.replacen("phy: 0x23554000", &format!("phy: {at}{said}"), 1));
        all.retain(|p| p.id == VIDEO);
        all
    };
    let first = of("0x23554000", Some(40));
    assert_eq!(newer(&first, &first), Some(0));
    assert_eq!(newer(&first, &of("0x24000000", Some(43))), Some(3));
    assert_eq!(newer(&first, &of("0x23554000", Some(2))), None);
    // a display that does not count
    let plain = of("0x23554000", None);
    assert_eq!(newer(&plain, &plain), Some(0));
    assert_eq!(newer(&plain, &of("0x24000000", None)), None);
    assert_eq!(newer(&first, &[]), None);
}

/// 200 rows from an odd one on, in a memory where each byte tells its place.
struct Places;

impl Memory for Places {
    fn read(&self, into: &mut [u8], at: u64) -> io::Result<()> {
        let of = |i: usize| ((at + i as u64) % 251) as u8;
        into.iter_mut().enumerate().for_each(|(i, b)| *b = of(i));
        Ok(())
    }
}

fn layer() -> Layer {
    Layer {
        kind: Kind::Video,
        at: 1000,
        stride: 64,
        colour: 64 * 400,
        crop: (0, 11),
        size: (64, 200),
        place: (0, 0),
        alpha: None,
    }
}

#[test]
fn the_copy_has_all_rows_that_are_read_and_no_others() {
    let (copy, n) = copy_rows(&Places, &layer(), || Ok(Some(0)))
        .unwrap()
        .unwrap();
    assert_eq!(n, 0);
    for (row, rows) in [(10, 8), (10, 201), (210, 1), (405, 100), (505, 1)] {
        let (at, mut is, mut wanted) = (1000 + row * 64, vec![0; rows * 64], vec![0; rows * 64]);
        copy.read(&mut is, at).unwrap();
        Places.read(&mut wanted, at).unwrap();
        assert!(is == wanted, "{row}");
    }
    let mut row = [0; 64];
    for other in [0, 9, 211, 404, 506] {
        assert!(copy.read(&mut row, 1000 + other * 64).is_err(), "{other}");
    }
}

#[test]
fn a_copy_ends_when_the_cameras_have_gone_on() {
    // after so many pieces of the five the first and the second newer picture is there
    let copied = |first: usize, second: usize| {
        let mut looks = 0;
        let done = copy_rows(&Places, &layer(), || {
            looks += 1;
            Ok(Some(u64::from(looks >= first) + u64::from(looks >= second)))
        });
        (done.unwrap().map(|(_, n)| n), looks)
    };
    assert_eq!(copied(9, 9), (Some(0), 5));
    assert_eq!(copied(5, 9), (Some(1), 5));
    assert_eq!(copied(1, 2), (None, 2), "the rest is not read");
    assert!(copy_rows(&Places, &layer(), || Ok(None)).unwrap().is_none());
}

#[test]
fn the_best_of_a_few_tries() {
    let of = |all: &[Option<u64>]| {
        let mut n = 0;
        best(|| {
            n += 1;
            Ok(all[n - 1].map(|newer| (n, newer)))
        })
        .ok()
    };
    assert_eq!(of(&[None, Some(1), Some(0)]), Some((3, 0, 3)));
    assert_eq!(of(&[None, Some(1), None, Some(1)]), Some((2, 1, 2)));
    assert_eq!(of(&[None; TRIES]), None);
}

#[test]
fn every_size_gets_a_whole_16_to_9() {
    for (w, h) in [
        (1280, 720),
        (1132, 720),
        (922, 720),
        (1920, 1080),
        (1378, 1080),
        (640, 360),
    ] {
        let layer = Layer {
            kind: Kind::Video,
            at: AT,
            stride: 2048,
            colour: 0,
            crop: (0, 0),
            size: (w, h),
            place: (300, 7),
            alpha: None,
        };
        let all = wide(
            &layer,
            &Screen {
                w: 1920,
                h: 1080,
                layers: vec![],
                matrix: BT709,
            },
        );
        assert_eq!(
            (all.w * 9, all.h >= h, all.w >= w),
            (all.h * 16, true, true)
        );
        let place = all.layers[0].place;
        assert!(place.0 + w <= all.w && place.1 + h <= all.h, "{w}x{h}");
    }
}
