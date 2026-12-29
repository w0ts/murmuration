//! DJI's picture in the packets that a TV wants. Nothing is encoded again: only the marks between the parts change.

use std::io;

use super::source::Unit;
use crate::display::Size;
use crate::h264;
use crate::line::Sealer;

const HEAD: usize = 128;
const TAG: usize = 16;
const PICTURE: u8 = 0;
const PARAMETERS: u8 = 1;
const BEAT: u8 = 2;
const IS_KEY: u8 = 0x10;
const H264: [u8; 2] = [0x16, 1];
const NO_CODEC: u8 = 0x1e;

const KEY: u8 = 5;
const SPS: u8 = 7;
const PPS: u8 = 8;
/// Marks where a picture begins. The packets do that already.
const BORDER: u8 = 9;
/// Apple's own senders put this behind the parameters.
const TAIL: [u8; 4] = [2, 0, 0, 0];

pub struct Packer {
    sealer: Sealer,
    /// `avcC`, as the TV has it.
    record: Vec<u8>,
    pub size: Option<Size>,
}

/// The parts of a picture between start codes.
fn parts(all: &[u8]) -> Vec<&[u8]> {
    let mut starts: Vec<usize> = vec![];
    let mut at = 0;
    while let Some(found) = all
        .get(at..)
        .and_then(|r| r.windows(3).position(|w| w == [0, 0, 1]))
    {
        at += found + 3;
        starts.push(at);
    }
    let ends = starts.iter().skip(1).map(|s| s - 3).chain([all.len()]);
    let parts = starts.iter().zip(ends).map(|(start, end)| {
        let part = &all[*start..end];
        // a part never ends with a zero: these belong to the next mark
        let zeros = part.iter().rev().take_while(|b| **b == 0).count();
        &part[..part.len() - zeros]
    });
    parts.filter(|p| !p.is_empty()).collect()
}

fn kind(part: &[u8]) -> u8 {
    part.first().map_or(0, |b| b & 31)
}

fn record(sps: &[u8], pps: &[u8]) -> Option<Vec<u8>> {
    let [_, profile, limits, level, ..] = sps else {
        return None;
    };
    let with_length = |part: &[u8]| {
        let long = u16::try_from(part.len()).ok()?;
        Some([&long.to_be_bytes(), part].concat())
    };
    let head = [1, *profile, *limits, *level, 0xff, 0xe1];
    let (sps, pps) = (with_length(sps)?, with_length(pps)?);
    Some([&head[..], &sps, &[1], &pps, &TAIL].concat())
}

fn head(kind: u8, body: usize, stamp: u64) -> [u8; HEAD] {
    let mut head = [0; HEAD];
    head[..4].copy_from_slice(&(body as u32).to_le_bytes());
    head[4] = kind;
    head[8..16].copy_from_slice(&stamp.to_le_bytes());
    head
}

/// Says that we are still there.
pub fn beat() -> [u8; HEAD] {
    let mut head = head(BEAT, 0, 0);
    head[6] = NO_CODEC;
    head
}

impl Packer {
    pub fn new(key: &[u8; 32]) -> Self {
        Packer {
            sealer: Sealer::new(key),
            record: vec![],
            size: None,
        }
    }

    /// `due`: when to show it, and on which clock. Empty: nothing for the TV in it, or its parameters are not known yet.
    pub fn pack(&mut self, unit: &Unit, due: (u64, u64)) -> io::Result<Vec<u8>> {
        let parts = parts(&unit.data);
        let mut out = self.parameters(&parts, due.0).unwrap_or_default();
        let shown = |p: &&&[u8]| ![SPS, PPS, BORDER].contains(&kind(p));
        let mut body: Vec<u8> = vec![];
        for part in parts.iter().filter(shown) {
            body.extend_from_slice(&(part.len() as u32).to_be_bytes());
            body.extend_from_slice(part);
        }
        if self.size.is_none() || body.is_empty() {
            return Ok(out);
        }
        let mut head = head(PICTURE, body.len() + TAG, due.0);
        head[5] = if parts.iter().any(|p| kind(p) == KEY) {
            IS_KEY
        } else {
            0
        };
        head[40..48].copy_from_slice(&due.1.to_le_bytes());
        let tag = self.sealer.seal(&head, &mut body)?;
        out.extend_from_slice(&head);
        out.extend_from_slice(&body);
        out.extend_from_slice(&tag);
        Ok(out)
    }

