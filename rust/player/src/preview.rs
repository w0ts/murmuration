//! A small picture of a recording, for the list: home_player --picture <recording> <picture>. The goggles' hardware decoder is
//! not touched: DJI's firmware has libavcodec, which decodes one picture on the processor. The file, all little endian:
//!
//! ```text
//! "TGP1", width, height (2 bytes each), then width x height pixels of 2 bytes, RGB565
//! 0 x 0: there is no picture to be had, do not ask again
//! ```

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::guard::{Guard, Why, LEAVE_MB};
use crate::mov::Mov;
use crate::small::{small, Small};
pub use crate::small::{Plane, H, W};
use crate::source::{Codec, Next, Picture, Source};
use crate::text::log;

const TOO_LONG_S: u32 = 20;
const INPUT_MOST: usize = 2 << 20;
/// Measured with FFmpeg 2.8, all that it has in memory at most: 4.4 MB for 720 x 576, 5.6 for 1280 x 720, 8.9 for 1920 x 1080
/// (H.264 and H.265), 13.3 there with an encoded picture of 1.9 MB. So: the program, two pictures, and the encoded one twice.
/// What must stay for the others is what must stay while a recording plays (guard.rs): this takes a second, nothing receives or
/// flies, and when the memory runs out this program ends first
const PROGRAM_KB: i64 = 4 * 1024;
/// For the empty ones, see `stands_alone`
const OTHERS_KB: i64 = 20 * 1024;

/// What the program ends with
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    Yes,
    /// 0 x 0 was written
    None,
    /// Not on these goggles
    Never,
    NotNow,
}

/// 4:2:0. The colours have half the width and half the height
#[derive(Clone, Copy)]
pub struct Decoded<'a> {
    pub y: Plane<'a>,
    pub u: Plane<'a>,
    pub v: Plane<'a>,
    pub w: usize,
    pub h: usize,
    /// 0 to 255, not 16 to 235
    pub full: bool,
}

/// A decoder that needs no hardware, and what else only the system does
pub trait Decoder {
    /// Whether there is one
    fn open(&mut self, codec: Codec) -> bool;
    /// A key picture, with its sets. Good until the next call
    fn decode(&mut self, data: &[u8]) -> Option<Decoded<'_>>;
    /// Nobody waits for us
    fn be_nice(&mut self);
    /// Told to end from here on: these files go, and it ends with `NotNow`. That is not this recording's fault, so it is asked
    /// for again. After so many seconds it ends in any case
    fn ends_early(&mut self, files: [&Path; 2], seconds: u32);
    /// From here on it is not told to end any more
    fn goes_through(&mut self);
}

/// The picture's file, and its name while it is written
struct Files {
    file: PathBuf,
    new: PathBuf,
}

impl Files {
    fn new(picture: &Path) -> Self {
        let mut new = picture.as_os_str().to_owned();
        new.push(".new");
        Self { file: picture.into(), new: new.into() }
    }

    fn write(&self, s: &Small) -> io::Result<()> {
        let [w, h] = [s.w, s.h].map(|n| (n as u16).to_le_bytes());
        let written = File::create(&self.new).and_then(|mut f| {
            f.write_all(&[b'T', b'G', b'P', b'1', w[0], w[1], h[0], h[1]])?;
            f.write_all(&s.rgb)
        });
        let done = written.and_then(|()| fs::rename(&self.new, &self.file));
        if done.is_err() {
            // it may not be there
            let _ = fs::remove_file(&self.new);
        }
        done
    }

    fn remove(&self) {
        // the card may be gone, or the marker
        let _ = fs::remove_file(&self.file);
    }

    /// The marker stays, unless the card was pulled
    fn none(&self, video: &Path) -> Made {
        if File::open(video).is_ok() {
            return Made::None;
        }
        self.remove();
        Made::NotNow
    }
}

/// H.265 pictures that others can follow from the middle name the ones before them. For each the library makes an empty one of
/// full size: 30 MB and not 10. The first of a file is taken as it is
fn stands_alone(codec: Codec, data: &[u8]) -> bool {
    let mut rest = data;
    while let Some(at) = rest.windows(3).position(|w| w == [0, 0, 1]) {
        // the last byte is not looked at: nothing would follow it
        let [_, _, _, head, _, ..] = rest[at..] else { return false };
        match (codec, head & 31, head >> 1 & 63) {
            (Codec::H264, kind @ 1..=5, _) => return kind == 5,
            (Codec::H265, _, kind @ 0..=31) => return kind == 19 || kind == 20,
            _ => rest = &rest[at + 4..],
        }
    }
    false
}

