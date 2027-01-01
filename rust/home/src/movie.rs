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
pub const RECORDING: &str = "Recording";
/// Boxes on one level: a broken file must not keep us
const BOXES: usize = 256;
/// Where a film has words about itself
const WORDS: [&[u8; 4]; 3] = [b"udta", b"meta", b"uuid"];
/// Boxes with a place: QuickTime's and 3GPP's
const PLACES: [&[u8; 4]; 2] = [b"\xa9xyz", b"loci"];
/// Small pictures of the film, as a cover or for a list: they are large, and any letters may be in them
const PICTURES: [&[u8; 4]; 4] = [b"covr", b"snal", b"tnal", b"thmb"];
/// In the names of Apple's keys, Exif's and others', in small letters
const PLACE_NAMES: [&[u8]; 5] = [b"location", b"latitude", b"gps", b"\xa9xyz", b"loci"];
/// Bytes of words that are read of a film. What does not fit counts as if a place were in it
const WORDS_MOST: usize = 64 * 1024;
/// What a box takes of them, however small it is
const A_BOX: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    /// Not looked yet
    #[default]
    Unknown,
    Good,
    /// Cut off, or not a video
    Broken,
    /// The same, and it was written to a moment ago: the index comes at its end
    Recording,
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
    /// It has a track that is neither picture nor sound, as DJI's of the flight, or a place among its other words
    pub data: bool,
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
            State::Recording => "Recording in progress",
            State::Other => "Format not supported",
            State::Large => "Resolution not supported",
        }
    }

    /// "1920 x 1080, 60 fps, H.264"
    pub fn about(&self) -> String {
        if matches!(self.state, State::Unknown | State::Broken | State::Recording) {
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

/// Not what is in its tracks. `left`: bytes that may still be read
fn says_place(part: Part, left: &mut usize) -> bool {
    part.boxes().filter(|(kind, _)| WORDS.contains(&kind)).any(|(kind, words)| has_place(kind, words, left))
}

fn has_place(kind: [u8; 4], words: Part, left: &mut usize) -> bool {
    if PLACES.contains(&&kind) {
        return true;
    }
    let Some(rest) = left.checked_sub(A_BOX) else { return true };
    *left = rest;
    match &kind {
        _ if PICTURES.contains(&&kind) => false,
        // ISO's begins with its version, QuickTime's does not
        b"meta" if words.u32(0) == Some(0) => is_place_in(Part { at: words.at + 4, ..words }, left),
        b"udta" | b"meta" | b"ilst" => is_place_in(words, left),
        _ => is_place_named(words, left),
    }
}

/// Something behind the last box that can be read counts too
fn is_place_in(part: Part, left: &mut usize) -> bool {
    let mut at = part.at;
    for (kind, inside) in part.boxes() {
        if has_place(kind, inside, left) {
            return true;
        }
        at = inside.end;
    }
    part.end - at >= 8
}

fn is_place_named(words: Part, left: &mut usize) -> bool {
    let size = usize::try_from(words.end - words.at).unwrap_or(usize::MAX);
    let Some(rest) = left.checked_sub(size) else { return true };
    *left = rest;
    let mut bytes = vec![0; size];
    if words.file.read_exact_at(&mut bytes, words.at).is_err() {
        return true;
    }
    bytes.make_ascii_lowercase();
    PLACE_NAMES.iter().any(|name| bytes.windows(name.len()).any(|b| b == *name))
}

fn index(file: &File) -> Option<Movie> {
    let whole = Part { file, at: 0, end: file.metadata().ok()?.len() };
    let about = whole.find(b"moov")?;
    let mut left = WORDS_MOST;
    let (mut video, mut sound, mut data) = (None, false, says_place(whole, &mut left) || says_place(about, &mut left));
    for (_, track) in about.boxes().filter(|(kind, _)| kind == b"trak") {
        data = data || says_place(track, &mut left);
        let Some(media) = track.find(b"mdia") else {
            data = true;
            continue;
        };
        match media.find(b"hdlr").and_then(|kind| kind.get::<12>(0)) {
            Some([.., b's', b'o', b'u', b'n']) => sound = true,
            Some([.., b'v', b'i', b'd', b'e']) if video.is_none() => video = picture(media),
            Some([.., b'v', b'i', b'd', b'e']) => {}
            _ => data = true,
        }
    }
    let made = about.find(b"mvhd").and_then(made).unwrap_or(0);
    video.map(|v| Movie { sound, data, made, ..v })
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
    Some(Movie { state, w, h, sound: false, data: false, rate, ms, made: 0, codec })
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
pub(crate) mod tests {
    use super::*;
    use crate::testing::Folder;

    fn a_box(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(8 + inside.len() as u32).to_be_bytes(), &kind[..], inside].concat()
    }

    /// 600 pictures in 10 s
    fn recording(codec: &[u8; 4], w: u16, h: u16) -> Vec<u8> {
        film(codec, w, h, b"soun")
    }

    /// `other`: the kind of its second track
    pub(crate) fn film(codec: &[u8; 4], w: u16, h: u16, other: &[u8; 4]) -> Vec<u8> {
        film_with(codec, w, h, other, &[])
    }

    /// As from the recorder, with more words about itself
    fn told(words: &[u8]) -> Vec<u8> {
        film_with(b"avc1", 1920, 1080, b"soun", words)
    }

    fn film_with(codec: &[u8; 4], w: u16, h: u16, other: &[u8; 4], words: &[u8]) -> Vec<u8> {
        let word = |n: u32| n.to_be_bytes();
        let entry = [&[0; 12][..], codec, &[0; 24], &w.to_be_bytes(), &h.to_be_bytes(), &[0; 50]].concat();
        let table = [a_box(b"stsd", &entry), a_box(b"stsz", &[word(0), word(100), word(600)].concat())].concat();
        let head = a_box(b"mdhd", &[[0; 4], [0; 4], [0; 4], word(1000), word(10_000), [0; 4]].concat());
        let media = [head, a_box(b"hdlr", b"\0\0\0\0\0\0\0\0vide"), a_box(b"minf", &a_box(b"stbl", &table))].concat();
        let sound = a_box(b"trak", &a_box(b"mdia", &a_box(b"hdlr", &[&[0; 8][..], other].concat())));
        let whole = a_box(b"mvhd", &[word(0), word(77), word(78)].concat());
        [a_box(b"ftyp", b"qt  "), a_box(b"moov", &[whole, sound, a_box(b"trak", &a_box(b"mdia", &media)), words.to_vec()].concat())].concat()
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
        let large = of(&recording(b"hev1", 3840, 2160));
        assert_eq!((large.state, &*large.codec), (State::Large, "H.265"));
        assert!(!large.why().is_empty() && !read(&root.path("none")).why().is_empty(), "it says why it does not play");
        assert!(!good.data && !of(&film(b"avc1", 1920, 1080, b"vide")).data && of(&film(b"avc1", 1920, 1080, b"meta")).data);
        let with = |more: &[u8]| of(&[recording(b"avc1", 1920, 1080), more.to_vec()].concat());
        assert!(!with(&a_box(b"udta", &a_box(b"\xa9too", b"made up"))).data);
        for (kind, words) in
            [(b"udta", &b"\0\0\0\x1a\xa9xyz+12.5000+007.2500/"[..]), (b"meta", b"com.apple.quicktime.location.ISO6709"), (b"uuid", b"exif:GPSLatitude")]
        {
            let one = a_box(kind, words);
            assert!(with(&one).data && of(&told(&one)).data, "{kind:?}");
        }
        assert!(with(&a_box(b"udta", &vec![0; WORDS_MOST + 1])).data, "too much to look through");
        let other = of(&recording(b"ap\0n", 10, 10));
        assert_eq!((other.state, &*other.codec), (State::Other, "ap?n"));
        let whole = recording(b"avc1", 1920, 1080);
        for end in 0..whole.len() {
            assert_eq!(of(&whole[..end]).state, State::Broken, "{end}");
        }
        assert_eq!(read(&root.path("none")).state, State::Broken);
    }

    /// Every byte of the index another one: never a crash, never a size or a length that no player could take
    #[test]
    fn every_byte_changed() {
        let root = Folder::new("movie-bytes");
        let whole = recording(b"avc1", 1920, 1080);
        for (at, byte) in whole.iter().enumerate() {
            for other in [0, 0xff, byte ^ 1] {
                let mut bytes = whole.clone();
                bytes[at] = other;
                root.put("m", &bytes, 1);
                let m = read(&root.path("m"));
                let sane = m.ms > 0 && (1..=WIDEST).contains(&m.w) && (1..=TALLEST).contains(&m.h);
                assert!(m.state != State::Good || sane, "byte {at} as {other}: {m:?}");
            }
        }
    }

    /// Built as the goggles' recorder does it: one track, no key, and a large picture among its words. `more`: of `udta`, of the
    /// other `meta`'s keys, of `ilst`
    fn recorders(more: [&[u8]; 3], picture: &[u8]) -> Vec<u8> {
        let of_track = |bytes: Vec<u8>| {
            let at = bytes.windows(4).rposition(|b| b == b"trak").unwrap() - 4;
            bytes[at..].to_vec()
        };
        let media = of_track(film(b"avc1", 1920, 1080, b"soun"))[8..].to_vec();
        let track = a_box(b"trak", &[a_box(b"tref", &a_box(b"cdsc", &[0; 4])), a_box(b"edts", &a_box(b"elst", &[0; 20])), media].concat());
        let handler = |kind: &[u8; 4]| a_box(b"hdlr", &[&[0; 8][..], kind, &[0; 12]].concat());
        let keys = [&[0; 7][..], &[u8::from(!more[1].is_empty())], more[1]].concat();
        let quicktime = a_box(b"meta", &[handler(b"mdta"), a_box(b"keys", &keys), a_box(b"ilst", b"")].concat());
        let data = |bytes: &[u8]| a_box(b"data", &[&[0; 8][..], bytes].concat());
        let items = [a_box(b"\xa9too", &data(b"made up, 16 byte")), a_box(b"snal", &data(picture)), more[2].to_vec()].concat();
        let itunes = a_box(b"meta", &[vec![0; 4], handler(b"mdir"), a_box(b"ilst", &items)].concat());
        let words = a_box(b"udta", &[itunes, a_box(b"Xtra", b""), more[0].to_vec()].concat());
        let head = a_box(b"mvhd", &[[0; 4], [0; 4], [0; 4]].concat());
        let about = a_box(b"moov", &[head, quicktime, track, words].concat());
        [a_box(b"ftyp", b"qt  "), a_box(b"wide", b""), a_box(b"free", &[0; 40]), a_box(b"mdat", b"GPS location"), about].concat()
    }

    #[test]
    fn places_in_the_words() {
        let root = Folder::new("movie-words");
        // any letters may be in a picture
        let picture = b"..gps.GPS.loci.\xa9xyz.location.".repeat(40_000);
        let of = |more: [&[u8]; 3]| {
            root.put("m", &recorders(more, &picture), 1);
            let movie = read(&root.path("m"));
            assert_eq!((movie.state, movie.sound), (State::Good, false));
            movie.data
        };
        let none: &[u8] = b"";
        assert!(picture.len() > 1_000_000 && !of([none; 3]));
        let key = |name: &[u8]| [&(8 + name.len() as u32).to_be_bytes(), &b"mdta"[..], name].concat();
        assert!(!of([none, &key(b"com.apple.quicktime.software"), none]));
        assert!(of([none, &key(b"com.apple.quicktime.location.ISO6709"), none]));
        // a cover too, and four zeros at the end of `udta`
        assert!(!of([&[0; 4], none, &a_box(b"covr", &picture)]));
        for place in [a_box(b"\xa9xyz", b"+12.5000+007.2500/"), a_box(b"loci", &[0; 20]), a_box(b"Xtra", b"System.GPS.Latitude")] {
            assert!(of([&place, none, none]) && of([none, none, &place]), "{place:?}");
        }
        assert!(of([none, none, &a_box(b"----", b"com.maker.GPSData")]));
        // nobody knows what is in them
        assert!(of([&a_box(b"what", &vec![0; WORDS_MOST]), none, none]), "too large to look through");
        assert!(of([&a_box(b"what", b"").repeat(BOXES + 1), none, none]), "too many");
        assert!(of([b"\0\0\xff\xffwhat....", none, none]), "a broken box");
        let deep = (0..5000).fold(Vec::new(), |inside, _| a_box(b"udta", &inside));
        assert!(of([&deep, none, none]), "too deep");
    }

    #[test]
    fn times() {
        assert_eq!([-5, 59_999, 520_000, 3_730_000].map(time), ["0:00", "0:59", "8:40", "1:02:10"]);
    }
}
