//! The evening behind the pages, and a flock in it. Every colour is computed: there is no picture.
//!
//! The page is drawn once, on the sky. For the next picture of the flock only what its birds covered is put back, and the birds are
//! drawn anew. A pixel that is not the sky's, a letter or a tile, is left as it is, or gets as much less as the tile lets through.
//! All of that goes by lines of the processor's memory, 16 pixels each, from the top left to the bottom right: on the goggles waiting
//! for the memory costs more than the drawing.

use crate::flock::{sine, Flock};

pub const WIDTH: usize = 1920;
pub const HEIGHT: usize = 1080;

type Rgb = [u8; 3];

#[derive(Debug, PartialEq)]
pub struct Look {
    pub name: &'static str,
    /// From the top: how far down, of 100, and its colour
    sky: &'static [(u8, Rgb)],
    /// The light at the horizon: its middle and its size, of 100, its colour, and how strong, of 100
    glow: ([i16; 4], Rgb, u8),
    /// Percent of that light behind a page
    dim: u8,
    bird: Rgb,
    /// How much a bird covers, of 255, and how much less light a single one has
    limit: u8,
    weight: u8,
    /// So many times `SHUTTER` of its way are seen, as with an open shutter. 0: points
    trail: u8,
}

pub static LOOKS: [Look; 3] = [
    Look {
        name: "Dusk",
        sky: &[(0, [6, 10, 21]), (45, [13, 21, 38]), (78, [26, 36, 60]), (100, [46, 48, 72])],
        glow: ([60, 112, 60, 24], [176, 122, 92], 26),
        dim: 85,
        bird: [195, 208, 238],
        limit: 200,
        weight: 150,
        trail: 0,
    },
    Look {
        name: "Last light",
        sky: &[(0, [43, 52, 70]), (45, [74, 82, 101]), (80, [102, 95, 112]), (100, [123, 102, 104])],
        glow: ([72, 102, 45, 30], [217, 164, 124], 26),
        dim: 38,
        bird: [5, 6, 10],
        limit: 240,
        weight: 230,
        trail: 0,
    },
    Look {
        name: "Long exposure",
        sky: &[(0, [9, 10, 18]), (60, [16, 17, 30]), (100, [22, 24, 42])],
        glow: ([50, 50, 50, 50], [46, 52, 108], 10),
        dim: 100,
        bird: [185, 192, 245],
        limit: 210,
        weight: 62,
        trail: 10,
    },
];

pub fn look(name: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.name == name)
}

