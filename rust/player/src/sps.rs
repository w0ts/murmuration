//! How large a picture is, from the video itself (its sequence parameter set): H.264 7.3.2.1.1, H.265 7.3.2.2. The decoder
//! writes that much, whatever the file's index says.

use crate::source::Codec;

/// No picture has a longer side
const SIDE_MOST: u32 = 16384;

/// Shown, and stored with what is cut off at the edges
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub w: i32,
    pub h: i32,
    pub coded_w: i32,
    pub coded_h: i32,
}

/// A part of a picture's data, without start code: is it a set?
pub fn is_set(codec: Codec, part: &[u8]) -> bool {
    part.first().is_some_and(|b| match codec {
        Codec::H264 => b & 31 == 7,
        Codec::H265 => b >> 1 & 63 == 33,
    })
}

/// None: broken, or not 8 bit 4:2:0
pub fn read(codec: Codec, part: &[u8]) -> Option<Size> {
    if !is_set(codec, part) {
        return None;
    }
    let head = match codec {
        Codec::H264 => 1,
        Codec::H265 => 2,
    };
    let mut bits = Bits { bytes: part.get(head..)?, at: 0, bit: 0, zeros: 0 };
    match codec {
        Codec::H264 => h264(&mut bits),
        Codec::H265 => h265(&mut bits),
    }
}

/// Over the 3 of "0 0 3" it goes. None: there are no more
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
    bit: u32,
    zeros: u32,
}

impl Bits<'_> {
    fn one(&mut self) -> Option<bool> {
        if self.bit == 0 && self.zeros >= 2 && self.bytes.get(self.at) == Some(&3) {
            self.at += 1;
            self.zeros = 0;
        }
        let byte = *self.bytes.get(self.at)?;
        let bit = byte >> (7 - self.bit) & 1 == 1;
        self.bit += 1;
        if self.bit == 8 {
            self.zeros = if byte == 0 { self.zeros + 1 } else { 0 };
            self.at += 1;
            self.bit = 0;
        }
        Some(bit)
    }

    /// At most 32
    fn take(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0, |v, _| Some(v << 1 | u32::from(self.one()?)))
    }

    fn skip(&mut self, count: u32) -> Option<()> {
        (0..count).try_for_each(|_| self.one().map(|_| ()))
    }

    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.one()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1u32 << zeros) - 1 + self.take(zeros)?)
    }

    fn se(&mut self) -> Option<i64> {
        let v = i64::from(self.ue()?);
        Some(if v & 1 == 1 { v / 2 + 1 } else { -(v / 2) })
    }
}

fn skip_list(bits: &mut Bits, size: usize) -> Option<()> {
    let (mut last, mut next) = (8, 8);
    for _ in 0..size {
        if next != 0 {
            next = (last + bits.se()?) & 255;
        }
        if next != 0 {
            last = next;
        }
    }
    Some(())
}

/// What is cut off, in steps of 2 pixels (4:2:0), or of 4 lines for H.264's half pictures
fn cut(bits: &mut Bits, coded_w: i32, coded_h: i32, lines: i32) -> Option<Size> {
    let mut sides = [0; 4];
    if bits.one()? {
        for side in &mut sides {
            *side = bits.ue().filter(|n| *n <= SIDE_MOST)? as i32;
        }
    }
    let [left, right, top, bottom] = sides;
    let size = Size { w: coded_w - 2 * (left + right), h: coded_h - lines * (top + bottom), coded_w, coded_h };
    (size.w > 0 && size.h > 0).then_some(size)
}

/// These profiles say the format, too
const WITH_FORMAT: [u32; 13] = [100, 110, 122, 244, 44, 83, 86, 118, 128, 138, 139, 134, 135];

fn h264(bits: &mut Bits) -> Option<Size> {
    let profile = bits.take(8)?;
    bits.skip(16)?;
    bits.ue()?;
    if WITH_FORMAT.contains(&profile) {
        if bits.ue()? != 1 || bits.ue()? != 0 || bits.ue()? != 0 {
            return None;
        }
        bits.skip(1)?;
        if bits.one()? {
            for list in 0..8 {
                if bits.one()? {
                    skip_list(bits, if list < 6 { 16 } else { 64 })?;
                }
            }
        }
    }
    bits.ue()?;
    order(bits)?;
    bits.ue()?;
    bits.skip(1)?;
    let (w, h, whole) = (bits.ue()?, bits.ue()?, bits.one()?);
    if !whole {
        bits.skip(1)?;
    }
    bits.skip(1)?;
    if w >= SIDE_MOST / 16 || h >= SIDE_MOST / 32 {
        return None;
    }
    let (halves, lines) = if whole { (1, 2) } else { (2, 4) };
    cut(bits, (w as i32 + 1) * 16, (h as i32 + 1) * 16 * halves, lines)
}

/// H.264: in which order the pictures come, which nobody asks here
fn order(bits: &mut Bits) -> Option<()> {
    match bits.ue()? {
        0 => bits.ue().map(|_| ()),
        1 => {
            bits.skip(1)?;
            bits.se()?;
            bits.se()?;
            let n = bits.ue().filter(|n| *n <= 255)?;
            (0..n).try_for_each(|_| bits.se().map(|_| ()))
        }
        2 => Some(()),
        _ => None,
    }
}

fn h265(bits: &mut Bits) -> Option<Size> {
    bits.skip(4)?;
    let layers = bits.take(3).filter(|n| *n <= 6)?;
    bits.skip(1)?;
    // profile, tier, level
    bits.skip(12 * 8)?;
    let mut more = 0;
    for _ in 0..layers {
        more += if bits.one()? { 11 } else { 0 };
        more += u32::from(bits.one()?);
    }
    if layers > 0 {
        bits.skip(2 * (8 - layers))?;
    }
    bits.skip(more * 8)?;
    bits.ue()?;
    if bits.ue()? != 1 {
        return None;
    }
    let mut side = || bits.ue().filter(|n| (1..=SIDE_MOST).contains(n)).map(|n| n as i32);
    let (w, h) = (side()?, side()?);
    let size = cut(bits, w, h, 2)?;
    // 8 bit
    (bits.ue()? == 0 && bits.ue()? == 0).then_some(size)
}
