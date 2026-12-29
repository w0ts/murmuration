//! What has to be known of the picture: its size, and where its parts begin.

use crate::display::Size;

const START: [u8; 4] = [0, 0, 0, 1];
const SPS: u32 = 7;
const IDR: u8 = 5;
const SIDE_MIN: u32 = 16;

/// The decoder makes room for all that is encoded, also for an edge that is not shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizes {
    pub coded: Size,
    pub shown: Size,
}

/// The `avcC` record: the parameters in the form that a decoder wants, and the picture's sizes.
pub fn parameters(record: &[u8]) -> Option<(Vec<u8>, Sizes)> {
    let [1, _, _, _, lengths, count, rest @ ..] = record else {
        return None;
    };
    // the length in front of each part has 4 bytes
    if lengths & 3 != 3 {
        return None;
    }
    let (first, rest) = parts(count & 31, rest)?;
    let (count, rest) = rest.split_first()?;
    let (second, _) = parts(*count, rest)?;
    let sizes = sizes(first.first()?)?;
    let all = [first, second.clone()].concat();
    let marked = all.iter().flat_map(|part| [&START, *part].concat());
    (!second.is_empty()).then(|| (marked.collect(), sizes))
}

type Parts<'a> = Vec<&'a [u8]>;

fn parts(count: u8, mut from: &[u8]) -> Option<(Parts<'_>, &[u8])> {
    let mut all = vec![];
    for _ in 0..count {
        let [a, b, rest @ ..] = from else {
            return None;
        };
        let long = u16::from_be_bytes([*a, *b]).into();
        all.push(rest.get(..long)?);
        from = &rest[long..];
    }
    Some((all, from))
}

/// Puts a start code in the place of each length, and tells whether it is a key picture. `None`: the lengths do not fit.
pub fn mark_parts(picture: &mut [u8]) -> Option<bool> {
    let (mut at, mut key) = (0, false);
    while at < picture.len() {
        let head: [u8; 4] = picture.get(at..at + 4)?.try_into().ok()?;
        let long = u32::from_be_bytes(head) as usize;
        if long == 0 || long > picture.len() - at - 4 {
            return None;
        }
        picture[at..at + 4].copy_from_slice(&START);
        key |= picture[at + 4] & 31 == IDR;
        at += 4 + long;
    }
    (at > 0).then_some(key)
}

/// Bits, without the bytes that only keep start codes apart.
struct Bits {
    bytes: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(part: &[u8]) -> Self {
        let mut bytes = Vec::with_capacity(part.len());
        let mut zeros = 0;
        for b in part {
            if zeros >= 2 && *b == 3 {
                zeros = 0;
                continue;
            }
            zeros = if *b == 0 { zeros + 1 } else { 0 };
            bytes.push(*b);
        }
        Bits { bytes, at: 0 }
    }
    fn bit(&mut self) -> Option<u32> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit.into())
    }
    fn bits(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0, |n, _| Some(n << 1 | self.bit()?))
    }
    /// Exp-Golomb.
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1 << zeros) - 1 + self.bits(zeros)?)
    }
    fn signed(&mut self) -> Option<i64> {
        let n = i64::from(self.number()?);
        Some(if n % 2 == 1 { (n + 1) / 2 } else { -n / 2 })
    }
}

/// From the parameters (SPS), ITU-T H.264 7.3.2.1.1.
fn sizes(sps: &[u8]) -> Option<Sizes> {
    let mut b = Bits::new(sps);
    if b.bits(8)? & 31 != SPS {
        return None;
    }
    let profile = b.bits(8)?;
    b.bits(16)?;
    b.number()?;
    let chroma = if [100, 110, 122, 244, 44, 83, 86, 118, 128].contains(&profile) {
        colours(&mut b)?
    } else {
        1
    };
    b.number()?;
    skip_order(&mut b)?;
    b.number()?;
    b.bit()?;
    let width = b.number()?.checked_add(1)?.checked_mul(16)?;
    let rows = b.number()?.checked_add(1)?;
    // 1, or 2 when a picture comes in two halves
    let halves = 2 - b.bit()?;
    let height = rows.checked_mul(16)?.checked_mul(halves)?;
    if halves == 2 {
        b.bit()?;
    }
    b.bit()?;
    let mut edges = [0; 4];
    if b.bit()? == 1 {
        for edge in &mut edges {
            *edge = b.number()?;
        }
    }
    let (across, down) = match chroma {
        1 => (2, 2),
        2 => (2, 1),
        _ => (1, 1),
    };
    let less = |side: u32, a: u32, b: u32, unit| {
        side.checked_sub(a.checked_add(b)?.checked_mul(unit)?)
            .filter(|side| *side >= SIDE_MIN)
    };
    let [left, right, top, bottom] = edges;
    Some(Sizes {
        coded: Size { width, height },
        shown: Size {
            width: less(width, left, right, across)?,
            height: less(height, top, bottom, down * halves)?,
        },
    })
}