fn light(c: u8) -> f32 {
    let c = f32::from(c) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Of the table from light to what the screen takes: up to half of the most light, no sky here has more
const SHADES: usize = 2048;
/// Hides the steps of a dark sky
const GRAIN: [[u16; 4]; 4] = [[8, 136, 40, 168], [200, 72, 232, 104], [56, 184, 24, 152], [248, 120, 216, 88]];
/// Pixels with one colour before the grain
const BLOCK: usize = 8;

pub struct Sky {
    pub look: &'static Look,
    shades: Vec<u16>,
    rows: Vec<[f32; 3]>,
    across: Vec<f32>,
    down: Vec<f32>,
    glow: [f32; 3],
}

impl Sky {
    pub fn new(look: &'static Look) -> Self {
        let shades = (0..=SHADES + 1).map(|i| {
            let c = i as f32 / (2 * SHADES) as f32;
            let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0 * 256.0) as u16
        });
        let scale = f32::from(look.dim) / 100.0 * (2 * SHADES) as f32;
        let rows = (0..HEIGHT).map(|y| {
            let at = y as f32 * 100.0 / (HEIGHT - 1) as f32;
            let i = look.sky.iter().skip(1).position(|s| at <= f32::from(s.0)).unwrap_or(look.sky.len() - 2);
            let (a, b) = (&look.sky[i], &look.sky[i + 1]);
            let part = (at - f32::from(a.0)) / f32::from(b.0 - a.0);
            std::array::from_fn(|c| {
                let mixed = f32::from(a.1[c]) * (1.0 - part) + f32::from(b.1[c]) * part;
                let (low, up) = (light(mixed as u8), light(mixed as u8 + 1));
                (low + (up - low) * mixed.fract()) * scale
            })
        });
        let (place, colour, strong) = &look.glow;
        let bell = |at: f32, middle: i16, wide: i16| {
            let d = (at - f32::from(middle)) / f32::from(wide);
            (-d * d).exp()
        };
        Self {
            look,
            shades: shades.collect(),
            rows: rows.collect(),
            across: (0..WIDTH / BLOCK).map(|i| bell((i * BLOCK + BLOCK / 2) as f32 * 100.0 / WIDTH as f32, place[0], place[2])).collect(),
            down: (0..HEIGHT).map(|y| bell(y as f32 * 100.0 / HEIGHT as f32, place[1], place[3])).collect(),
            glow: colour.map(|c| light(c) * f32::from(*strong) / 100.0 * scale),
        }
    }

    /// 8 bits and 8 more for the grain
    fn block(&self, i: usize, y: usize) -> [u16; 3] {
        let (row, g) = (&self.rows[y], self.across[i] * self.down[y]);
        std::array::from_fn(|c| {
            let light = (row[c] + self.glow[c] * g).min(SHADES as f32);
            let (a, b) = (self.shades[light as usize], self.shades[light as usize + 1]);
            a + (f32::from(b - a) * light.fract()) as u16
        })
    }

    fn grain(c: [u16; 3], x: usize, y: usize) -> u32 {
        let g = GRAIN[y & 3][x & 3];
        let one = |c: u16| u32::from(c.saturating_add(g) >> 8);
        0xff00_0000 | one(c[0]) << 16 | one(c[1]) << 8 | one(c[2])
    }

    pub fn pixel(&self, x: usize, y: usize) -> u32 {
        Self::grain(self.block(x / BLOCK, y), x, y)
    }

    /// The whole canvas
    pub fn fill(&self, px: &mut [u32]) {
        for (y, row) in px.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate().take(HEIGHT) {
            for (i, block) in row.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate() {
                let c = self.block(i, y);
                let four: [u32; 4] = std::array::from_fn(|x| Self::grain(c, x, y));
                block[..4].copy_from_slice(&four);
                block[4..].copy_from_slice(&four);
            }
        }
    }
}

/// Of the screen: left, top, right, bottom
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
}

impl Bounds {
    pub const NONE: Self = Self { x0: usize::MAX, y0: usize::MAX, x1: 0, y1: 0 };
    pub fn is_empty(&self) -> bool {
        self.x1 <= self.x0 || self.y1 <= self.y0
    }
    pub fn with(self, o: Self) -> Self {
        Self { x0: self.x0.min(o.x0), y0: self.y0.min(o.y0), x1: self.x1.max(o.x1), y1: self.y1.max(o.y1) }
    }
}

/// A point's light on 4 x 4 pixels, for where it lies between them, in quarters, and for three sizes
type Points = [[[[u8; 16]; 4]; 4]; 3];

fn points(weight: u8) -> Points {
    std::array::from_fn(|size| {
        let radius = [0.62f32, 0.8, 1.02][size];
        let light = f32::from(weight) * [0.72, 1.0, 1.3][size];
        std::array::from_fn(|fy| {
            std::array::from_fn(|fx| {
                std::array::from_fn(|i| {
                    let (dx, dy) = ((i % 4) as f32 - 1.0 - fx as f32 / 4.0, (i / 4) as f32 - 1.0 - fy as f32 / 4.0);
                    (light * (-(dx * dx + dy * dy) / (2.0 * radius * radius)).exp()).min(255.0) as u8
                })
            })
        })
    })
}

/// Seconds between two places that a trail goes through, however many pictures there are
const SHUTTER: f32 = 0.066;

/// Pixels that are fetched from memory together
const LINE: usize = 16;
const ACROSS: usize = WIDTH / LINE;
const ALL_LINES: usize = ACROSS * HEIGHT;
/// A bit for each line of the canvas
pub type Lines = [u64; ALL_LINES / 64];

fn mark(lines: &mut Lines, line: usize) {
    lines[line / 64] |= 1 << (line % 64);
}

/// How much of a bird is seen on a line of the page: the same all along, in 256ths and one more. Or not looked at yet; or from here on
/// it differs, and this is where in `mixed` that is
const UNSEEN: u16 = 0;
const MIXED: u16 = 258;
/// So many of those are kept. Of more it is looked at each time
const MIXED_MOST: usize = 16_384;

/// Metres from the eye to the middle of the flock
const AWAY: f32 = 140.0;

