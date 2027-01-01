use super::*;

const BLACK_WHITE: Matrix = Matrix {
    m: [1024, 0, 0, 1024, 0, 0, 1024, 0, 0],
    off: (0, 128),
};

fn file(name: &str, bytes: &[u8]) -> File {
    let path = std::env::temp_dir().join(format!("tg-live-{}-{name}", std::process::id()));
    std::fs::write(&path, bytes).unwrap();
    let file = File::open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    file
}

fn layer(kind: Kind, at: u64, size: (usize, usize), stride: usize) -> Layer {
    Layer {
        kind,
        at,
        stride,
        colour: (stride * size.1) as u64,
        crop: (0, 0),
        size,
        place: (0, 0),
        alpha: (kind != Kind::Clear).then_some(255),
    }
}

fn paint(memory: &File, layers: Vec<Layer>, (w, h): (usize, usize), scale: usize) -> Picture {
    let screen = Screen {
        w,
        h,
        layers,
        matrix: BLACK_WHITE,
    };
    Painter::default().paint(memory, &screen, scale).unwrap()
}

#[test]
fn four_points_become_one() {
    // 4x4 points in rows of 6: what is outside is never seen
    let light = [10, 20, 30, 40, 99, 99].repeat(4);
    let memory = file("four", &[light, vec![128; 12]].concat());
    let picture = paint(&memory, vec![layer(Kind::Video, 0, (4, 4), 6)], (4, 4), 2);
    assert_eq!((picture.w, picture.h), (2, 2));
    assert_eq!(picture.strips, [[15, 35, 15, 35, 128, 128]]);
}

#[test]
fn a_clear_point_shows_what_is_under_it() {
    let light = vec![100; 16];
    // white, at an opacity of its own
    let above: Vec<u8> = [0, 255, 0, 255]
        .iter()
        .flat_map(|a| [255, 255, 255, *a])
        .collect();
    let memory = file("clear", &[light, vec![128; 8], above.repeat(4)].concat());
    let layers = vec![
        layer(Kind::Video, 0, (4, 4), 4),
        layer(Kind::Clear, 24, (4, 4), 16),
    ];
    let whole = paint(&memory, layers.clone(), (4, 4), 1);
    assert_eq!(whole.strips[0][..4], [100, 255, 100, 255]);
    assert_eq!(paint(&memory, layers, (4, 4), 2).strips[0][..2], [178, 178]);
}

/// Colour and opacity of what lies over the video, one above the other in one picture
#[test]
fn what_lies_over_the_video_is_apart_with_its_opacity() {
    let point = |light: u8, a: u8| [light, light, light, a];
    // 4x4 points: clear, half and solid, and a second layer over the last
    let row = [point(9, 0), point(9, 0), point(200, 128), point(200, 128)].concat();
    let next = [point(100, 255), point(100, 255), point(50, 0), point(50, 0)].concat();
    let first = [row.clone(), row, next.clone(), next].concat();
    let half = [point(0, 0), point(0, 0), point(80, 255), point(80, 255)].concat();
    let above = [point(0, 0).repeat(8), half.repeat(2)].concat();
    let memory = file("over", &[first, above].concat());
    let screen = |layers| Screen {
        w: 4,
        h: 4,
        layers,
        matrix: BLACK_WHITE,
    };
    let clear = |at| layer(Kind::Clear, at, (4, 4), 16);
    let mut painter = Painter::default();
    let over = painter.over(&memory, &screen(vec![clear(0), clear(64)]), 2);
    let over = over.unwrap();
    assert_eq!((over.w, over.h, over.strips.len()), (2, 2, 1));
    let strip = &over.strips[0];
    assert_eq!(strip.len(), 2 * 2 * STRIP * 3 / 2, "always whole");
    // its colour is as strong as its opacity: over black
    assert_eq!(strip[..4], [0, 100, 100, 80]);
    assert_eq!(strip[2 * STRIP..][..4], [0, 128, 255, 255]);
    // nothing in it: nothing to pack
    let empty = file("nothing", &point(77, 0).repeat(16));
    for layers in [vec![clear(0)], vec![]] {
        let over = painter.over(&empty, &screen(layers), 2).unwrap();
        assert_eq!(over.strips, [[0u8; 0]]);
    }
}

