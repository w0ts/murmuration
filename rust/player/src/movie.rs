//! Whether a recording can play at all, from its index. The list looks at the same things (home-pages, movie.rs); the words
//! here are the player's.

use std::fs::File;

use crate::boxes::Part;
use crate::source::Codec;

/// The display cannot make a picture smaller. 1088: 1080 lines as they are stored, which some write into the index
pub const WIDEST: i32 = 1920;
pub const TALLEST: i32 = 1088;

pub const BROKEN: &str = "Cut off, or not a video";
pub const FORMAT: &str = "Format cannot be played";
pub const LARGE: &str = "Picture larger than the display";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Movie {
    pub ms: i64,
    pub codec: Codec,
}

/// The kind of a track, as hdlr has it
pub fn kind(file: &File, media: Part) -> Option<[u8; 4]> {
    media.find(file, b"hdlr")?.get::<12>(file, 0).map(|[.., a, b, c, d]| [a, b, c, d])
}

/// Else why not
pub fn read(file: &File) -> Result<Movie, &'static str> {
    let whole = Part::whole(file).ok_or(BROKEN)?;
    let index = whole.find(file, b"moov").ok_or(BROKEN)?;
    let media = index.all(file, *b"trak").filter_map(|track| track.find(file, b"mdia"));
    let mut videos = media.filter(|m| kind(file, *m) == Some(*b"vide"));
    videos.find_map(|m| video(file, m)).ok_or(BROKEN)?
}

/// None: broken
fn video(file: &File, media: Part) -> Option<Result<Movie, &'static str>> {
    let table = media.find(file, b"minf")?.find(file, b"stbl")?;
    let entry = table.find(file, b"stsd")?.get::<44>(file, 0)?;
    let pictures = table.find(file, b"stsz")?.get::<12>(file, 0)?;
    let ms = length(file, media.find(file, b"mdhd")?)?;
    let side = |at: usize| i32::from(u16::from_be_bytes([entry[at], entry[at + 1]]));
    let (w, h) = (side(40), side(42));
    if w == 0 || h == 0 || pictures[8..] == [0; 4] {
        return None;
    }
    let codec = match &entry[12..16] {
        b"avc1" | b"avc3" => Codec::H264,
        b"hvc1" | b"hev1" => Codec::H265,
        _ => return Some(Err(FORMAT)),
    };
    Some(if w > WIDEST || h > TALLEST { Err(LARGE) } else { Ok(Movie { ms, codec }) })
}

/// mdhd, in milliseconds
fn length(file: &File, head: Part) -> Option<i64> {
    let wide = head.get::<20>(file, 0)?[0] == 1;
    let (scale, length) =
        if wide { (head.u32(file, 20)?, u64::from_be_bytes(head.get(file, 24)?)) } else { (head.u32(file, 12)?, u64::from(head.u32(file, 16)?)) };
    let ms = i64::try_from(length).ok()?.checked_mul(1000)?.checked_div(i64::from(scale))?;
    (ms > 0).then_some(ms)
}