pub struct Painter {
    cover: Vec<u8>,
    /// The lines with birds on them, and the page below, in their order. And of the picture before
    now: Box<Lines>,
    under: Vec<[u32; LINE]>,
    before: Box<Lines>,
    under_before: Vec<[u32; LINE]>,
    /// Of each line of this page, as `UNSEEN` says
    lets: Vec<u16>,
    mixed: Vec<[u16; LINE]>,
    area: Bounds,
    points: Points,
    parts: Vec<u8>,
    /// Where each bird was and is, in sixteenths of a pixel. Only for a trail
    was: Vec<[i16; 2]>,
    birds: usize,
    kept: usize,
    /// The place that they are at now, and for how long already
    next: usize,
    open: f32,
    /// The eye follows slowly
    eye: Option<[f32; 3]>,
    time: f32,
}

impl Painter {
    pub fn new(look: &Look) -> Self {
        let parts = (0..256).map(|c| (f32::from(look.limit) * (1.0 - (-(c as f32) / 100.0).exp())) as u8);
        Self {
            cover: vec![0; WIDTH * HEIGHT],
            now: Box::new([0; ALL_LINES / 64]),
            under: vec![],
            before: Box::new([0; ALL_LINES / 64]),
            under_before: vec![],
            lets: vec![UNSEEN; ALL_LINES],
            mixed: vec![],
            area: Bounds::NONE,
            points: points(look.weight),
            parts: parts.collect(),
            was: vec![],
            birds: 0,
            kept: 0,
            next: 0,
            open: 0.0,
            eye: None,
            time: 0.0,
        }
    }

    /// For another look, with the flock where it is
    pub fn anew(&self, look: &Look) -> Self {
        Self { eye: self.eye, time: self.time, ..Self::new(look) }
    }

    /// The page is new: nothing of it is covered
    pub fn forget(&mut self) {
        self.now.fill(0);
        self.under.clear();
        self.lets.fill(UNSEEN);
        self.mixed.clear();
        self.area = Bounds::NONE;
    }

    /// What `draw` changed last: where the flock was, and where it is
    pub fn changed(&self) -> Box<Lines> {
        Box::new(std::array::from_fn(|i| self.now[i] | self.before[i]))
    }

    fn point(&mut self, x: f32, y: f32, size: usize) {
        let (cx, cy) = (x as usize - 1, y as usize - 1);
        let kernel = &self.points[size][((y.fract() * 4.0) as usize).min(3)][((x.fract() * 4.0) as usize).min(3)];
        self.area = self.area.with(Bounds { x0: cx, y0: cy, x1: cx + 4, y1: cy + 4 });
        for (r, by) in kernel.as_chunks::<4>().0.iter().enumerate().filter(|(_, by)| **by != [0; 4]) {
            let at = (cy + r) * WIDTH + cx;
            mark(&mut self.now, at / LINE);
            mark(&mut self.now, (at + 3) / LINE);
            for (c, by) in self.cover[at..at + 4].iter_mut().zip(by) {
                *c = c.saturating_add(*by);
            }
        }
    }

    /// A thin line, a dot at every second pixel, each over the four pixels it lies between
    fn line(&mut self, a: [i16; 2], b: [i16; 2], by: u32) {
        let (dx, dy) = (i32::from(b[0]) - i32::from(a[0]), i32::from(b[1]) - i32::from(a[1]));
        let dots = (dx.abs().max(dy.abs()) >> 5) + 1;
        if dots > 40 {
            return; // it was not there before
        }
        for end in [a, b] {
            let (x, y) = (end[0] as usize >> 4, end[1] as usize >> 4);
            self.area = self.area.with(Bounds { x0: x, y0: y, x1: x + 2, y1: y + 2 });
        }
        for i in 0..dots {
            let (x, y) = (i32::from(a[0]) + dx * i / dots, i32::from(a[1]) + dy * i / dots);
            let (fx, fy) = ((x & 15) as u32, (y & 15) as u32);
            let at = (y >> 4) as usize * WIDTH + (x >> 4) as usize;
            for (at, part) in [(at, 16 - fy), (at + WIDTH, fy)] {
                mark(&mut self.now, at / LINE);
                mark(&mut self.now, (at + 1) / LINE);
                for (c, part) in self.cover[at..at + 2].iter_mut().zip([part * (16 - fx), part * fx]) {
                    *c = c.saturating_add(((part * by) >> 8) as u8);
                }
            }
        }
    }

