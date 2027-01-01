//! A whole baseline JPEG in memory, for the pictures behind the pages: as jpeg_ok.h lets them through, 4:4:4 or 4:2:0, one scan.
//! Anything else, and anything damaged, is `None`.

use std::num::Wrapping;

struct Codes {
    /// By the next 9 bits: the length of the code, and its value
    quick: Vec<(u8, u8)>,
    /// By length: the first code that is too large, its bits at the left, and where its values begin
    ends: [(u32, i32); 17],
    values: Vec<u8>,
}

const QUICK: u32 = 9;

impl Codes {
    fn new(counts: &[u8], values: &[u8]) -> Self {
        let (mut quick, mut ends) = (vec![(0, 0); 1 << QUICK], [(0, 0); 17]);
        let (mut code, mut at) = (0u32, 0usize);
        for (len, n) in (1..=16u32).zip(counts) {
            let first = at as i32 - code as i32;
            for value in values.iter().skip(at).take(usize::from(*n)) {
                if len <= QUICK {
                    let from = (code << (QUICK - len)) as usize;
                    quick.iter_mut().skip(from).take(1 << (QUICK - len)).for_each(|q| *q = (len as u8, *value));
                }
                code += 1;
            }
            at += usize::from(*n);
            ends[len as usize] = (code << (16 - len), first);
            code <<= 1;
        }
        Self { quick, ends, values: values.to_vec() }
    }
}

struct Bits<'a> {
    from: &'a [u8],
    held: u32,
    n: u32,
}

impl Bits<'_> {
    /// At least 16 of them. After the end, or a mark, they are 0
    fn fill(&mut self) {
        while self.n <= 24 {
            let byte = match self.from {
                [0xff, 0, rest @ ..] => {
                    self.from = rest;
                    0xff
                }
                [0xff, ..] | [] => 0,
                [b, rest @ ..] => {
                    self.from = rest;
                    *b
                }
            };
            self.held |= u32::from(byte) << (24 - self.n);
            self.n += 8;
        }
    }

    fn drop(&mut self, n: u32) {
        self.held <<= n;
        self.n -= n;
    }

    fn code(&mut self, codes: &Codes) -> Option<u8> {
        self.fill();
        let (len, value) = codes.quick[(self.held >> (32 - QUICK)) as usize];
        if len > 0 {
            self.drop(u32::from(len));
            return Some(value);
        }
        let next = self.held >> 16;
        let len = (QUICK as usize + 1..=16).find(|l| next < codes.ends[*l].0)?;
        self.drop(len as u32);
        codes.values.get(usize::try_from((next >> (16 - len)) as i32 + codes.ends[len].1).ok()?).copied()
    }

    fn number(&mut self, size: u32) -> i32 {
        if size == 0 {
            return 0;
        }
        self.fill();
        let v = (self.held >> (32 - size)) as i32;
        self.drop(size);
        if v < 1 << (size - 1) {
            v - (1 << size) + 1
        } else {
            v
        }
    }

    /// The next part, after its mark
    fn restart(&mut self) -> Option<()> {
        let [0xff, 0xd0..=0xd7, rest @ ..] = self.from else { return None };
        (self.from, self.held, self.n) = (rest, 0, 0);
        Some(())
    }
}

const ORDER: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29,
    22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Eight values, in 1/8192. A damaged file may hold more than fits: then it is a wrong picture, and no crash
fn wave(v: [i32; 8]) -> [Wrapping<i32>; 8] {
    let v = v.map(Wrapping);
    let by = |a: Wrapping<i32>, n: i32| a * Wrapping(n);
    let z = by(v[2] + v[6], 4433);
    let (low, high) = (z - by(v[6], 15137), z + by(v[2], 6270));
    let (sum, less) = ((v[0] + v[4]) << 13, (v[0] - v[4]) << 13);
    let even = [sum + high, less + low, less - low, sum - high];
    let z5 = by(v[7] + v[3] + v[5] + v[1], 9633);
    let (z1, z2) = (by(v[7] + v[1], -7373), by(v[5] + v[3], -20995));
    let (z3, z4) = (by(v[7] + v[3], -16069) + z5, by(v[5] + v[1], -3196) + z5);
    let odd = [by(v[1], 12299) + z1 + z4, by(v[3], 25172) + z2 + z3, by(v[5], 16819) + z2 + z4, by(v[7], 2446) + z1 + z3];
    std::array::from_fn(|i| if i < 4 { even[i] + odd[i] } else { even[7 - i] - odd[7 - i] })
}

