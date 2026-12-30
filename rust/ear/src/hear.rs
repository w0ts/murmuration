//! The part of tg-listen that does the sums (not in this source): takes come in through a pipe, and at the end there is
//! one small file with what was heard. The samples can hold anybody's Wi-Fi: they are only counted with, and written nowhere.
//!
//! Each record is a head of 8 words of 32 bits, lowest byte first: "TGEA", what (1: the band, 2: a take, 3: the end), and
//!   the band   from MHz, to MHz
//!   a take     kHz of its middle, the radio's gain step, bytes that follow, bytes of them to leave out (the change of frequency)
//!   the end    1: the whole band was listened to
//!
//! The file, whole or not there (`run/radio/heard`):
//!   boot=<this power-on> / run=<tg-listen's process> / heard=<receiver> mhz=<n> db=<n> a line each / end=<ok|stopped> looks=<n>
use std::fmt::Write as _;
use std::fs;
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use crate::num::C;
use crate::round::{Found, Round};

const MAGIC: u32 = u32::from_le_bytes(*b"TGEA");
const BAND: u32 = 1;
const TAKE: u32 = 2;
const END: u32 = 3;
const HEAD: usize = 32;
/// I and Q of two antennas, 16 bits each
const SAMPLE: usize = 8;
/// LISTEN_BIG_LEN of listen_look.h, 14 ms
const MOST: usize = 14 * 179_200;
/// Shorter than this nothing can be told
const LEAST: usize = 4096 * SAMPLE;

fn bad(what: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, what.to_owned())
}

/// None: the pipe ended, in the order it should or not
fn head(from: &mut impl Read) -> io::Result<Option<[u32; 7]>> {
    let mut bytes = [0u8; HEAD];
    match from.read_exact(&mut bytes) {
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        done => done?,
    }
    let word = |i: usize| u32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]);
    if word(0) != MAGIC {
        return Err(bad("not from this version of tg-listen"));
    }
    Ok(Some(std::array::from_fn(|i| word(i + 1))))
}

/// Of the radio's 45 dB each step takes 2 away
fn gain_db(step: u32) -> f32 {
    45.0 - 2.0 * step as f32
}

fn antenna(take: &[u8], which: usize) -> Vec<C> {
    let v = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]]));
    take.chunks_exact(SAMPLE).map(|s| C::new(v(&s[4 * which..]), v(&s[4 * which + 2..]))).collect()
}

#[derive(Debug, PartialEq)]
pub struct Said {
    pub found: Vec<Found>,
    pub looks: u32,
    pub whole: bool,
}

/// Until the pipe ends
pub fn listen_to(mut from: impl Read) -> io::Result<Said> {
    let (mut round, mut looks, mut whole) = (Round::default(), 0, false);
    let mut bytes = Vec::new();
    while let Some([what, a, b, c, d, ..]) = head(&mut from)? {
        match what {
            BAND if a < b => round = Round::new(f64::from(a), f64::from(b)),
            TAKE => {
                let (len, skip) = (c as usize, d as usize);
                if len > MOST || len % SAMPLE != 0 || skip % SAMPLE != 0 {
                    return Err(bad("a take of an odd length"));
                }
                bytes.resize(len, 0);
                match from.read_exact(&mut bytes) {
                    Err(e) if e.kind() == ErrorKind::UnexpectedEof => break,
                    done => done?,
                }
                let Some(steady) = bytes.get(skip..).filter(|s| s.len() >= LEAST) else { continue };
                for which in 0..2 {
                    round.hears(&antenna(steady, which), f64::from(a) / 1000.0, gain_db(b));
                }
                looks += 1;
            }
            END => whole = a == 1,
            _ => return Err(bad("an unknown record")),
        }
    }
    Ok(Said { found: round.all(), looks, whole })
}

pub fn text(said: &Said, boot: &str, run: &str) -> String {
    let mut out = format!("boot={boot}\nrun={run}\n");
    for f in &said.found {
        // to a String this cannot fail
        let _ = writeln!(out, "heard={} mhz={:.0} db={:.0}", f.which.id(), f.mhz, f.db);
    }
    let _ = writeln!(out, "end={} looks={}", if said.whole { "ok" } else { "stopped" }, said.looks);
    out
}

/// `<file> <boot> <run>`: the words behind Home's `--ear`
pub fn run(from: impl Read, file: &Path, boot: &str, run: &str) -> io::Result<()> {
    let said = listen_to(from)?;
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, text(&said, boot, run)).and_then(|()| fs::rename(&tmp, file)).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&tmp);
    })
}
