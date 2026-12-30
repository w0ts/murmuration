//! A MOV or MP4 as a source: H.264 or H.265, 8 bit, 4:2:0. The sound is left out.

use std::fs::{File, OpenOptions};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

use crate::boxes::Part;
use crate::movie::{self, FORMAT, LARGE};
use crate::source::{About, Codec, Next, Picture, Source, LONGEST_US};
use crate::sps::{self, Size};
use crate::track::{Place, Step, Track};

/// stsd: before the first entry's own boxes
const ENTRY_HEAD: u64 = 8 + 86;
const CONFIG_MAX: u64 = 4096;
const SETS_MAX: usize = CONFIG_MAX as usize + 512;
/// The largest blocks have 64 pixels, and some store one more
const CODED_MAX_W: i32 = 1920 + 128;
const CODED_MAX_H: i32 = 1080 + 72;
const SHOWN_MAX_H: i32 = 1080;
const START: [u8; 4] = [0, 0, 0, 1];
/// Lengths shorter than a start code: room for them
const GROWS: usize = 1024;
/// A first picture that is looked at for its size
const LOOK_MOST: usize = 8 << 20;

const BROKEN: &str = "Broken index";

/// Why its description cannot be used
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Wrong(&'static str);

type Read<T> = Result<T, Wrong>;

/// What the video says of itself, in the index and in its pictures
#[derive(Debug)]
struct Video {
    codec: Codec,
    /// Of the length before each part of a picture
    length_bytes: usize,
    /// As the video says first
    size: Option<Size>,
    /// Its sets, with start codes
    sets: Vec<u8>,
}

impl Video {
    /// The video says how large its pictures are, at its start and wherever it wants: that counts, and not the index, which may
    /// say the size with or without what is cut off, or another. An error: it cannot be played, or becomes another size on its
    /// way: the decoder would write past the pictures' memory
    fn look(&mut self, part: &[u8]) -> Read<()> {
        if !sps::is_set(self.codec, part) {
            return Ok(());
        }
        let new = sps::read(self.codec, part).ok_or(Wrong(FORMAT))?;
        match self.size {
            Some(old) if (new.coded_w, new.coded_h) != (old.coded_w, old.coded_h) => return Err(Wrong("Picture size changes")),
            Some(_) => {}
            None if new.w > movie::WIDEST || new.h > movie::TALLEST || new.coded_w > CODED_MAX_W || new.coded_h > CODED_MAX_H => return Err(Wrong(LARGE)),
            None => self.size = Some(new),
        }
        Ok(())
    }

    fn keep(&mut self, set: &[u8]) -> Read<()> {
        if self.sets.len() + set.len() + START.len() > SETS_MAX {
            return Err(Wrong(BROKEN));
        }
        self.look(set)?;
        self.sets.extend_from_slice(&START);
        self.sets.extend_from_slice(set);
        Ok(())
    }

    /// avcC
    fn avc(&mut self, bytes: &[u8]) -> Read<()> {
        let mut b = Bytes(bytes);
        let head = b.take(6)?;
        if bytes.len() < 7 {
            return Err(Wrong(BROKEN));
        }
        // more than 8 bit, or not 4:2:0
        if [110, 122, 244].contains(&head[1]) {
            return Err(Wrong(FORMAT));
        }
        self.length_bytes = usize::from(head[4] & 3) + 1;
        for _ in 0..head[5] & 31 {
            self.keep(b.set()?)?;
        }
        for _ in 0..b.take(1)?[0] {
            self.keep(b.set()?)?;
        }
        Ok(())
    }

    /// hvcC
    fn hevc(&mut self, bytes: &[u8]) -> Read<()> {
        let mut b = Bytes(bytes);
        let head = b.take(23)?;
        if head[16] & 3 != 1 || head[17] & 7 != 0 || head[18] & 7 != 0 {
            return Err(Wrong(FORMAT));
        }
        self.length_bytes = usize::from(head[21] & 3) + 1;
        for _ in 0..head[22] {
            let array = b.take(3)?;
            for _ in 0..u16::from_be_bytes([array[1], array[2]]) {
                let set = b.set()?;
                // VPS, SPS, PPS; the others there are only words
                if (32..=34).contains(&(array[0] & 63)) {
                    self.keep(set)?;
                }
            }
        }
        Ok(())
    }

    /// The lengths before the parts become start codes. The picture is `n` bytes at `from`; what is before it is free. How long
    /// it is then, from the start of `b`
    fn with_start_codes(&mut self, b: &mut [u8], from: usize, n: usize) -> Read<usize> {
        let (mut used, mut i, end) = (0, from, from + n);
        while i < end {
            let length = b[i..end].get(..self.length_bytes).ok_or(Wrong(BROKEN))?;
            let part = length.iter().fold(0, |n, b| n << 8 | usize::from(*b));
            i += self.length_bytes;
            if part > end - i || used + START.len() > i {
                return Err(Wrong(BROKEN));
            }
            self.look(&b[i..i + part])?;
            b[used..used + START.len()].copy_from_slice(&START);
            used += START.len();
            b.copy_within(i..i + part, used);
            used += part;
            i += part;
        }
        Ok(used)
    }

    /// Into `b`, with its sets before it. How long it is
    fn picture(&mut self, file: &File, at: &Place, b: &mut [u8]) -> Read<usize> {
        let broken = Wrong(BROKEN);
        let sets = if at.key { self.sets.len() } else { 0 };
        let gap = if self.length_bytes < START.len() { GROWS } else { 0 };
        let n = at.size as usize;
        let whole = b.get_mut(..sets + gap + n).ok_or(broken)?;
        let from = u64::try_from(at.at).map_err(|_| broken)?;
        file.read_exact_at(&mut whole[sets + gap..], from).map_err(|_| broken)?;
        whole[..sets].copy_from_slice(&self.sets[..sets]);
        let body = self.with_start_codes(&mut whole[sets..], gap, n)?;
        if body > 0 && self.size.is_some() {
            Ok(sets + body)
        } else {
            Err(broken)
        }
    }
}

/// What is left of a description
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Read<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(n).ok_or(Wrong(BROKEN))?;
        self.0 = rest;
        Ok(taken)
    }

    /// <length, 2 bytes> <set>
    fn set(&mut self) -> Read<&'a [u8]> {
        let n = self.take(2)?;
        self.take(usize::from(u16::from_be_bytes([n[0], n[1]])))
    }
}