fn block(v: &[i32; 64]) -> [u8; 64] {
    let mut half = [0; 64];
    for x in 0..8 {
        for (y, s) in wave(std::array::from_fn(|y| v[y * 8 + x])).into_iter().enumerate() {
            half[y * 8 + x] = ((s + Wrapping(1 << 10)) >> 11).0;
        }
    }
    let mut out = [0; 64];
    for (row, from) in out.as_chunks_mut::<8>().0.iter_mut().zip(half.as_chunks::<8>().0) {
        for (o, s) in row.iter_mut().zip(wave(std::array::from_fn(|x| from[x]))) {
            *o = (((s + Wrapping(1 << 17)) >> 18).0 + 128).clamp(0, 255) as u8;
        }
    }
    out
}

#[derive(Default)]
struct Part {
    id: u8,
    /// Blocks across and down in one unit
    size: usize,
    steps: usize,
    codes: (usize, usize),
    before: i32,
    wide: usize,
    pixels: Vec<u8>,
}

#[derive(Default)]
struct Tables {
    steps: [Option<[i32; 64]>; 4],
    dc: [Option<Codes>; 4],
    ac: [Option<Codes>; 4],
    every: usize,
}

impl Tables {
    fn steps(&mut self, mut b: &[u8]) -> Option<()> {
        while let [id @ 0..=3, rest @ ..] = b {
            let values = rest.get(..64)?;
            self.steps[usize::from(*id)] = Some(std::array::from_fn(|i| i32::from(values[i])));
            b = &rest[64..];
        }
        b.is_empty().then_some(())
    }

    fn codes(&mut self, mut b: &[u8]) -> Option<()> {
        while let [id, rest @ ..] = b {
            let counts = rest.get(..16)?;
            let n = counts.iter().map(|n| usize::from(*n)).sum::<usize>();
            let new = Codes::new(counts, rest.get(16..16 + n)?);
            let list = if id >> 4 == 0 { &mut self.dc } else { &mut self.ac };
            *list.get_mut(usize::from(id & 15))? = Some(new);
            b = &rest[16 + n..];
        }
        Some(())
    }
}

fn frame(b: &[u8], (w, h): (usize, usize)) -> Option<[Part; 3]> {
    let [8, h1, h0, w1, w0, 3, parts @ ..] = b else { return None };
    let is = |a: &u8, b: &u8| usize::from(*a) << 8 | usize::from(*b);
    if (is(w1, w0), is(h1, h0)) != (w, h) || parts.len() != 9 || !matches!(parts[1], 0x11 | 0x22) || parts[4] != 0x11 || parts[7] != 0x11 {
        return None;
    }
    let unit = 8 * usize::from(parts[1] & 15);
    Some(std::array::from_fn(|i| {
        let size = usize::from(parts[i * 3 + 1] & 15);
        let (wide, tall) = (w.div_ceil(unit) * 8 * size, h.div_ceil(unit) * 8 * size);
        Part { id: parts[i * 3], size, steps: usize::from(parts[i * 3 + 2]), wide, pixels: vec![0; wide * tall], ..Part::default() }
    }))
}

fn unit(bits: &mut Bits, t: &Tables, part: &mut Part, (x, y): (usize, usize)) -> Option<()> {
    let (steps, dc, ac) = (t.steps.get(part.steps)?.as_ref()?, t.dc.get(part.codes.0)?.as_ref()?, t.ac.get(part.codes.1)?.as_ref()?);
    let mut v = [0; 64];
    let size = bits.code(dc)?;
    part.before = (part.before + bits.number(u32::from(size.min(15)))).clamp(-4096, 4096);
    v[0] = part.before * steps[0];
    let (mut i, mut flat) = (1, true);
    while i < 64 {
        let code = bits.code(ac)?;
        let (zeros, size) = (usize::from(code >> 4), u32::from(code & 15));
        if size == 0 {
            if zeros != 15 {
                break;
            }
            i += 16;
            continue;
        }
        i += zeros;
        let value = bits.number(size);
        let place = usize::from(*ORDER.get(i)?);
        v[place] = (value * steps[i]).clamp(-16384, 16384);
        flat = false;
        i += 1;
    }
    v[0] = v[0].clamp(-16384, 16384);
    let out = if flat { [(((v[0] + 4) >> 3) + 128).clamp(0, 255) as u8; 64] } else { block(&v) };
    for (row, from) in out.as_chunks::<8>().0.iter().enumerate() {
        let at = (y * 8 + row) * part.wide + x * 8;
        part.pixels.get_mut(at..at + 8)?.copy_from_slice(from);
    }
    Some(())
}