/// None: there is room for it
fn no_room(guard: &Guard, (w, h): (i32, i32), encoded: usize, alone: bool) -> Option<Why> {
    let bytes = 2 * (i64::from(w) * i64::from(h) * 3 / 2 + encoded as i64);
    guard.memory_but(PROGRAM_KB + bytes / 1024 + if alone { 0 } else { OTHERS_KB }, LEAVE_MB)
}

/// From the middle of the flight; where that shows nothing, from elsewhere. And why not, when there was no room for it: then
/// there may be one later
fn find_picture(source: &mut impl Source, decoder: &mut impl Decoder, guard: &Guard) -> (Option<Small>, Option<Why>) {
    let about = *source.about();
    let mut best: Option<Small> = None;
    let mut p = Picture::new(INPUT_MOST);
    for third in [1, 2, 0] {
        if best.as_ref().is_some_and(|b| b.says) {
            break;
        }
        if !source.jump(about.us * third / 3) || source.next(&mut p) != Next::Picture || !p.key {
            continue;
        }
        let alone = stands_alone(about.codec, p.bytes());
        if third > 0 && !alone {
            continue;
        }
        let why = no_room(guard, (about.w, about.h), p.len, alone);
        if why.is_some() {
            return (best, why);
        }
        let Some(one) = decoder.decode(p.bytes()).map(|raw| small(&raw, (about.wide, about.high))) else { continue };
        if best.is_none() || one.says {
            best = Some(one);
        }
    }
    (best, None)
}

/// On stdout for Home, which puts it into the log
fn say(why: &str) {
    log(&format!("picture: {why}"));
    // Home may be gone
    let _ = io::stdout().write_all(format!("{why}\n").as_bytes());
}

pub fn make(video: &Path, picture: &Path, decoder: &mut impl Decoder) -> Made {
    let mut guard = Guard::new();
    if let Some(why) = guard.aircraft().map(Why::from).or_else(|| guard.memory_but(PROGRAM_KB, LEAVE_MB)) {
        say(&why);
        return Made::NotNow;
    }
    let files = Files::new(picture);
    decoder.be_nice();
    // first: should the library crash on it, it is not tried again
    if files.write(&Small::default()).is_err() {
        say("It cannot be written");
        return Made::NotNow;
    }
    decoder.ends_early([&files.new, &files.file], TOO_LONG_S);
    let mut source = match Mov::open(video) {
        Ok(source) => source,
        Err(why) => {
            say(why);
            return files.none(video);
        }
    };
    if !decoder.open(source.about().codec) {
        files.remove();
        say("No library on these goggles");
        return Made::Never;
    }
    match find_picture(&mut source, decoder, &guard) {
        (Some(best), _) => {
            decoder.goes_through();
            if files.write(&best).is_ok() {
                Made::Yes
            } else {
                Made::None
            }
        }
        (None, Some(why)) => {
            files.remove();
            say(&why);
            Made::NotNow
        }
        (None, None) => {
            say("No picture in the recording can be read");
            files.none(video)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_stand_alone() {
        let of = |codec, kinds: &[u8]| stands_alone(codec, &kinds.iter().flat_map(|k| [0, 0, 0, 1, *k, 0xaa, 0xbb]).collect::<Vec<_>>());
        assert!(of(Codec::H264, &[0x67, 0x68, 0x65]));
        assert!(!of(Codec::H264, &[0x67, 0x41, 0x65]));
        assert!(!of(Codec::H264, &[0x67]));
        // sets, then IDR with leading pictures, IDR without, CRA
        assert!(of(Codec::H265, &[0x40, 0x42, 0x26]) && of(Codec::H265, &[0x28]));
        assert!(!of(Codec::H265, &[0x42, 0x2a]));
        assert!(!stands_alone(Codec::H264, &[0, 0, 1, 0x65]) && !stands_alone(Codec::H264, &[]));
    }
}
