//! The evening behind the pages. Every colour is computed: there is no picture.

use crate::theme::{DUSK, LAST_LIGHT, LONG_EXPOSURE};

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
}

pub static LOOKS: [Look; 3] = [
    Look { name: "Dusk", sky: &DUSK.0, glow: ([60, 112, 60, 24], DUSK.1, 26), dim: 85 },
    Look { name: "Last light", sky: &LAST_LIGHT.0, glow: ([72, 102, 45, 30], LAST_LIGHT.1, 26), dim: 38 },
    Look { name: "Long exposure", sky: &LONG_EXPOSURE.0, glow: ([50, 50, 50, 50], LONG_EXPOSURE.1, 10), dim: 100 },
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
pub const GRAIN: [[u16; 4]; 4] = [[8, 136, 40, 168], [200, 72, 232, 104], [56, 184, 24, 152], [248, 120, 216, 88]];
/// Pixels with one colour before the grain
const BLOCK: usize = 8;
const ACROSS_BLOCKS: usize = WIDTH / BLOCK;

pub struct Sky {
    pub look: &'static Look,
    shades: Vec<u16>,
    rows: Vec<[f32; 3]>,
    across: Vec<f32>,
    down: Vec<f32>,
    glow: [f32; 3],
    /// Of each block what `computed` says, line by line. Empty: it is not kept
    kept: Vec<u64>,
}

/// Three colours of 8 bits and 8 more, blue first
fn packed(c: [u16; 3]) -> u64 {
    u64::from(c[0]) << 32 | u64::from(c[1]) << 16 | u64::from(c[2])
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
            across: (0..ACROSS_BLOCKS).map(|i| bell((i * BLOCK + BLOCK / 2) as f32 * 100.0 / WIDTH as f32, place[0], place[2])).collect(),
            down: (0..HEIGHT).map(|y| bell(y as f32 * 100.0 / HEIGHT as f32, place[1], place[3])).collect(),
            glow: colour.map(|c| light(c) * f32::from(*strong) / 100.0 * scale),
            kept: vec![],
        }
    }

    /// Kept, it is there at once for whatever is drawn on it, for 2 MB; its pixels are the same. Else it is computed each time
    pub fn ready(&mut self, on: bool) {
        if !on {
            self.kept = vec![];
        } else if self.kept.is_empty() {
            self.kept = (0..ACROSS_BLOCKS * HEIGHT).map(|at| packed(self.computed(at % ACROSS_BLOCKS, at / ACROSS_BLOCKS))).collect();
        }
    }

    /// Bytes
    pub fn keeps(&self) -> usize {
        self.kept.capacity() * size_of::<u64>()
    }

    /// 8 bits and 8 more for the grain
    fn block(&self, i: usize, y: usize) -> [u16; 3] {
        match self.kept.get(y * ACROSS_BLOCKS + i) {
            Some(c) => [(c >> 32) as u16, (c >> 16) as u16, *c as u16],
            None => self.computed(i, y),
        }
    }

    fn computed(&self, i: usize, y: usize) -> [u16; 3] {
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

    /// As `grain`, four pixels side by side of a packed colour. The most of a colour is 255 * 256, and with the grain it stays in its 16 bits
    fn grains(c: u64, y: usize) -> [u32; 4] {
        GRAIN[y & 3].map(|g| {
            let c = c + u64::from(g) * 0x0001_0001_0001;
            0xff00_0000 | (c >> 24) as u32 & 0x00ff_0000 | (c >> 16) as u32 & 0xff00 | (c >> 8) as u32 & 0xff
        })
    }

    /// Red, green and blue without the grain, in 256ths: for a picture that gets another one (examples/still.rs)
    pub fn colour(&self, x: usize, y: usize) -> [u16; 3] {
        self.block(x / BLOCK, y)
    }

    pub fn pixel(&self, x: usize, y: usize) -> u32 {
        Self::grain(self.block(x / BLOCK, y), x, y)
    }

    /// One row of small cells, `cell` pixels each, for blur.rs: the colour of each, without the grain
    pub(crate) fn cells(&self, cell: usize, row: usize, out: &mut [[f32; 3]]) {
        for (i, some) in out.chunks_mut(BLOCK / cell).enumerate() {
            let sum = (row * cell..(row + 1) * cell).map(|y| self.block(i, y)).fold([0u32; 3], |all, c| std::array::from_fn(|k| all[k] + u32::from(c[k])));
            some.fill(sum.map(|c| c as f32 / cell as f32));
        }
    }

    /// The whole canvas
    pub fn fill(&self, px: &mut [u32]) {
        self.fill_in(px, Bounds::ALL);
    }

    /// The same, and only this part of it is changed
    pub fn fill_in(&self, px: &mut [u32], b: Bounds) {
        for (y, row) in px.as_chunks_mut::<WIDTH>().0.iter_mut().enumerate().take(b.y1).skip(b.y0) {
            for (i, block) in row.as_chunks_mut::<BLOCK>().0.iter_mut().enumerate().take(b.x1.div_ceil(BLOCK)).skip(b.x0 / BLOCK) {
                let four = Self::grains(self.kept.get(y * ACROSS_BLOCKS + i).copied().unwrap_or_else(|| packed(self.computed(i, y))), y);
                let (from, to) = (b.x0.saturating_sub(i * BLOCK), (b.x1 - i * BLOCK).min(BLOCK));
                if (from, to) == (0, BLOCK) {
                    block[..4].copy_from_slice(&four);
                    block[4..].copy_from_slice(&four);
                } else {
                    (from..to).for_each(|x| block[x] = four[x % 4]);
                }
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
    pub const ALL: Self = Self { x0: 0, y0: 0, x1: WIDTH, y1: HEIGHT };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_as_the_whole() {
        let sky = Sky::new(&LOOKS[0]);
        let mut whole = vec![0; WIDTH * HEIGHT];
        sky.fill(&mut whole);
        for (x0, y0, x1, y1) in [(0, 0, 8, 1), (3, 5, 6, 9), (13, 700, 1901, 703), (1913, 1079, 1920, 1080), (50, 60, 50, 90)] {
            let mut px = vec![7; WIDTH * HEIGHT];
            sky.fill_in(&mut px, Bounds { x0, y0, x1, y1 });
            for at in 0..px.len() {
                let is_in = (x0..x1).contains(&(at % WIDTH)) && (y0..y1).contains(&(at / WIDTH));
                assert_eq!(px[at], if is_in { whole[at] } else { 7 }, "{at}");
            }
        }
    }

    /// Kept ready it has the same pixels, and it is small
    #[test]
    fn ready_is_the_same() {
        for look in &LOOKS {
            let (mut sky, mut computed, mut ready) = (Sky::new(look), vec![0; WIDTH * HEIGHT], vec![0; WIDTH * HEIGHT]);
            sky.fill(&mut computed);
            let soft = |sky: &Sky| {
                let mut cells = vec![[0.0; 3]; WIDTH / 4];
                sky.cells(4, 100, &mut cells);
                cells
            };
            let was = soft(&sky);
            assert_eq!(sky.keeps(), 0);
            sky.ready(true);
            assert!(sky.keeps() > 0 && sky.keeps() <= 2 << 20, "{}", sky.keeps());
            sky.fill(&mut ready);
            assert!(ready == computed && soft(&sky) == was, "{}", look.name);
            assert!((0..WIDTH * HEIGHT).step_by(997).all(|i| sky.pixel(i % WIDTH, i / WIDTH) == computed[i]));
            sky.ready(false);
            assert_eq!(sky.keeps(), 0);
        }
    }

    #[test]
    fn names_are_known() {
        assert!(LOOKS.iter().all(|l| look(l.name) == Some(l)));
        assert_eq!(look("Stars"), None);
    }
}