fn scan(b: &[u8], t: &Tables, parts: &mut [Part; 3], (w, h): (usize, usize)) -> Option<()> {
    let mut bits = Bits { from: b, held: 0, n: 0 };
    let unit_px = 8 * parts[0].size;
    let (across, down) = (w.div_ceil(unit_px), h.div_ceil(unit_px));
    for i in 0..across * down {
        if t.every > 0 && i > 0 && i % t.every == 0 {
            bits.restart()?;
            parts.iter_mut().for_each(|p| p.before = 0);
        }
        for part in parts.iter_mut() {
            for n in 0..part.size * part.size {
                let at = (i % across * part.size + n % part.size, i / across * part.size + n / part.size);
                unit(&mut bits, t, part, at)?;
            }
        }
    }
    // cut off: the rest was read as zeros
    bits.from.starts_with(&[0xff, 0xd9]).then_some(())
}

fn colours(parts: &[Part; 3], (w, h): (usize, usize)) -> Vec<u32> {
    let half = parts[0].size / 2;
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        let light = &parts[0].pixels[y * parts[0].wide..];
        let [blue, red] = [1, 2].map(|i| &parts[i].pixels[(y >> half) * parts[i].wide..]);
        out.extend((0..w).map(|x| {
            let (l, b, r) = (i32::from(light[x]) << 16 | 1 << 15, i32::from(blue[x >> half]) - 128, i32::from(red[x >> half]) - 128);
            let one = |v: i32| (v >> 16).clamp(0, 255) as u32;
            0xff00_0000 | one(l + 91_881 * r) << 16 | one(l - 22_554 * b - 46_802 * r) << 8 | one(l + 116_130 * b)
        }));
    }
    out
}

