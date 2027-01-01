//! The sky of one of Home's looks, or its plain ground, as a picture (PPM) for DJI's screen: see stills.sh.   still <look> > <file>
//!
//! A JPEG loses the fine grain of the sky, and steps would be seen instead. So it has twice the grain here, which is still there
//! afterwards, and blue has it the other way round: then the colours have a grain, too, and not only the brightness.

use std::io::{Error, Write};

use home_flock::sky::{look, Sky, GRAIN, HEIGHT, WIDTH};
use home_flock::theme::BACK;

/// DJI's screen saver wants one that is wider than the screen
const WIDE: usize = 2304;

fn main() -> Result<(), Error> {
    let name = std::env::args().nth(1).unwrap_or_default();
    match name.as_str() {
        "Plain" => written(WIDTH, &plain(WIDTH)),
        "Plain wide" => written(WIDE, &plain(WIDE)),
        _ => written(WIDTH, &sky(&name)?),
    }
}

fn plain(wide: usize) -> Vec<u8> {
    BACK.to_be_bytes()[1..].repeat(wide * HEIGHT)
}

fn sky(name: &str) -> Result<Vec<u8>, Error> {
    let look = look(name).ok_or_else(|| Error::other(format!("no such look: {name}")))?;
    let sky = Sky::new(look);
    let mut rgb = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for (x, y) in (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y))) {
        // from -128 to 128, of 256ths; its middle is 0
        let grain = i32::from(GRAIN[y & 3][x & 3]) - 128;
        for (c, grain) in sky.colour(x, y).into_iter().zip([grain, grain, -grain]) {
            rgb.push(((i32::from(c) + 2 * grain + 128) >> 8).clamp(0, 255) as u8);
        }
    }
    Ok(rgb)
}

fn written(wide: usize, rgb: &[u8]) -> Result<(), Error> {
    let mut out = std::io::stdout().lock();
    write!(out, "P6\n{wide} {HEIGHT}\n255\n")?;
    out.write_all(rgb)?;
    out.flush()
}
