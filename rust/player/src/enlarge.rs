//! How large a recording is shown: a picture smaller than the display as large as fits. The goggles' 2D engine does it
//! (edge/src/engine.rs).

pub const PANEL_W: i32 = 1920;
pub const PANEL_H: i32 = 1080;
/// open_ofdm: the engine's widths
const STEP: i32 = 16;
/// In percent
const WORTH: i32 = 5;

/// `wide`:`high` is the shape of one of its pixels, 0: square. The same size: nothing is to be done
pub fn fit(w: i32, h: i32, (wide, high): (i32, i32)) -> (i32, i32) {
    let as_it_is = (w, h);
    if w <= 0 || h <= 0 || w > PANEL_W || h > PANEL_H || w % STEP != 0 || h % 2 != 0 {
        return as_it_is;
    }
    let (x, y) = stretched(w, h, (wide, high));
    let (panel_w, panel_h) = (i64::from(PANEL_W), i64::from(PANEL_H));
    let (to_w, to_h) = if x * panel_h >= y * panel_w {
        (PANEL_W, ((panel_w * y / x + 1) / 2 * 2) as i32)
    } else {
        (((panel_h * x / y + i64::from(STEP / 2)) / i64::from(STEP)) as i32 * STEP, PANEL_H)
    };
    // it would have to become smaller
    if to_w < w || to_h < h || to_w > PANEL_W {
        return as_it_is;
    }
    let little = |to: i32, from: i32| to * 100 < from * (100 + WORTH);
    if little(to_w, w) && little(to_h, h) {
        as_it_is
    } else {
        (to_w, to_h)
    }
}

/// Its sides with square pixels, in some unit. A shape that is nonsense is square
pub fn stretched(w: i32, h: i32, (wide, high): (i32, i32)) -> (i64, i64) {
    let (wide, high) = (i64::from(wide), i64::from(high));
    let (wide, high) = if wide <= 0 || high <= 0 || wide > 3 * high || high > 3 * wide { (1, 1) } else { (wide, high) };
    (i64::from(w) * wide, i64::from(h) * high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_large_as_fits() {
        let same = [
            (1920, 1080, 0, 0),
            (1440, 1080, 1, 1),
            (608, 1080, 0, 0),
            (1080, 1920, 0, 0),
            // not worth it; not a width for the engine
            (1904, 1072, 0, 0),
            (1916, 1076, 0, 0),
            (1000, 500, 0, 0),
            (1920, 1080, 4, 3),
            (0, 0, 0, 0),
        ];
        for (w, h, wide, high) in same {
            assert_eq!(fit(w, h, (wide, high)), (w, h));
        }
        let larger = [
            (1280, 720, 1, 1, 1920, 1080),
            (960, 540, 0, 0, 1920, 1080),
            (640, 360, 0, 0, 1920, 1080),
            // 4:3 stays 4:3
            (960, 720, 1, 1, 1440, 1080),
            (640, 480, 0, 0, 1440, 1080),
            // pixels that are not square
            (1440, 1080, 4, 3, 1920, 1080),
            (720, 576, 16, 15, 1440, 1080),
            (720, 480, 8, 9, 1440, 1080),
            (720, 576, 64, 45, 1920, 1080),
            (1280, 544, 0, 0, 1920, 816),
            (1280, 720, 1000, 1, 1920, 1080),
            (1280, 720, -1, 5, 1920, 1080),
        ];
        for (w, h, wide, high, to_w, to_h) in larger {
            assert_eq!(fit(w, h, (wide, high)), (to_w, to_h), "{w} x {h}, {wide}:{high}");
        }
    }
}
