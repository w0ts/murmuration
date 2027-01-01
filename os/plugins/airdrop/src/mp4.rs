//! The goggles' finished H.264 as one endless MP4 file (ISO 14496-12 and -15, a piece for each picture), for players that open a link:
//! VLC, OBS, and a `<video>` in a page. `film.js` makes the same in the page.

/// Of the panel: when the video does not say it in a way that we read. Players take the true one from the video itself.
pub const SIZE: [u16; 2] = [1920, 1080];
/// What the first picture is said to last, in ms, and the most that one is after a pause.
const LONG: u32 = 21;
const LONGEST: u32 = 200;
/// Of each new distance between two pictures so much counts.
const PART: u32 = 8;
const SPS: u8 = 7;
const PPS: u8 = 8;
/// It marks where a picture begins, which each piece says already.
const MARK: u8 = 9;
const KEY: u32 = 0x0200_0000;
const NO_KEY: u32 = 0x0101_0000;

/// Where the parts between the start codes are, without the zeros behind them.
pub fn parts(data: &[u8]) -> Vec<(u32, u32)> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= data.len() {
        match data[i + 2] {
            2.. => i += 3,
            1 if data[i] == 0 && data[i + 1] == 0 => {
                starts.push(i);
                i += 3;
            }
            _ => i += 1,
        }
    }
    let ends = starts.iter().skip(1).copied().chain([data.len()]);
    let whole = starts.iter().zip(ends).map(|(start, end)| {
        let from = start + 3;
        let zeros = data[from..end].iter().rev().take_while(|b| **b == 0);
        (from as u32, (end - zeros.count()) as u32)
    });
    whole.filter(|(from, to)| from < to).collect()
}

/// How large the pictures are behind these parameters (H.264, 7.3.2.1.1). `None`: they use what no encoder here does.
pub fn size(data: &[u8], parts: &[(u32, u32)]) -> Option<[u16; 2]> {
    let mut all = parts.iter().map(|(a, b)| &data[*a as usize..*b as usize]);
    let sps = all.find(|p| p[0] & 31 == SPS)?;
    let mut bits = Bits::new(sps.get(4..)?);
    bits.number()?;
    if [100, 110, 122, 244, 44].contains(&sps[1]) {
        // other than half the colours in both directions, and own tables
        if bits.number()? != 1 {
            return None;
        }
        bits.number()?;
        bits.number()?;
        bits.next()?;
        if bits.next()? == 1 {
            return None;
        }
    }
    bits.number()?;
    match bits.number()? {
        0 => drop(bits.number()?),
        2 => {}
        _ => return None,
    }
    bits.number()?;
    bits.next()?;
    let (w, h) = (bits.number()? + 1, bits.number()? + 1);
    let halves = 2 - bits.next()?;
    if halves == 2 {
        bits.next()?;
    }
    bits.next()?;
    let mut cut = [0; 4];
    if bits.next()? == 1 {
        for one in &mut cut {
            *one = bits.number()?;
        }
    }
    let [left, right, top, bottom] = cut;
    let w = (w * 16).checked_sub(2 * (left + right))?;
    let h = (h * 16 * halves).checked_sub(2 * halves * (top + bottom))?;
    let good = |n: u32| u16::try_from(n).ok().filter(|n| (16..=4096).contains(n));
    Some([good(w)?, good(h)?])
}

/// One after the other, without the bytes that only keep a start code out.
struct Bits {
    all: Vec<u8>,
    at: usize,
}

impl Bits {
    fn new(from: &[u8]) -> Self {
        let is_kept = |(i, b): &(usize, &u8)| !(**b == 3 && *i >= 2 && from[i - 2..*i] == [0, 0]);
        let all = from.iter().enumerate().filter(is_kept).map(|(_, b)| *b);
        Bits {
            all: all.collect(),
            at: 0,
        }
    }
    fn next(&mut self) -> Option<u32> {
        let byte = self.all.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit.into())
    }
    /// Exp-Golomb. None here is large.
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.next()? == 0 {
            zeros += 1;
            if zeros > 15 {
                return None;
            }
        }
        let mut n = 1;
        for _ in 0..zeros {
            n = n << 1 | self.next()?;
        }
        Some(n - 1)
    }
}

/// What one player has had.
#[derive(Default)]
pub struct Mp4 {
    /// The parameters that were said in the beginning, one after the other.
    said: Vec<u8>,
    /// Others came: from then on each key picture brings its own. Another encoder makes the video, or one of another size.
    is_changed: bool,
    pieces: u32,
    /// The time of the last picture: the goggles', and in the file.
    last: u32,
    at: u64,
    /// How far apart they come lately, in ms times [`PART`]. 0: not known yet.
    apart: u32,
}