    /// Where the middle of the flock is on the screen: it crosses it in its own time
    fn middle(&self) -> (f32, f32) {
        let t = self.time;
        (1060.0 + sine(t * 0.071 + 0.7) * 400.0, 580.0 + sine(t * 0.093 + 0.4) * 170.0)
    }

    /// The flock anew, in a page that was drawn on `sky`. `dt`: seconds since the last picture; `ahead`: seconds
    /// of their time since their last step. `through`: how much of a bird is
    /// seen on this pixel, of 256; it gets the pixel and the sky's there. What has changed since the last picture
    pub fn draw(&mut self, px: &mut [u32], sky: &Sky, flock: &Flock, (dt, ahead): (f32, f32), through: &dyn Fn(u32, u32) -> u32) -> Bounds {
        let before = std::mem::replace(&mut self.area, Bounds::NONE);
        std::mem::swap(&mut self.now, &mut self.before);
        std::mem::swap(&mut self.under, &mut self.under_before);
        self.now.fill(0);
        self.under.clear();
        self.time += dt;
        let middle = flock.middle();
        let was = self.eye.unwrap_or(middle);
        let k = (dt * 0.9).min(1.0);
        let eye: [f32; 3] = std::array::from_fn(|i| was[i] + (middle[i] - was[i]) * k);
        self.eye = Some(eye);
        let turn = self.time * 0.021;
        let (s, c) = (sine(turn), sine(turn + std::f32::consts::FRAC_PI_2));
        let (mx, my) = self.middle();
        // a small flock comes closer
        let zoom = 1950.0 * (3000.0 / flock.at.len() as f32).powf(0.2);
        let trail = usize::from(sky.look.trail);
        if trail > 0 && (self.birds != flock.at.len() || self.was.is_empty()) {
            self.birds = flock.at.len();
            self.was = vec![[0; 2]; self.birds * trail];
            (self.kept, self.next, self.open) = (1, 0, 0.0);
        }
        self.open += dt;
        if trail > 0 && self.open >= SHUTTER {
            self.open = (self.open - SHUTTER).min(SHUTTER);
            self.next = (self.next + 1) % trail;
            self.kept = (self.kept + 1).min(trail);
        }
        for (i, (p, v)) in flock.at.iter().zip(&flock.speed).enumerate() {
            let d: [f32; 3] = std::array::from_fn(|k| p[k] + v[k] * ahead - eye[k]);
            let (across, ahead) = (d[0] * c - d[2] * s, d[0] * s + d[2] * c);
            // seen a little from below
            let (up, ahead) = (d[1] * 0.984 + ahead * 0.176, ahead * 0.984 - d[1] * 0.176);
            let k = zoom / (AWAY - ahead).max(20.0);
            let (x, y) = (mx + across * k, my - up * k);
            let seen = x >= 2.0 && y >= 2.0 && x < (WIDTH - 4) as f32 && y < (HEIGHT - 4) as f32;
            if trail > 0 {
                self.was[self.next * self.birds + i] = if seen { [(x * 16.0) as i16, (y * 16.0) as i16] } else { [0; 2] };
            } else if seen {
                self.point(x, y, usize::from(ahead > -12.0) + usize::from(ahead > 8.0));
            }
        }
        if trail > 0 {
            self.trails(trail, u32::from(sky.look.weight));
        }
        self.show(px, sky, through);
        before.with(self.area)
    }

    fn trails(&mut self, trail: usize, weight: u32) {
        let newest = self.next;
        for age in 0..self.kept - 1 {
            let (to, from) = ((newest + trail - age) % trail * self.birds, (newest + trail - age - 1) % trail * self.birds);
            let by = weight * (trail - age) as u32 / trail as u32;
            for i in 0..self.birds {
                let (a, b) = (self.was[from + i], self.was[to + i]);
                if a != [0; 2] && b != [0; 2] {
                    self.line(a, b, by.max(6));
                }
            }
        }
    }