/// The video's index, and in how many parts a second is: the first track that is one
fn find_video(file: &File) -> Option<(Part, u32)> {
    let index = Part::whole(file)?.find(file, b"moov")?;
    let mut media = index.all(file, *b"trak").filter_map(|track| track.find(file, b"mdia"));
    let video = media.find(|m| movie::kind(file, *m) == Some(*b"vide"))?;
    let head = video.find(file, b"mdhd")?;
    let wide = head.get::<24>(file, 0)?[0] == 1;
    let scale = head.u32(file, if wide { 20 } else { 12 })?;
    Some((video.find(file, b"minf")?.find(file, b"stbl")?, scale))
}

/// The shape of a pixel, from pasp; 0 x 0: it does not say
fn shape(file: &File, entry: Part) -> (i32, i32) {
    let side = |n: Option<u32>| n.filter(|n| *n < 1 << 20).map(|n| n as i32);
    let both = entry.find(file, b"pasp").and_then(|p| Some((side(p.u32(file, 0))?, side(p.u32(file, 4))?)));
    both.unwrap_or_default()
}

#[derive(Debug)]
pub struct Mov {
    about: About,
    video: Video,
    track: Track,
    at: Place,
    /// Picture: `at` is one
    more: Step,
    /// After a jump: pictures shown before the key picture need ones from before it
    lead: i64,
}

impl Mov {
    /// Else why it cannot be played, for the screen
    pub fn open(path: &Path) -> Result<Self, &'static str> {
        let file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path).map_err(|_| movie::BROKEN)?;
        let movie = movie::read(&file)?;
        Self::read(file, movie).map_err(|Wrong(why)| why)
    }

    fn read(file: File, movie: movie::Movie) -> Read<Self> {
        let broken = || Wrong(BROKEN);
        let (stbl, scale) = find_video(&file).ok_or_else(broken)?;
        let entry = stbl.find(&file, b"stsd").ok_or_else(broken)?.from(ENTRY_HEAD);
        let kind = if movie.codec == Codec::H264 { b"avcC" } else { b"hvcC" };
        let config = entry.find(&file, kind).filter(|c| c.len() <= CONFIG_MAX).ok_or_else(broken)?;
        let (wide, high) = shape(&file, entry);
        let mut bytes = vec![0; config.len() as usize];
        config.read(&file, 0, &mut bytes).ok_or_else(broken)?;

        let mut video = Video { codec: movie.codec, length_bytes: 0, size: None, sets: Vec::new() };
        match movie.codec {
            Codec::H264 => video.avc(&bytes)?,
            Codec::H265 => video.hevc(&bytes)?,
        }
        let mut track = Track::open(file, stbl, scale).ok_or_else(broken)?;
        let at = track.find(0).ok_or_else(broken)?;
        let size = find_size(&mut video, &track, &at)?;
        let us = movie.ms.saturating_mul(1000).min(LONGEST_US);
        let about = About {
            codec: movie.codec,
            w: size.w,
            // nobody said that the last 8 lines are none
            h: size.h.min(SHOWN_MAX_H),
            wide,
            high,
            coded_w: size.coded_w,
            coded_h: size.coded_h,
            reorders: track.reorders(),
            us,
            frame_us: (us / i64::from(track.pictures)).max(1000),
        };
        let lead = track.us(&at);
        Ok(Self { about, video, track, at, more: Step::Picture, lead })
    }
}

/// Some have the size only in the pictures: looks at the first one
fn find_size(video: &mut Video, track: &Track, at: &Place) -> Read<Size> {
    if let Some(size) = video.size {
        return Ok(size);
    }
    if at.size as usize > LOOK_MOST {
        return Err(Wrong(BROKEN));
    }
    let mut room = vec![0; at.size as usize + SETS_MAX + GROWS];
    video.picture(track.file(), at, &mut room)?;
    video.size.ok_or(Wrong(BROKEN))
}

impl Source for Mov {
    fn about(&self) -> &About {
        &self.about
    }

    fn next(&mut self, into: &mut Picture) -> Next {
        while self.more == Step::Picture {
            into.us = self.track.us(&self.at);
            into.decode_us = self.track.decode_us(&self.at);
            into.key = self.at.key;
            let take = self.at.size > 0 && into.us >= self.lead;
            if take {
                let Ok(len) = self.video.picture(self.track.file(), &self.at, &mut into.data) else {
                    self.more = Step::Broken;
                    break;
                };
                into.len = len;
            }
            self.more = self.track.step(&mut self.at);
            if take {
                return Next::Picture;
            }
        }
        if self.more == Step::Broken {
            Next::Bad
        } else {
            Next::End
        }
    }

    fn jump(&mut self, us: i64) -> bool {
        let found = self.track.find(us);
        self.more = if found.is_some() { Step::Picture } else { Step::End };
        self.at = found.unwrap_or_default();
        self.lead = found.map_or(0, |at| self.track.us(&at));
        found.is_some()
    }
}
