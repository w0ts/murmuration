//! A drawn background without its colour steps: a picture (PPM) in, the same one out, see smooth.sh.   smooth < <file> > <file>
//!
//! The first JPEGs of Aurora and Stars had one colour for each 8x8 pixels of the dark sky, so the edge of each next brightness was seen.
//! Each pixel becomes the middle of those near it where that is only a step or two away: the steps become a slope, and stars, rays and
//! edges stay as they are. Then it gets the same grain as the computed skies (still.rs).

use std::io::{Error, Read, Write};

use home_flock::sky::{GRAIN, HEIGHT, WIDTH};

/// So far away, and each of so many pixels, the narrow one first: the steps are blocks of 8, and in a cloud there is no room for the wide
/// one. The pixel itself is one of them
const NEAR: [(i32, usize); 2] = [(16, 2), (64, 4)];
/// What differs by more is a star, or beside one: it does not count
const STAR: f32 = 12.0;
/// Up to so far from the middle it is a step, and from there on it is something in the picture
const STEP: (f32, f32) = (1.0, 2.5);

type Colour = [f32; 3];

/// The three numbers after "P6", and where the pixels begin
fn head(all: &[u8]) -> Option<([usize; 3], usize)> {
    let mut at = all.strip_prefix(b"P6").map(|_| 2)?;
    let mut numbers = [0; 3];
    for n in &mut numbers {
        at += all[at..].iter().position(|b| !b.is_ascii_whitespace())?;
        let end = at + all[at..].iter().position(u8::is_ascii_whitespace)?;
        *n = std::str::from_utf8(&all[at..end]).ok()?.parse().ok()?;
        at = end;
    }
    Some((numbers, at + 1))
}

/// Which places near a pixel count, and how much
fn near((far, each): (i32, usize)) -> Vec<(i32, i32, f32)> {
    let steps = || (-far..=far).step_by(each);
    let all = steps().flat_map(|y| steps().map(move |x| (x, y, 1.0 - (x * x + y * y) as f32 / (far * far) as f32)));
    all.filter(|(_, _, much)| *much > 0.0).collect()
}

/// `is`: what the narrower one has made of it
fn smooth(px: &[Colour], is: Colour, near: &[(i32, i32, f32)], (x, y): (usize, usize)) -> Colour {
    let own = px[y * WIDTH + x];
    let (mut sums, mut much) = ([0.0f32; 3], 0.0f32);
    for (dx, dy, weight) in near {
        let (x, y) = (x as i32 + dx, y as i32 + dy);
        if !(0..WIDTH as i32).contains(&x) || !(0..HEIGHT as i32).contains(&y) {
            continue;
        }
        let other = px[y as usize * WIDTH + x as usize];
        if (0..3).all(|c| (other[c] - own[c]).abs() <= STAR) {
            (0..3).for_each(|c| sums[c] += other[c] * weight);
            much += weight;
        }
    }
    let middle = sums.map(|sum| sum / much);
    let apart = (0..3).map(|c| (middle[c] - is[c]).abs()).fold(0.0, f32::max);
    let part = ((STEP.1 - apart) / (STEP.1 - STEP.0)).clamp(0.0, 1.0);
    std::array::from_fn(|c| is[c] + (middle[c] - is[c]) * part)
}

fn main() -> Result<(), Error> {
    let mut all = Vec::new();
    std::io::stdin().lock().read_to_end(&mut all)?;
    let from = head(&all).filter(|(n, at)| *n == [WIDTH, HEIGHT, 255] && all.len() - at == WIDTH * HEIGHT * 3).map(|(_, at)| at);
    let from = from.ok_or_else(|| Error::other(format!("no PPM of {WIDTH} x {HEIGHT}")))?;
    let px: Vec<Colour> = all[from..].chunks_exact(3).map(|p| [p[0], p[1], p[2]].map(f32::from)).collect();
    let near = NEAR.map(near);
    let mut rgb = Vec::with_capacity(WIDTH * HEIGHT * 3);
    for at in 0..WIDTH * HEIGHT {
        let colour = near.iter().fold(px[at], |is, near| smooth(&px, is, near, (at % WIDTH, at / WIDTH)));
        let grain = i32::from(GRAIN[at / WIDTH & 3][at % WIDTH & 3]) - 128;
        for (c, grain) in colour.into_iter().zip([grain, grain, -grain]) {
            rgb.push((((c * 256.0) as i32 + 2 * grain + 128) >> 8).clamp(0, 255) as u8);
        }
    }
    let mut out = std::io::stdout().lock();
    write!(out, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    out.write_all(&rgb)?;
    out.flush()
}