    /// Only when they are new.
    fn parameters(&mut self, parts: &[&[u8]], stamp: u64) -> Option<Vec<u8>> {
        let first = |wanted| parts.iter().find(|p| kind(p) == wanted);
        let record = record(first(SPS)?, first(PPS)?)?;
        if record == self.record {
            return None;
        }
        let size = h264::parameters(&record)?.1.shown;
        let mut head = head(PARAMETERS, record.len(), stamp);
        head[6..8].copy_from_slice(&H264);
        let sides = [size.width as f32, size.height as f32].map(f32::to_le_bytes);
        for at in [16, 40, 56] {
            head[at..at + 8].copy_from_slice(&sides.concat());
        }
        let packet = [&head, &record[..]].concat();
        self.record = record;
        self.size = Some(size);
        Some(packet)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::testing::{damaged, sps};
    use crate::tv::testing::{marked, PARTS};

    fn unit(data: Vec<u8>) -> Unit {
        Unit {
            data,
            at: Instant::now(),
            key: true,
        }
    }

    #[test]
    fn parts_are_found_with_long_and_short_marks() {
        let all = [
            0, 0, 0, 1, 0x67, 1, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x65, 3, 0, 0,
        ];
        assert_eq!(parts(&all), [&[0x67, 1][..], &[0x68, 2], &[0x65, 3]]);
        assert!(parts(&[1, 2, 3]).is_empty() && parts(&[]).is_empty());
    }

    #[test]
    fn a_key_picture_brings_its_parameters_once() {
        let mut packer = Packer::new(&[1; 32]);
        let late = unit(marked(&[&[0x61, 1]]));
        assert!(
            packer.pack(&late, (1, 0)).unwrap().is_empty(),
            "no parameters yet"
        );
        let sps = sps(1920, 1080);
        let key = unit(marked(&[&[9, 0x10], &sps, PARTS[0], PARTS[1], PARTS[2]]));
        let all = packer.pack(&key, (0x1_0000_0002, 9)).unwrap();
        let long = u32::from_le_bytes(all[..4].try_into().unwrap()) as usize;
        let (config, picture) = all.split_at(HEAD + long);
        assert_eq!(config[4..8], [1, 0, 0x16, 1]);
        assert_eq!(
            config[16..24],
            [1920f32, 1080.0].map(f32::to_le_bytes).concat()
        );
        assert!(config.ends_with(&TAIL));
        assert_eq!(config[8..16], picture[8..16]);
        assert_eq!(picture[4..6], [0, IS_KEY]);
        assert_eq!(picture[40..48], 9u64.to_le_bytes());
        let mut body = picture[HEAD..].to_vec();
        let mut opener = Sealer::new(&[1; 32]);
        let inner = opener.open(&picture[..HEAD], &mut body).unwrap();
        let expected = [&[0, 0, 0, 3][..], PARTS[1], &[0, 0, 0, 2], PARTS[2]].concat();
        assert_eq!(inner, expected);
        assert_eq!(packer.size.unwrap().height, 1080);
        let again = packer.pack(&key, (3, 9)).unwrap();
        assert_eq!(again.len(), picture.len(), "the parameters are the same");
    }

    #[test]
    fn damaged_pictures_never_crash() {
        let good = marked(&[&sps(1920, 1080), PARTS[0], PARTS[1], PARTS[2]]);
        for bad in damaged(&good, 20_000) {
            assert!(Packer::new(&[1; 32]).pack(&unit(bad), (1, 0)).is_ok());
        }
    }
}