/// Laid over the video again it is what the panel shows, but for the rounding
#[test]
fn both_parts_together_are_the_whole() {
    let video: Vec<u8> = (0..64 * 64).map(|i| (i % 64 * 3 + 20) as u8).collect();
    let point = |i: u32| {
        let light = (i % 251) as u8;
        [light, light, light, (i / 64 * 4) as u8]
    };
    let menu: Vec<u8> = (0..64 * 64).flat_map(point).collect();
    let memory = file("both", &[video, vec![128; 64 * 32], menu].concat());
    let under = layer(Kind::Video, 0, (64, 64), 64);
    let menus = layer(Kind::Clear, 64 * 96, (64, 64), 256);
    let all = vec![under.clone(), menus.clone()];
    let whole = paint(&memory, all, (64, 64), 2);
    let video = paint(&memory, vec![under], (64, 64), 2);
    let screen = Screen {
        w: 64,
        h: 64,
        layers: vec![menus],
        matrix: BLACK_WHITE,
    };
    let over = Painter::default().over(&memory, &screen, 2).unwrap();
    let of = |strip: &[u8], at: usize| i32::from(strip[at]);
    for i in 0..32 * 32 {
        let opacity = of(&over.strips[0], 32 * STRIP + i);
        let laid = of(&over.strips[0], i) + of(&video.strips[0], i) * (255 - opacity) / 255;
        let whole = of(&whole.strips[0], i);
        assert!((laid - whole).abs() <= 3, "{i}: {laid}, {whole}");
    }
}

#[test]
fn colours_stay_what_they_are() {
    let red = [0, 0, 255, 0].repeat(16);
    let memory = file("red", &red);
    let picture = paint(&memory, vec![layer(Kind::Solid, 0, (4, 4), 16)], (4, 4), 2);
    let strip = &picture.strips[0];
    assert!(
        (75..=78).contains(&strip[0]) && strip[4] < 90 && strip[5] > 250,
        "{strip:?}"
    );
}

#[test]
fn a_layer_is_drawn_at_its_place_and_only_its_part() {
    let light: Vec<u8> = (0..64).collect();
    let memory = file("part", &[light, vec![128; 32]].concat());
    let part = Layer {
        crop: (2, 2),
        size: (4, 4),
        place: (4, 100),
        ..layer(Kind::Video, 0, (8, 8), 8)
    };
    let picture = paint(&memory, vec![part], (12, 144), 1);
    assert_eq!(picture.strips.len(), 3);
    assert!(picture.strips[1][..12 * 48].iter().all(|p| *p == 0));
    let row = &picture.strips[2][5 * 12..6 * 12];
    assert_eq!(row, [0, 0, 0, 0, 26, 27, 28, 29, 0, 0, 0, 0]);
    assert!(picture.strips[2][8 * 12..48 * 12].iter().all(|p| *p == 0));
}

#[test]
fn all_places_and_sizes_stay_inside() {
    let memory = file("inside", &vec![9; 1 << 14]);
    for kind in [Kind::Video, Kind::Clear, Kind::Solid] {
        for n in 0..4000usize {
            let of = |by: usize, most: usize| n / by % most;
            let crop = (of(1, 5), of(5, 5));
            let one = Layer {
                crop,
                size: (1 + of(3, 30), 1 + of(7, 30)),
                place: (of(11, 40), of(13, 50)),
                ..layer(kind, 0, (35, 35), 35 * 4)
            };
            paint(&memory, vec![one.clone()], (32, 44), 2);
            paint(&memory, vec![one], (32, 44), 1);
        }
    }
}