impl Mp4 {
    /// `ms`: the goggles' clock, which begins again after 49 days. `parts`: as [`parts`] finds them in `data`. Nothing comes before
    /// the first key picture.
    pub fn add(
        &mut self,
        out: &mut Vec<u8>,
        ms: u32,
        is_key: bool,
        data: &[u8],
        parts: &[(u32, u32)],
    ) {
        let of = |(from, to): &(u32, u32)| &data[*from as usize..*to as usize];
        let kind = |part: &[u8]| part[0] & 31;
        let is_set = |part: &[u8]| [SPS, PPS].contains(&kind(part));
        if self.pieces == 0 {
            let find = |wanted| parts.iter().map(of).find(|p| kind(p) == wanted);
            let (true, Some(sps), Some(pps)) = (is_key, find(SPS), find(PPS)) else {
                return;
            };
            if sps.len() < 4 {
                return;
            }
            self.said = [sps, pps].concat();
            let size = size(data, parts).unwrap_or(SIZE);
            beginning(out, size, sps, pps);
        } else {
            let since = ms.wrapping_sub(self.last).max(1);
            self.at += u64::from(since);
            let since = since.min(LONGEST);
            self.apart = match self.apart {
                0 => since * PART,
                before => before - before / PART + since,
            };
        }
        if is_key && !self.is_changed {
            let own = parts.iter().map(of).filter(|p| is_set(p));
            self.is_changed = !own.clone().flatten().eq(&self.said) && own.count() > 0;
        }
        let brings = is_key && self.is_changed;
        self.last = ms;
        self.pieces = self.pieces.wrapping_add(1).max(1);
        let kept = || {
            parts
                .iter()
                .map(of)
                .filter(|p| kind(p) != MARK && (brings || !is_set(p)))
        };
        let long: usize = kept().map(|p| p.len() + 4).sum();
        self.head(out, is_key, long as u32);
        put(out, &[long as u32 + 8]);
        out.extend(b"mdat");
        for part in kept() {
            put(out, &[part.len() as u32]);
            out.extend(part);
        }
    }

    /// What the next picture's time says better, once it is there. Too little, and players show it late.
    fn lasts(&self) -> u32 {
        match self.apart {
            0 => LONG,
            apart => apart.div_ceil(PART),
        }
    }

    fn head(&self, out: &mut Vec<u8>, is_key: bool, long: u32) {
        let from = out.len();
        let mut offset_at = 0;
        boxed(out, b"moof", |out| {
            boxed(out, b"mfhd", |out| put(out, &[0, self.pieces]));
            boxed(out, b"traf", |out| {
                boxed(out, b"tfhd", |out| put(out, &[0x02_0000, 1]));
                boxed(out, b"tfdt", |out| {
                    put(out, &[0x0100_0000, (self.at >> 32) as u32, self.at as u32]);
                });
                boxed(out, b"trun", |out| {
                    put(out, &[0x0701, 1]);
                    offset_at = out.len();
                    put(
                        out,
                        &[0, self.lasts(), long, if is_key { KEY } else { NO_KEY }],
                    );
                });
            });
        });
        // the data lies behind this box and the next one's head
        let offset = (out.len() - from + 8) as u32;
        out[offset_at..offset_at + 4].copy_from_slice(&offset.to_be_bytes());
    }
}

fn put(out: &mut Vec<u8>, all: &[u32]) {
    out.extend(all.iter().flat_map(|n| n.to_be_bytes()));
}

fn put_short(out: &mut Vec<u8>, all: &[u16]) {
    out.extend(all.iter().flat_map(|n| n.to_be_bytes()));
}

fn zeros(out: &mut Vec<u8>, n: usize) {
    out.resize(out.len() + n, 0);
}

fn boxed(out: &mut Vec<u8>, name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let at = out.len();
    put(out, &[0]);
    out.extend(name);
    fill(out);
    let long = (out.len() - at) as u32;
    out[at..at + 4].copy_from_slice(&long.to_be_bytes());
}

const MATRIX: [u32; 9] = [0x1_0000, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000];

