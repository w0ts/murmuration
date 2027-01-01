//! HDZero's lossless recordings (OFDM_0006.cells, OFDM_0006_2.cells ...): what one is, read from its first and its last
//! picture. Playing one, or making a video of it, is done by HDZero's own program. The format: forks/open_ofdm,
//! view/cells_file.h.

use std::fs::File;
use std::os::unix::fs::FileExt;
use std::path::Path;

use crate::movie::{self, Movie, State, SINCE_1904};

/// Files of one recording at most
pub const PARTS: usize = 20;

const MAGIC: u32 = 0x4c43_464f;
const PICTURE: u16 = 1;
const ALIGN: u64 = 4096;
/// Bytes a picture
const MOST: u32 = 4 << 20;
/// Places where the next picture may begin: 4 MB of damage
const LOOKS: u64 = 1024;

/// Which file of a recording has this name: 1 the first, 2 its second ... `None`: it is no such file
pub fn part(name: &str) -> Option<usize> {
    let rest = name.strip_prefix("OFDM_")?.strip_suffix(".cells")?;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match rest.split_once('_') {
        None => digits(rest).then_some(1),
        Some((number, part)) if digits(number) && digits(part) && !part.starts_with('0') => part.parse().ok().filter(|p| (2..=PARTS).contains(p)),
        _ => None,
    }
}

struct Head {
    size: u32,
    seq: u32,
    us: u64,
    /// The time of day, us since 1970
    clock: u64,
    w: u16,
    h: u16,
    period_ns: u32,
}

fn head(file: &File, at: u64, end: u64) -> Option<Head> {
    let mut b = [0u8; 128];
    file.read_exact_at(&mut b, at).ok()?;
    let half = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let word = |i: usize| u32::from(half(i)) | u32::from(half(i + 2)) << 16;
    let long = |i: usize| u64::from(word(i)) | u64::from(word(i + 4)) << 32;
    let h = Head { size: word(8), seq: word(12), us: long(16), clock: long(24), w: half(36), h: half(38), period_ns: word(120) };
    let whole = word(0) == MAGIC && half(6) == PICTURE && h.size > 0 && u64::from(h.size).is_multiple_of(ALIGN) && h.size <= MOST;
    (whole && at + u64::from(h.size) <= end && h.w > 0 && h.h > 0).then_some(h)
}

/// Room for whole pictures, in steps where one may begin
fn steps(file: &File) -> Option<u64> {
    Some(file.metadata().ok()?.len() / ALIGN)
}

fn first(path: &Path) -> Option<Head> {
    let file = movie::open(path).ok()?;
    let n = steps(&file)?;
    (0..n.min(LOOKS)).find_map(|i| head(&file, i * ALIGN, n * ALIGN))
}

fn last(path: &Path) -> Option<Head> {
    let file = movie::open(path).ok()?;
    let n = steps(&file)?;
    (n.saturating_sub(LOOKS)..n).rev().find_map(|i| head(&file, i * ALIGN, n * ALIGN))
}

/// The first and the last file, the same one when there is no other
pub fn read(first_file: &Path, last_file: &Path) -> Movie {
    let whole = first(first_file).zip(last(last_file)).filter(|(a, b)| b.us > a.us);
    let Some((a, b)) = whole else { return Movie { state: State::Broken, ..Movie::default() } };
    let us = b.us - a.us;
    // older ones do not say the camera's rate: then it is counted
    let rate = match u64::from(a.period_ns) {
        0 => (u64::from(b.seq.wrapping_sub(a.seq)) * 1_000_000 + us / 2) / us,
        period => (1_000_000_000 + period / 2) / period,
    };
    Movie {
        made: i64::try_from(a.clock / 1_000_000).ok().and_then(|s| u32::try_from(s + SINCE_1904).ok()).filter(|_| a.clock > 0).unwrap_or(0),
        state: State::Good,
        w: a.w.into(),
        h: a.h.into(),
        sound: false,
        data: false,
        rate: i32::try_from(rate).unwrap_or(i32::MAX),
        ms: i64::try_from(us / 1000).unwrap_or(i64::MAX),
        codec: "lossless".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn names() {
        let parts = ["OFDM_0006.cells", "OFDM_0006_2.cells", "OFDM_6_20.cells"].map(part);
        assert_eq!(parts, [Some(1), Some(2), Some(20)]);
        for no in [
            "OFDM_.cells",
            "OFDM_x.cells",
            "OFDM_1_1.cells",
            "OFDM_1_21.cells",
            "OFDM_1_02.cells",
            "OFDM_1.cells.new",
            "OFDM_1.mp4",
            "OFDM_1_2_3.cells",
            "OFDM_1_x.cells",
            "DJI_0001.cells",
            "",
        ] {
            assert_eq!(part(no), None, "{no}");
        }
    }

    fn picture(seq: u32, us: u64, period_ns: u32) -> Vec<u8> {
        let mut b = vec![0; 2 * ALIGN as usize];
        for (at, word) in [(0, MAGIC), (4, 1 << 16), (8, 8192), (12, seq), (16, us as u32), (20, (us >> 32) as u32), (36, 960 | 720 << 16), (120, period_ns)] {
            b[at..at + 4].copy_from_slice(&word.to_le_bytes());
        }
        b
    }

    #[test]
    fn a_recording() {
        let root = Folder::new("cells");
        let file = |pictures: &[Vec<u8>]| {
            root.put("a", pictures.concat(), 1);
            let m = read(&root.path("a"), &root.path("a"));
            (m.state, m.w, m.h, m.rate, m.ms)
        };
        let hole = vec![7; 3 * ALIGN as usize];
        let (a, b) = (picture(0, 5 << 32, 16_666_667), picture(120, (5 << 32) + 2_000_000, 0));
        assert_eq!(file(&[a.clone(), b.clone()]), (State::Good, 960, 720, 60, 2000));
        assert_eq!(file(&[hole.clone(), a.clone(), b.clone(), hole.clone(), vec![1; 9]]), (State::Good, 960, 720, 60, 2000));
        assert_eq!(file(&[picture(0, 5 << 32, 0), b.clone()]).3, 60);
        // the last picture is only half there: the one before it counts
        let half = picture(240, (5 << 32) + 4_000_000, 0)[..ALIGN as usize].to_vec();
        assert_eq!(file(&[a.clone(), b.clone(), half]).4, 2000);
        assert_eq!(file(&[a[..100].to_vec()]).0, State::Broken);
        // in two files
        root.put("1", &a, 1);
        root.put("2", &b, 1);
        let of = |first: &str, last: &str| read(&root.path(first), &root.path(last));
        assert_eq!((of("1", "2").state, of("1", "2").ms), (State::Good, 2000));
        for (first, last) in [("2", "1"), ("none", "2"), ("1", "none"), ("1", ".")] {
            assert_eq!(of(first, last).state, State::Broken, "{first} to {last}");
        }
        for broken in [&[a.clone()][..], &[b, a], &[hole], &[]] {
            assert_eq!(file(broken).0, State::Broken);
        }
    }
}