/// Its pixels as the canvas has them. `size`: only one that is as wide and as tall
pub fn read(file: &[u8], size: (usize, usize)) -> Option<Vec<u32>> {
    let mut rest = file.strip_prefix(&[0xff, 0xd8])?;
    let (mut tables, mut parts) = (Tables::default(), None);
    loop {
        let [0xff, kind, high, low, after @ ..] = rest else { return None };
        let n = (usize::from(*high) << 8 | usize::from(*low)).checked_sub(2)?;
        let (own, next) = (after.get(..n)?, &after[n..]);
        match kind {
            0xdb => tables.steps(own)?,
            0xc4 => tables.codes(own)?,
            0xc0 => parts = Some(frame(own, size)?),
            0xc1..=0xcf => return None,
            0xdd => tables.every = usize::from(*own.first()?) << 8 | usize::from(*own.get(1)?),
            0xda => {
                let mut parts = parts?;
                let [3, chosen @ ..] = own else { return None };
                if chosen.len() < 6 {
                    return None;
                }
                for (part, own) in parts.iter_mut().zip(chosen.as_chunks::<2>().0) {
                    if part.id != own[0] {
                        return None;
                    }
                    part.codes = (usize::from(own[1] >> 4), usize::from(own[1] & 15));
                }
                scan(next, &tables, &mut parts, size)?;
                return Some(colours(&parts, size));
            }
            _ => {}
        }
        rest = next;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: (usize, usize) = (1920, 1080);

    fn ours(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/../../mods/home/assets/{name}.jpg", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn what_comes_with_home_can_be_read() {
        let looks = ["last-light", "dusk", "long-exposure"];
        for (name, size) in looks.iter().chain(&["aurora", "stars", "plain"]).map(|n| (*n, SIZE)).chain([("plain-wide", (2304, 1080))]) {
            assert_eq!(read(&ours(name), size).map(|p| p.len()), Some(size.0 * size.1), "{name}");
        }
        assert!(read(&ours("stars"), (1280, 720)).is_none());
    }

    /// DJI's screen has the sky of these files: rust/flock/stills.sh makes them anew
    #[test]
    fn djis_screen_has_the_same_sky_as_home_and_no_steps() {
        for look in &crate::sky::LOOKS {
            let sky = crate::sky::Sky::new(look);
            let px = read(&ours(&look.name.to_lowercase().replace(' ', "-")), SIZE).unwrap();
            let light = |p: u32| (p >> 16 & 255) * 299 + (p >> 8 & 255) * 587 + (p & 255) * 114;
            let (mut furthest, mut flat) = (0.0f32, 0);
            for (x, y) in (0..SIZE.1).step_by(8).flat_map(|y| (0..SIZE.0).step_by(8).map(move |x| (x, y))) {
                let mut sums = [0.0f32; 3];
                for (x, y) in (0..64).map(|i| (x + i % 8, y + i / 8)) {
                    let (is, should) = (px[y * SIZE.0 + x], sky.colour(x, y));
                    let is = [is >> 16 & 255, is >> 8 & 255, is & 255];
                    (0..3).for_each(|c| sums[c] += is[c] as f32 - f32::from(should[c]) / 256.0);
                }
                furthest = sums.iter().fold(furthest, |f, s| f.max(s.abs() / 64.0));
                // without a grain a step would be seen where the next brightness begins
                let row = &px[y * SIZE.0 + x..][..8];
                flat += usize::from(row.iter().all(|p| light(*p) == light(row[0])));
            }
            assert!(furthest < 1.75, "{}: {furthest} of 255 off", look.name);
            assert!(flat * 20 < SIZE.0 * SIZE.1 / 64, "{}: {flat} places without a grain", look.name);
        }
    }

    /// "Plain" is Home's own ground, behind DJI's menus, too: rust/flock/stills.sh. Within 1 of 255: a JPEG cannot have every colour
    #[test]
    fn the_plain_ground_is_that_of_home() {
        for (name, size) in [("plain", SIZE), ("plain-wide", (2304, 1080))] {
            let px = read(&ours(name), size).unwrap();
            let near = |p: u32| [16, 8, 0].iter().all(|shift| (p >> shift & 255).abs_diff(crate::theme::BACK >> shift & 255) <= 1);
            assert!(px.iter().all(|p| near(*p)), "{name}: {:x}, not {:x}", px[0], crate::theme::BACK);
        }
    }

    /// The pictures that no program computes any more: rust/flock/smooth.sh gave them their grain
    #[test]
    fn aurora_and_stars_have_no_steps() {
        for name in ["aurora", "stars"] {
            let px = read(&ours(name), SIZE).unwrap();
            let is_flat = |x: usize, y: usize| (0..8).all(|row| px[(y + row) * SIZE.0 + x..][..8].iter().all(|p| *p == px[y * SIZE.0 + x]));
            let flat = (0..SIZE.1).step_by(8).flat_map(|y| (0..SIZE.0).step_by(8).map(move |x| (x, y))).filter(|(x, y)| is_flat(*x, *y)).count();
            assert!(flat * 20 < SIZE.0 * SIZE.1 / 64, "{name}: {flat} places without a grain");
        }
    }

    #[test]
    fn too_large_waves_are_no_crash() {
        for signs in 0..256 {
            let sign = |i: usize| -> i32 {
                if signs >> i & 1 == 0 {
                    16384
                } else {
                    -16384
                }
            };
            let _ = block(&std::array::from_fn(|i| sign(i % 8) * sign(i / 8).signum()));
        }
        // half as much light everywhere
        assert_eq!(block(&std::array::from_fn(|i| if i == 0 { 512 } else { 0 })), [192; 64]);
    }

    #[test]
    fn damage_is_no_crash() {
        let whole = ours("stars");
        for i in 0..60 {
            let mut bad = whole.clone();
            (0..9).for_each(|k| bad[(i * 7919 + k * k * 611) % 2200] ^= (i * 37 + k * 11) as u8 | 1);
            let _ = read(&bad, SIZE);
        }
        (0..whole.len()).step_by(3571).for_each(|n| assert!(read(&whole[..n], SIZE).is_none(), "{n}"));
    }
}