/// How the colours are kept: 1 is one for each four pixels.
fn colours(b: &mut Bits) -> Option<u32> {
    let chroma = b.number()?;
    if chroma == 3 {
        b.bit()?;
    }
    b.number()?;
    b.number()?;
    b.bit()?;
    if b.bit()? == 1 {
        for list in 0..if chroma == 3 { 12 } else { 8 } {
            if b.bit()? == 1 {
                skip_scaling(b, if list < 6 { 16 } else { 64 })?;
            }
        }
    }
    Some(chroma)
}

fn skip_scaling(b: &mut Bits, count: u32) -> Option<()> {
    let (mut last, mut next) = (8, 8);
    for _ in 0..count {
        if next != 0 {
            next = (last + b.signed()?).rem_euclid(256);
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// The order of the pictures.
fn skip_order(b: &mut Bits) -> Option<()> {
    match b.number()? {
        0 => {
            b.number()?;
        }
        1 => {
            b.bit()?;
            b.signed()?;
            b.signed()?;
            for _ in 0..b.number()?.min(255) {
                b.signed()?;
            }
        }
        _ => {}
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{damaged, record, sps};

    #[test]
    fn the_size_is_that_of_the_shown_picture() {
        for (width, height) in [(1920, 1080), (498, 1080), (1920, 886), (640, 480)] {
            let shown = sizes(&sps(width, height)).unwrap().shown;
            assert_eq!(shown, Size { width, height });
        }
        // from x264
        let real = [
            0x67, 0x64, 0x00, 0x1f, 0xac, 0xd9, 0x40, 0x80, 0x08, 0x9e, 0x22, 0x5c, 0x04, 0x40,
            0x00, 0x00, 0x03, 0x00, 0x40, 0x00, 0x00, 0x03, 0x02, 0x83, 0xc6, 0x0c, 0x65, 0x80,
        ];
        let phone = Size {
            width: 498,
            height: 1080,
        };
        let coded = Size {
            width: 512,
            height: 1088,
        };
        let expected = Sizes {
            coded,
            shown: phone,
        };
        assert_eq!(sizes(&real), Some(expected));
    }

    #[test]
    fn parameters_get_start_codes() {
        let one = sps(1920, 1080);
        let (all, sizes) = parameters(&record(&one)).unwrap();
        assert_eq!((sizes.shown.width, sizes.coded.height), (1920, 1088));
        assert_eq!(all, [&START[..], &one, &START, &[0x68, 1, 2]].concat());
    }

    #[test]
    fn parts_get_start_codes() {
        let mut picture = vec![0, 0, 0, 2, 0x65, 9, 0, 0, 0, 1, 7];
        assert_eq!(mark_parts(&mut picture), Some(true));
        assert_eq!(mark_parts(&mut [0, 0, 0, 1, 0x61]), Some(false));
        assert_eq!(picture, [0, 0, 0, 1, 0x65, 9, 0, 0, 0, 1, 7]);
        let bad: [&[u8]; 5] = [
            &[],
            &[0, 0, 0],
            &[0, 0, 0, 2, 1],
            &[0, 0, 0, 0],
            &[255, 255, 255, 255, 1],
        ];
        for bad in bad {
            assert_eq!(mark_parts(&mut bad.to_vec()), None, "{bad:?}");
        }
    }

    #[test]
    fn damaged_ones_never_crash() {
        for bad in damaged(&record(&sps(498, 1080)), 50_000) {
            let _ = parameters(&bad);
        }
    }
}