    /// The page back where the flock was, and the birds where it is
    fn show(&mut self, px: &mut [u32], sky: &Sky, through: &dyn Fn(u32, u32) -> u32) {
        let all_before = std::mem::take(&mut self.under_before);
        let mut before = all_before.iter();
        for i in 0..self.now.len() {
            let mut left = self.now[i] | self.before[i];
            while left != 0 {
                let bit = left.isolate_lowest_one();
                left ^= bit;
                let line = i * 64 + bit.trailing_zeros() as usize;
                let Some(page) = px.get_mut(line * LINE..).and_then(|p| p.first_chunk_mut::<LINE>()) else { continue };
                if self.before[i] & bit != 0 {
                    before.next().iter().for_each(|was| *page = **was);
                }
                if self.now[i] & bit != 0 {
                    self.under.push(*page);
                    self.show_line(line, page, sky, through);
                }
            }
        }
        self.under_before = all_before;
    }

    fn show_line(&mut self, line: usize, page: &mut [u32; LINE], sky: &Sky, through: &dyn Fn(u32, u32) -> u32) {
        let Some(cover) = self.cover.get_mut(line * LINE..).and_then(|c| c.first_chunk_mut::<LINE>()) else { return };
        let mut part = cover.map(|c| u32::from(self.parts[usize::from(c)]));
        *cover = [0; LINE];
        let (x, y) = (line % ACROSS * LINE, line / ACROSS);
        if self.lets[line] == UNSEEN {
            let all = std::array::from_fn(|i| through(page[i], sky.pixel(x + i, y)) as u16);
            if all == [all[0]; LINE] {
                self.lets[line] = all[0] + 1;
            } else if self.mixed.len() < MIXED_MOST {
                self.lets[line] = MIXED + self.mixed.len() as u16;
                self.mixed.push(all);
            }
        }
        let lets = match self.lets[line] {
            UNSEEN => std::array::from_fn(|i| through(page[i], sky.pixel(x + i, y)) as u16),
            same @ 1..MIXED => [same - 1; LINE],
            at => self.mixed[usize::from(at - MIXED)],
        };
        part.iter_mut().zip(lets).for_each(|(p, lets)| *p = (*p * u32::from(lets)) >> 8);
        // red and blue together, and green
        let bird = sky.look.bird.map(u32::from);
        let (rb, g) = (bird[0] << 16 | bird[2], bird[1]);
        for (p, part) in page.iter_mut().zip(part) {
            let rest = 256 - part;
            let mixed = (((*p & 0xff_00ff) * rest + rb * part) >> 8) & 0xff_00ff;
            *p = *p & 0xff00_0000 | mixed | (((*p >> 8 & 0xff) * rest + g * part) & 0xff00);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flock::Habits;

    #[test]
    fn a_page_comes_back() {
        for look in &LOOKS {
            let sky = Sky::new(look);
            let mut page = vec![0; WIDTH * HEIGHT];
            sky.fill(&mut page);
            assert!((0..WIDTH * HEIGHT).step_by(997).all(|i| page[i] == sky.pixel(i % WIDTH, i / WIDTH)));
            let (mut px, mut flock, mut painter) = (page.clone(), Flock::new(600, 5), Painter::new(look));
            let mut last = page.clone();
            for i in 0..40 {
                flock.step(0.025, Habits::default());
                let changed = painter.draw(&mut px, &sky, &flock, (0.07, 0.01), &|_, _| 256);
                // a trail needs two places
                let (lines, before) = (painter.changed(), std::mem::replace(&mut last, px.clone()));
                let differ = (0..px.len()).filter(|at| px[*at] != before[*at]);
                for at in differ {
                    let (x, y, line) = (at % WIDTH, at / WIDTH, at / LINE);
                    assert!((changed.x0..changed.x1).contains(&x) && (changed.y0..changed.y1).contains(&y), "{i}: {x} {y}");
                    assert!(lines[line / 64] >> (line % 64) & 1 == 1, "{i}: {x} {y} is not told");
                }
                assert!(changed.is_empty() == (i == 0 && look.trail > 0) && (i == 0 || changed.x1 <= WIDTH && changed.y1 <= HEIGHT), "{i}");
            }
            assert_ne!(px, page);
            // the flock is gone: all of the page is back
            flock.at.iter_mut().for_each(|p| *p = [1e6; 3]);
            painter.eye = Some([0.0; 3]);
            for _ in 0..12 {
                painter.draw(&mut px, &sky, &flock, (0.07, 0.0), &|_, _| 256);
                painter.eye = Some([0.0; 3]);
            }
            assert_eq!(px, page);
        }
    }

    #[test]
    fn names_are_known() {
        assert!(LOOKS.iter().all(|l| look(l.name) == Some(l)));
        assert_eq!(look("Stars"), None);
    }
}
