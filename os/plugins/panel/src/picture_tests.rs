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
