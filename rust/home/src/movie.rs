//! What a recording is: its length, its picture, its codec. Read from the file's own index (ISO 14496-12), a few hundred
//! bytes of it; nothing is decoded.

use std::borrow::Cow;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;

/// The display shows a picture as it is: it cannot make it smaller
const WIDEST: i32 = 1920;
const TALLEST: i32 = 1088;
/// A film's clock begins in 1904
pub const SINCE_1904: i64 = 2_082_844_800;
/// Boxes on one level: a broken file must not keep us
const BOXES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    /// Not looked yet
    #[default]
    Unknown,
    Good,
    /// Cut off, or not a video
    Broken,
    /// Another codec
    Other,
    Large,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Movie {
    pub state: State,
    pub w: i32,
    pub h: i32,
    pub sound: bool,
    /// Pictures a second, rounded
    pub rate: i32,
    pub ms: i64,
    /// When it was made, as the file says it, s since 1904; 0: it does not say
    pub made: u32,
    pub codec: Cow<'static, str>,
}

/// A recording's file, and not where a link leads
pub(crate) fn open(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path)
}

pub fn read(path: &Path) -> Movie {
    open(path).ok().and_then(|f| index(&f)).unwrap_or(Movie { state: State::Broken, ..Movie::default() })
}

impl Movie {
    /// When it began, s since 1970, as the file says it
    pub fn began(&self) -> Option<i64> {
        (self.made > 0).then(|| i64::from(self.made) - SINCE_1904)
    }

    /// Why it does not play; empty when it does
    pub fn why(&self) -> &'static str {
        match self.state {
            State::Unknown | State::Good => "",
            State::Broken => "Incomplete or not a video",
            State::Other => "Format not supported",
            State::Large => "Resolution not supported",
        }
    }

    /// "1920 x 1080, 60 fps, H.264"
    pub fn about(&self) -> String {
        if matches!(self.state, State::Unknown | State::Broken) {
            return "Format unknown".into();
        }
        format!("{} x {}, {} fps, {}", self.w, self.h, self.rate, self.codec)
    }
}

/// "8:40", "1:02:10"
pub fn time(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        hours => format!("{hours}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// What is in a box, without its head
#[derive(Clone, Copy)]
struct Part<'f> {
    file: &'f File,
    at: u64,
    end: u64,
}

impl<'f> Part<'f> {
    /// `N` bytes, `from` its beginning
    fn get<const N: usize>(&self, from: u64) -> Option<[u8; N]> {
        let at = self.at.checked_add(from)?;
        if at.checked_add(N as u64)? > self.end {
            return None;
        }
        let mut bytes = [0; N];
        self.file.read_exact_at(&mut bytes, at).ok().map(|()| bytes)
    }

    fn u32(&self, from: u64) -> Option<u32> {
        self.get(from).map(u32::from_be_bytes)
    }

    fn boxes(self) -> impl Iterator<Item = ([u8; 4], Part<'f>)> {
        let mut rest = self;
        std::iter::from_fn(move || {
            let (short, kind) = (rest.u32(0)?, rest.get(4)?);
            let left = rest.end - rest.at;
            let (head, size) = match short {
                0 => (8, left),
                1 => (16, u64::from_be_bytes(rest.get(8)?)),
                _ => (8, u64::from(short)),
            };
            if size < head || size > left {
                return None;
            }
            let inside = Part { at: rest.at + head, end: rest.at + size, ..rest };
            rest.at += size;
            Some((kind, inside))
        })
        .take(BOXES)
    }

    fn find(self, kind: &[u8; 4]) -> Option<Part<'f>> {
        self.boxes().find(|(k, _)| k == kind).map(|(_, part)| part)
    }
}

fn index(file: &File) -> Option<Movie> {
    let whole = Part { file, at: 0, end: file.metadata().ok()?.len() };
    let about = whole.find(b"moov")?;
    let (mut video, mut sound) = (None, false);
    for (_, track) in about.boxes().filter(|(kind, _)| kind == b"trak") {
        let Some(media) = track.find(b"mdia") else { continue };
        match media.find(b"hdlr").and_then(|kind| kind.get::<12>(0)) {
            Some([.., b's', b'o', b'u', b'n']) => sound = true,
            Some([.., b'v', b'i', b'd', b'e']) if video.is_none() => video = picture(media),
            _ => {}
        }
    }
    let made = about.find(b"mvhd").and_then(made).unwrap_or(0);
    video.map(|v| Movie { sound, made, ..v })
}

/// mvhd; its last 32 bits, which last until 2040
fn made(head: Part) -> Option<u32> {
    head.u32(if head.get::<1>(0)? == [1] { 8 } else { 4 })
}

