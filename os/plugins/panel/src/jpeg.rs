//! A strip of the picture as a JPEG file, which every browser shows by itself (ITU-T T.81: baseline, colour at half the width and
//! height, the usual Huffman tables).

/// The order in which the numbers of a block are written.
const ZIGZAG: [u8; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];
/// Annex K.1, for quality 50.
const LIGHT: [u8; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];
const COLOUR: [u8; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// Annex K.3: how many codes there are of each length, and what they stand for.
struct Table(&'static [u8; 16], &'static [u8]);
const FIRST: &[u8] = &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
const TABLES: [Table; 4] = [
    Table(&[0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0], FIRST),
    Table(
        &[0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 0x7d],
        &[
            0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51,
            0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08, 0x23, 0x42, 0xb1, 0xc1,
            0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a, 0x16, 0x17, 0x18,
            0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
            0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57,
            0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
            0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92,
            0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7,
            0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3,
            0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8,
            0xd9, 0xda, 0xe1, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2,
            0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
        ],
    ),
    Table(&[0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0], FIRST),
    Table(
        &[0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 0x77],
        &[
            0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07,
            0x61, 0x71, 0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09,
            0x23, 0x33, 0x52, 0xf0, 0x15, 0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25,
            0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38,
            0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
            0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74,
            0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
            0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5,
            0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba,
            0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6,
            0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf2,
            0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa,
        ],
    ),
];

/// Sixteen zeros in a row, and the end of a block whose rest is zero.
const SIXTEEN: usize = 0xf0;
const REST: usize = 0;
/// Points that are packed together: four blocks of brightness, one of each colour.
const UNIT: usize = 16;

/// Code and length, for each number that it can stand for.
type Codes = [(u16, u8); 256];

pub struct Jpeg {
    /// All of the file up to its picture. The size is put in at [`Jpeg::size_at`].
    head: Vec<u8>,
    size_at: usize,
    /// What each number of a block is multiplied with, for brightness and colour.
    scale: [[f32; 64]; 2],
    codes: [Codes; 4],
}

impl Jpeg {
    /// `quality`: 1 to 100, as other programs count it.
    pub fn new(quality: u8) -> Self {
        let steps = [LIGHT, COLOUR].map(|all| all.map(|step| step_for(step, quality)));
        let mut head = vec![0xff, 0xd8];
        for (i, steps) in (0..).zip(&steps) {
            head.extend([0xff, 0xdb, 0, 67, i]);
            head.extend(ZIGZAG.map(|at| steps[usize::from(at)]));
        }
        head.extend([0xff, 0xc0, 0, 17, 8]);
        let size_at = head.len();
        // the size, and three parts: brightness with twice the points in both directions
        head.extend([0, 0, 0, 0, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
        for (table, id) in TABLES.iter().zip([0x00, 0x10, 0x01, 0x11]) {
            let long = (19 + table.1.len()) as u16;
            head.extend([0xff, 0xc4]);
            head.extend(long.to_be_bytes());
            head.push(id);
            head.extend(table.0);
            head.extend(table.1);
        }
        head.extend([0xff, 0xda, 0, 12, 3, 1, 0, 2, 0x11, 3, 0x11, 0, 63, 0]);
        Jpeg {
            head,
            size_at,
            scale: steps.map(scale),
            codes: TABLES.map(|table| codes(&table)),
        }
    }

    /// `planes`: brightness of `w` times `h`, then blue and red with half of both, as [`crate::picture::Picture`] has them. Both
    /// sizes are even.
    pub fn file(&self, planes: &[u8], w: usize, h: usize) -> Vec<u8> {
        let mut out = self.head.clone();
        let size = [(h as u16).to_be_bytes(), (w as u16).to_be_bytes()].concat();
        out[self.size_at..self.size_at + 4].copy_from_slice(&size);
        let (light, colour) = planes.split_at(w * h);
        let (blue, red) = colour.split_at(w * h / 4);
        let mut bits = Bits {
            out,
            waiting: 0,
            count: 0,
        };
        let mut before = [0; 3];
        for y in (0..h).step_by(UNIT) {
            for x in (0..w).step_by(UNIT) {
                for (dx, dy) in [(0, 0), (8, 0), (0, 8), (8, 8)] {
                    let block = block(light, w, h, x + dx, y + dy);
                    self.pack(block, 0, &mut before[0], &mut bits);
                }
                for (plane, before) in [blue, red].into_iter().zip(&mut before[1..]) {
                    let block = block(plane, w / 2, h / 2, x / 2, y / 2);
                    self.pack(block, 1, before, &mut bits);
                }
            }
        }
        bits.end()
    }

    /// `kind`: 0 for brightness, 1 for colour. `before`: the first number of the block before this one.
    fn pack(&self, mut block: [f32; 64], kind: usize, before: &mut i32, bits: &mut Bits) {
        transform(&mut block);
        let mut whole = [0i32; 64];
        for ((whole, value), scale) in whole.iter_mut().zip(block).zip(&self.scale[kind]) {
            // rounded to the nearest: a cast alone cuts, and `round` is no single step on every processor
            *whole = (value * scale + 16384.5) as i32 - 16384;
        }
        let (first, others) = (&self.codes[kind * 2], &self.codes[kind * 2 + 1]);
        let change = whole[0] - *before;
        *before = whole[0];
        let long = length(change);
        bits.put(first[long as usize]);
        bits.put(rest(change, long));
        let mut zeros = 0;
        for at in &ZIGZAG[1..] {
            let value = whole[usize::from(*at)];
            if value == 0 {
                zeros += 1;
                continue;
            }
            while zeros > 15 {
                bits.put(others[SIXTEEN]);
                zeros -= 16;
            }
            let long = length(value);
            bits.put(others[zeros << 4 | long as usize]);
            bits.put(rest(value, long));
            zeros = 0;
        }
        if zeros > 0 {
            bits.put(others[REST]);
        }
    }
}

fn step_for(step: u8, quality: u8) -> u8 {
    let quality = u32::from(quality.clamp(1, 100));
    let factor = if quality < 50 {
        5000 / quality
    } else {
        200 - quality * 2
    };
    ((u32::from(step) * factor + 50) / 100).clamp(1, 255) as u8
}

/// The quick transform leaves each number too large by a known factor: that is put right together with the step.
fn scale(steps: [u8; 64]) -> [f32; 64] {
    let factor = |i: usize| match i {
        0 => 1.0,
        i => (i as f32 * std::f32::consts::PI / 16.0).cos() * std::f32::consts::SQRT_2,
    };
    std::array::from_fn(|i| 1.0 / (f32::from(steps[i]) * factor(i / 8) * factor(i % 8) * 8.0))
}

fn codes(table: &Table) -> Codes {
    let mut all = [(0, 0); 256];
    let (mut code, mut values) = (0u16, table.1.iter());
    for (long, count) in (1..).zip(table.0) {
        for value in values.by_ref().take(usize::from(*count)) {
            all[usize::from(*value)] = (code, long);
            code += 1;
        }
        code <<= 1;
    }
    all
}

/// Beyond an edge the last points go on.
fn block(plane: &[u8], w: usize, h: usize, x: usize, y: usize) -> [f32; 64] {
    let mut out = [0.0; 64];
    for (dy, row) in out.as_chunks_mut::<8>().0.iter_mut().enumerate() {
        let line = &plane[(y + dy).min(h - 1) * w..][..w];
        if let Some(whole) = line.get(x..x + 8) {
            for (out, point) in row.iter_mut().zip(whole) {
                *out = f32::from(*point) - 128.0;
            }
        } else {
            for (dx, out) in row.iter_mut().enumerate() {
                *out = f32::from(line[(x + dx).min(w - 1)]) - 128.0;
            }
        }
    }
    out
}

/// Arai, Agui and Nakajima's, for eight rows at once: once down, turned, and once more.
fn transform(block: &mut [f32; 64]) {
    for _ in 0..2 {
        down(block);
        turn(block);
    }
}

fn turn(block: &mut [f32; 64]) {
    for y in 0..8 {
        for x in y + 1..8 {
            block.swap(y * 8 + x, x * 8 + y);
        }
    }
}

type Row = [f32; 8];

fn down(block: &mut [f32; 64]) {
    let rows = block.as_chunks_mut::<8>().0;
    let each = |f: &dyn Fn(usize) -> f32| -> Row { std::array::from_fn(f) };
    let add = |a: Row, b: Row| each(&|i| a[i] + b[i]);
    let less = |a: Row, b: Row| each(&|i| a[i] - b[i]);
    let times = |a: Row, by: f32| each(&|i| a[i] * by);
    let sum: [Row; 4] = std::array::from_fn(|i| add(rows[i], rows[7 - i]));
    let gap: [Row; 4] = std::array::from_fn(|i| less(rows[i], rows[7 - i]));
    let (outer, inner) = (add(sum[0], sum[3]), add(sum[1], sum[2]));
    let (outer_gap, inner_gap) = (less(sum[0], sum[3]), less(sum[1], sum[2]));
    let turned = times(add(inner_gap, outer_gap), 0.707_106_77);
    rows[0] = add(outer, inner);
    rows[4] = less(outer, inner);
    rows[2] = add(outer_gap, turned);
    rows[6] = less(outer_gap, turned);
    let (a, b, c) = (
        add(gap[3], gap[2]),
        add(gap[2], gap[1]),
        add(gap[1], gap[0]),
    );
    let both = times(less(a, c), 0.382_683_43);
    let low = add(times(a, 0.541_196_1), both);
    let high = add(times(c, 1.306_563), both);
    let middle = times(b, 0.707_106_77);
    let (near, far) = (add(gap[0], middle), less(gap[0], middle));
    rows[5] = add(far, low);
    rows[3] = less(far, low);
    rows[1] = add(near, high);
    rows[7] = less(near, high);
}

/// How many bits a number needs without its sign.
fn length(value: i32) -> u8 {
    (32 - value.unsigned_abs().leading_zeros()) as u8
}

/// A negative number is written one less, so that its first bit tells the sign.
fn rest(value: i32, long: u8) -> (u16, u8) {
    let value = if value < 0 { value - 1 } else { value };
    ((value & ((1 << long) - 1)) as u16, long)
}

struct Bits {
    out: Vec<u8>,
    waiting: u32,
    /// Fewer than 8 between two calls.
    count: u8,
}

impl Bits {
    fn put(&mut self, (code, long): (u16, u8)) {
        self.waiting = self.waiting << long | u32::from(code);
        self.count += long;
        while self.count >= 8 {
            self.count -= 8;
            let byte = (self.waiting >> self.count) as u8;
            self.out.push(byte);
            if byte == 0xff {
                // else it would begin a mark
                self.out.push(0);
            }
        }
    }

    fn end(mut self) -> Vec<u8> {
        // ones up to the end of the byte
        self.put((0x7f, 7));
        self.out.extend([0xff, 0xd9]);
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The slow way, by the book.
    fn by_the_book(block: &[f32; 64]) -> [f32; 64] {
        let c = |u: usize| {
            if u == 0 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.0
            }
        };
        let wave = |x: usize, u: usize| {
            ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.0).cos()
        };
        std::array::from_fn(|i| {
            let (v, u) = (i / 8, i % 8);
            let sum: f32 = (0..64)
                .map(|at| block[at] * wave(at % 8, u) * wave(at / 8, v))
                .sum();
            sum * c(u) * c(v) / 4.0
        })
    }

    #[test]
    fn the_quick_transform_is_the_right_one() {
        let block: [f32; 64] =
            std::array::from_fn(|i| ((i * i * 37 + 11 * i) % 256) as f32 - 128.0);
        let right = by_the_book(&block);
        let mut quick = block;
        transform(&mut quick);
        for ((quick, scale), right) in quick.iter().zip(scale([1; 64])).zip(right) {
            assert!((quick * scale - right).abs() < 0.01, "{quick} {right}");
        }
    }

    #[test]
    fn numbers_and_their_lengths() {
        for (value, code) in [
            (0, (0, 0)),
            (1, (1, 1)),
            (-1, (0, 1)),
            (5, (5, 3)),
            (-5, (2, 3)),
            (-1023, (0, 10)),
        ] {
            assert_eq!(rest(value, length(value)), code, "{value}");
        }
    }

    #[test]
    fn the_codes_of_the_book() {
        let all = TABLES.map(|t| codes(&t));
        // Annex K, tables K.3 and K.5
        assert_eq!((all[0][0], all[0][11]), ((0b00, 2), (0b1_1111_1110, 9)));
        assert_eq!(
            (all[1][REST], all[1][SIXTEEN]),
            ((0b1010, 4), (0b111_1111_1001, 11))
        );
    }

    #[test]
    fn a_file_has_its_size_and_its_end() {
        let file = Jpeg::new(75).file(&[128; 36 * 12 * 3 / 2], 36, 12);
        assert!(file.starts_with(&[0xff, 0xd8]) && file.ends_with(&[0xff, 0xd9]));
        let at = file.windows(2).position(|w| w == [0xff, 0xc0]).unwrap();
        assert_eq!(file[at + 5..at + 9], [0, 12, 0, 36]);
    }
}