/// A thousand to the second, one track, no length.
fn beginning(out: &mut Vec<u8>, size: [u16; 2], sps: &[u8], pps: &[u8]) {
    boxed(out, b"ftyp", |out| {
        out.extend(b"iso5\0\0\0\0iso5");
    });
    boxed(out, b"moov", |out| {
        boxed(out, b"mvhd", |out| {
            put(out, &[0, 0, 0, 1000, 0, 0x1_0000]);
            put_short(out, &[256]);
            zeros(out, 10);
            put(out, &MATRIX);
            zeros(out, 24);
            put(out, &[2]);
        });
        boxed(out, b"trak", |out| {
            boxed(out, b"tkhd", |out| {
                put(out, &[3, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
                put(out, &MATRIX);
                put(out, &size.map(|n| u32::from(n) << 16));
            });
            boxed(out, b"mdia", |out| track(out, size, sps, pps));
        });
        boxed(out, b"mvex", |out| {
            boxed(out, b"trex", |out| put(out, &[0, 1, 1, 0, 0, 0]));
        });
    });
}

fn track(out: &mut Vec<u8>, size: [u16; 2], sps: &[u8], pps: &[u8]) {
    boxed(out, b"mdhd", |out| {
        put(out, &[0, 0, 0, 1000, 0]);
        put_short(out, &[0x55c4, 0]);
    });
    boxed(out, b"hdlr", |out| {
        put(out, &[0, 0]);
        out.extend(b"vide");
        zeros(out, 13);
    });
    boxed(out, b"minf", |out| {
        boxed(out, b"vmhd", |out| put(out, &[1, 0, 0]));
        boxed(out, b"dinf", |out| {
            boxed(out, b"dref", |out| {
                put(out, &[0, 1]);
                boxed(out, b"url ", |out| put(out, &[1]));
            });
        });
        boxed(out, b"stbl", |out| {
            boxed(out, b"stsd", |out| {
                put(out, &[0, 1]);
                boxed(out, b"avc1", |out| avc(out, size, sps, pps));
            });
            // all of it comes in the pieces
            for (name, n) in [(b"stts", 2), (b"stsc", 2), (b"stsz", 3), (b"stco", 2)] {
                boxed(out, name, |out| zeros(out, 4 * n));
            }
        });
    });
}

fn avc(out: &mut Vec<u8>, size: [u16; 2], sps: &[u8], pps: &[u8]) {
    zeros(out, 6);
    put_short(out, &[1]);
    zeros(out, 16);
    put_short(out, &size);
    put(out, &[0x48_0000, 0x48_0000, 0]);
    put_short(out, &[1]);
    zeros(out, 32);
    put_short(out, &[24, 0xffff]);
    boxed(out, b"avcC", |out| {
        out.extend([1, sps[1], sps[2], sps[3], 0xff, 0xe1]);
        for (count, set) in [(None, sps), (Some(1), pps)] {
            out.extend(count);
            put_short(out, &[set.len() as u16]);
            out.extend(set);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETS: &[u8] = b"\0\0\0\x01\x67\x64\0\x34\xac\0\0\0\x01\x68\xee";

    /// The boxes one after the other, and what is in each.
    fn boxes(mut all: &[u8]) -> Vec<(String, &[u8])> {
        let mut found = vec![];
        while !all.is_empty() {
            let long = u32::from_be_bytes(all[..4].try_into().unwrap()) as usize;
            found.push((String::from_utf8_lossy(&all[4..8]).into(), &all[8..long]));
            all = &all[long..];
        }
        found
    }
    fn add(mp4: &mut Mp4, ms: u32, is_key: bool, data: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        mp4.add(&mut out, ms, is_key, data, &parts(data));
        out
    }

    #[test]
    fn the_parts_between_the_codes() {
        let data = b"\0\0\0\x01\x09\x10\0\0\x01\x65\0\0\x02\0\0\0\0\x01\x41";
        let found: Vec<&[u8]> = parts(data)
            .iter()
            .map(|(a, b)| &data[*a as usize..*b as usize])
            .collect();
        assert_eq!(found, [&b"\x09\x10"[..], b"\x65\0\0\x02", b"\x41"]);
        for none in [&b""[..], b"\0\0", b"\0\0\x01", b"\0\0\0\0", b"abc"] {
            assert!(parts(none).is_empty());
        }
    }

    #[test]
    fn the_size_is_in_the_parameters() {
        let of = |sps: &[u8]| {
            let data = [b"\0\0\0\x01", sps].concat();
            size(&data, &parts(&data))
        };
        // DJI's, and two from x264
        let dji = &[
            0x67, 0x64, 0x00, 0x34, 0xac, 0xb4, 0x03, 0xc0, 0x11, 0x3f, 0x2e, 0x02, 0x20, 0x00,
            0x00, 0x03, 0x00, 0x20, 0x00, 0x00, 0x0c, 0x01, 0xe3, 0x06, 0x54,
        ];
        let half = &[
            0x67, 0x4d, 0x40, 0x1f, 0xec, 0xa0, 0x78, 0x08, 0xbf, 0x2e, 0x02, 0x20, 0x00, 0x00,
            0x03, 0x00, 0x20, 0x00, 0x00, 0x07, 0x81, 0xe3, 0x06, 0x32, 0xc0,
        ];
        let other = &[
            0x67, 0x64, 0x00, 0x1f, 0xac, 0xb4, 0x02, 0x80, 0x2d, 0xd8, 0x0b, 0x50, 0x10, 0x10,
            0x14, 0x00, 0x00, 0x03, 0x00, 0x04, 0x00, 0x00, 0x03, 0x00, 0xf2, 0x3c, 0x60, 0xca,
            0x80,
        ];
        assert_eq!(of(dji), Some(SIZE));
        assert_eq!(of(half), Some([960, 536]));
        assert_eq!(of(other), Some([1280, 720]));
        for bad in [
            &b"\x67\x64\0\x34"[..],
            b"\x67\x64\0\x34\0\0\0\0\0\0",
            b"\x68",
            b"\x67",
        ] {
            assert_eq!(of(bad), None);
        }
    }

    #[test]
    fn it_begins_with_a_key_picture_and_each_has_its_time() {
        let mut mp4 = Mp4::default();
        let next = b"\0\0\0\x01\x41abc";
        assert!(add(&mut mp4, 5, false, next).is_empty());
        assert!(
            add(&mut mp4, 5, true, b"\0\0\x01\x65").is_empty(),
            "no parameters"
        );
        let first = add(
            &mut mp4,
            u32::MAX,
            true,
            &[SETS, b"\0\0\x01\x65key"].concat(),
        );
        let names: Vec<_> = boxes(&first).into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["ftyp", "moov", "moof", "mdat"]);
        assert_eq!(boxes(&first)[3].1, b"\0\0\0\x04\x65key");
        assert!(first
            .windows(9)
            .any(|w| w == b"\x01\x64\0\x34\xff\xe1\0\x05\x67"));
        // the clock has begun again
        let second = add(&mut mp4, 20, false, next);
        let all = boxes(&second);
        assert_eq!(all[1].1, b"\0\0\0\x04\x41abc");
        let traf = boxes(all[0].1)[1].1;
        let (time, run) = (boxes(traf)[1].1, boxes(traf)[2].1);
        assert_eq!(time[4..], 21u64.to_be_bytes());
        let offset = u32::from_be_bytes(run[8..12].try_into().unwrap()) as usize;
        assert_eq!(&second[offset..], all[1].1);
    }

    /// The front camera opens or closes: another encoder makes the video, of another size. The player's connection stays.
    #[test]
    fn from_other_parameters_on_each_key_picture_brings_its_own() {
        let mut mp4 = Mp4::default();
        let first = [SETS, b"\0\0\x01\x65key"].concat();
        add(&mut mp4, 0, true, &first);
        let only = |piece: &[u8]| boxes(piece)[1].1.to_vec();
        assert_eq!(
            only(&add(&mut mp4, 20, true, &first)),
            b"\0\0\0\x04\x65key",
            "the same"
        );
        let other = b"\0\0\x01\x67\x64\0\x1f\xac\0\0\x01\x68\xee\x3c\0\0\x01\x65oth";
        let brings = b"\0\0\0\x05\x67\x64\0\x1f\xac\0\0\0\x03\x68\xee\x3c\0\0\0\x04\x65oth";
        assert_eq!(only(&add(&mut mp4, 40, true, other)), brings);
        assert_eq!(
            only(&add(&mut mp4, 60, false, b"\0\0\x01\x41abc")),
            b"\0\0\0\x04\x41abc"
        );
        // and back: the beginning is long forgotten by the player's decoder
        assert!(only(&add(&mut mp4, 80, true, &first)).len() > 8);
    }

    /// VLC shows a picture too late when the ones before it were said to last less than they did.
    #[test]
    fn a_picture_lasts_as_long_as_they_come_apart() {
        let long = |piece: &[u8]| {
            let all = boxes(piece);
            let traf = boxes(all.iter().find(|(name, _)| name == "moof").unwrap().1)[1].1;
            u32::from_be_bytes(boxes(traf)[2].1[12..16].try_into().unwrap())
        };
        for apart in [21, 33, 66, 100] {
            let mut mp4 = Mp4::default();
            let mut last = long(&add(
                &mut mp4,
                0,
                true,
                &[SETS, b"\0\0\x01\x65key"].concat(),
            ));
            assert_eq!(last, LONG, "nobody knows yet");
            for n in 1..=48 {
                last = long(&add(&mut mp4, n * apart, false, b"\0\0\0\x01\x41abc"));
            }
            assert!(last.abs_diff(apart) <= 1, "{apart}: {last}");
            // after a pause it is not a long one
            let after = add(&mut mp4, 48 * apart + 60_000, false, b"\0\0\0\x01\x41abc");
            assert!(long(&after) <= LONGEST);
        }
    }
}