fn picture(media: Part) -> Option<Movie> {
    let table = media.find(b"minf")?.find(b"stbl")?;
    let [_, _, _, _, _, _, _, _, _, _, _, _, codec @ .., _, _, _, _] = table.find(b"stsd")?.get::<20>(0)?;
    let sizes = table.find(b"stsd")?.get::<4>(40)?;
    let pictures = i64::from(table.find(b"stsz")?.u32(8)?);
    let ms = length(media.find(b"mdhd")?)?;
    let (w, h) = (i32::from(u16::from_be_bytes([sizes[0], sizes[1]])), i32::from(u16::from_be_bytes([sizes[2], sizes[3]])));
    if w == 0 || h == 0 || pictures == 0 {
        return None;
    }
    let (codec, plays) = name(codec);
    let state = match (plays, w > WIDEST || h > TALLEST) {
        (false, _) => State::Other,
        (true, true) => State::Large,
        (true, false) => State::Good,
    };
    let rate = i32::try_from((pictures * 1000 + ms / 2) / ms).unwrap_or(i32::MAX);
    Some(Movie { state, w, h, sound: false, rate, ms, made: 0, codec })
}

/// mdhd, in milliseconds
fn length(head: Part) -> Option<i64> {
    let (scale, length) = if head.get::<1>(0)? == [1] { (head.u32(20)?, u64::from_be_bytes(head.get(24)?)) } else { (head.u32(12)?, u64::from(head.u32(16)?)) };
    let ms = i64::try_from(length).ok()?.checked_mul(1000)?.checked_div(i64::from(scale))?;
    (ms > 0).then_some(ms)
}

fn name(four: [u8; 4]) -> (Cow<'static, str>, bool) {
    match &four {
        b"avc1" | b"avc3" => ("H.264".into(), true),
        b"hvc1" | b"hev1" => ("H.265".into(), true),
        _ => (four.iter().map(|b| if b.is_ascii_graphic() { char::from(*b) } else { '?' }).collect::<String>().into(), false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn a_box(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(8 + inside.len() as u32).to_be_bytes(), &kind[..], inside].concat()
    }

    /// 600 pictures in 10 s
    fn recording(codec: &[u8; 4], w: u16, h: u16) -> Vec<u8> {
        let word = |n: u32| n.to_be_bytes();
        let entry = [&[0; 12][..], codec, &[0; 24], &w.to_be_bytes(), &h.to_be_bytes(), &[0; 50]].concat();
        let table = [a_box(b"stsd", &entry), a_box(b"stsz", &[word(0), word(100), word(600)].concat())].concat();
        let head = a_box(b"mdhd", &[[0; 4], [0; 4], [0; 4], word(1000), word(10_000), [0; 4]].concat());
        let media = [head, a_box(b"hdlr", b"\0\0\0\0\0\0\0\0vide"), a_box(b"minf", &a_box(b"stbl", &table))].concat();
        let sound = a_box(b"trak", &a_box(b"mdia", &a_box(b"hdlr", b"\0\0\0\0\0\0\0\0soun")));
        let whole = a_box(b"mvhd", &[word(0), word(77), word(78)].concat());
        [a_box(b"ftyp", b"qt  "), a_box(b"moov", &[whole, sound, a_box(b"trak", &a_box(b"mdia", &media))].concat())].concat()
    }

    #[test]
    fn what_plays() {
        let root = Folder::new("movie");
        let of = |bytes: &[u8]| {
            root.put("m", bytes, 1);
            read(&root.path("m"))
        };
        let good = of(&recording(b"avc1", 1920, 1080));
        assert_eq!((good.state, good.sound, good.rate, good.ms, good.made), (State::Good, true, 60, 10_000, 77));
        assert_eq!((&*good.about(), good.why()), ("1920 x 1080, 60 fps, H.264", ""));
        assert_eq!(of(&recording(b"hev1", 3840, 2160)).state, State::Large);
        let other = of(&recording(b"ap\0n", 10, 10));
        assert_eq!((other.state, &*other.codec), (State::Other, "ap?n"));
        let whole = recording(b"avc1", 1920, 1080);
        for end in 0..whole.len() {
            assert_eq!(of(&whole[..end]).state, State::Broken, "{end}");
        }
        assert_eq!(read(&root.path("none")).state, State::Broken);
    }

    #[test]
    fn times() {
        assert_eq!([-5, 59_999, 520_000, 3_730_000].map(time), ["0:00", "0:59", "8:40", "1:02:10"]);
    }
}
