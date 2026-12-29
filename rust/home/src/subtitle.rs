//! The subtitles of a recording (.srt), a line a second: "20:14:05  HDZero R1  15.8 V  12.500000, 7.250000". The battery is what the
//! flight controller writes on the screen; the position is the goggles' own, one for the whole recording (gps.rs). Home keeps both
//! while a receiver has the radio, and the file is made when the recording is over and gets its name (naming.rs).

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write as _};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::days::moment;
use crate::gps::Fix;
use crate::notes;
use crate::recorded_by::Who;

/// Seconds that are kept: more than a battery of the goggles lasts
const MOST: usize = 6 * 3600;
/// So many are written at once: the goggles' storage is not written every second
const AT_ONCE: usize = 60;
const FILE: u64 = 1024 * 1024;
/// Of the longest recording
pub const MOST_BYTES: u64 = 8 * 1024 * 1024;
/// What was said so long ago is not shown any more
const OLD_S: i64 = 3;
/// A recording is not longer, whatever its file says
const LONGEST_S: i64 = 12 * 3600;
/// The goggles do not move much. So often their position is kept
const PLACE_S: i64 = 60;
/// Before the recording: an older position may be that of another field
const PLACE_OLD_S: i64 = 3600;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Heard {
    Volts(i64, f32),
    Place(Fix),
}

/// On the goggles until the recordings have their files: they may be switched off before
#[derive(Debug, Default)]
pub struct Flight {
    file: PathBuf,
    heard: Vec<Heard>,
    /// So many of them are in the file
    stored: usize,
}

impl Heard {
    fn line(&self) -> String {
        match self {
            Heard::Volts(at, v) => format!("v|{at}|{v}\n"),
            Heard::Place(f) => format!("p|{}|{}|{}\n", f.at, f.north, f.east),
        }
    }

    /// Of a line that was cut short: nothing
    fn parse(line: &str) -> Option<Self> {
        let mut parts = line.strip_suffix('\n')?.split('|');
        let (kind, at) = (parts.next()?, parts.next()?.parse().ok()?);
        match kind {
            "v" => Some(Heard::Volts(at, parts.next()?.parse().ok()?)),
            "p" => Fix::new(at, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?).map(Heard::Place),
            _ => None,
        }
    }
}

impl Flight {
    pub fn load(file: PathBuf) -> Self {
        let text = notes::read(&file, FILE).unwrap_or_default();
        let heard: Vec<_> = text.split_inclusive('\n').filter_map(Heard::parse).collect();
        Self { file, stored: heard.len(), heard }
    }

    pub fn is_empty(&self) -> bool {
        self.heard.is_empty()
    }

    fn hears(&mut self, new: Heard) -> io::Result<()> {
        if self.heard.len() >= MOST {
            self.heard.drain(..MOST / 4);
            self.write_all()?;
        }
        self.heard.push(new);
        if self.heard.len() - self.stored >= AT_ONCE {
            self.keep()
        } else {
            Ok(())
        }
    }

    /// `at`: seconds of the clock
    pub fn has_volts(&mut self, at: i64, volts: f32) -> io::Result<()> {
        let is_said = self.heard.iter().rev().take(2).any(|h| matches!(h, Heard::Volts(then, _) if *then == at));
        if is_said {
            Ok(())
        } else {
            self.hears(Heard::Volts(at, volts))
        }
    }

    fn places(&self) -> impl DoubleEndedIterator<Item = &Fix> {
        self.heard.iter().filter_map(|h| if let Heard::Place(f) = h { Some(f) } else { None })
    }

    pub fn is_at(&mut self, fix: Fix) -> io::Result<()> {
        let is_soon = self.places().next_back().is_some_and(|last| (0..PLACE_S).contains(&(fix.at - last.at)));
        if is_soon {
            Ok(())
        } else {
            self.hears(Heard::Place(fix))
        }
    }

    /// The user does not want them
    pub fn forget_places(&mut self) -> io::Result<()> {
        if self.places().next().is_none() {
            return Ok(());
        }
        self.heard.retain(|h| !matches!(h, Heard::Place(_)));
        self.write_all()
    }

    fn write_all(&mut self) -> io::Result<()> {
        self.stored = 0;
        self.remove()?;
        self.keep()
    }

    fn remove(&self) -> io::Result<()> {
        fs::remove_file(&self.file).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
    }

    /// What is not in the file yet
    pub fn keep(&mut self) -> io::Result<()> {
        if self.stored == self.heard.len() {
            return Ok(());
        }
        let text: String = self.heard[self.stored..].iter().map(Heard::line).collect();
        OpenOptions::new().append(true).create(true).mode(0o600).open(&self.file)?.write_all(text.as_bytes())?;
        self.stored = self.heard.len();
        Ok(())
    }

    /// No recording waits for it
    pub fn forget(&mut self) -> io::Result<()> {
        if self.heard.is_empty() {
            return Ok(());
        }
        (self.heard, self.stored) = (Vec::new(), 0);
        self.remove()
    }

    /// What was last said at that moment
    pub fn volts(&self, at: i64) -> Option<f32> {
        let said = self.heard.iter().rev().filter_map(|h| if let Heard::Volts(then, v) = h { Some((*then, *v)) } else { None });
        said.take_while(|(then, _)| at - then < OLD_S).find(|(then, _)| *then <= at).map(|(_, v)| v)
    }

    /// Where a recording was made: the last position before it began, or else the first one in it
    pub fn place(&self, began: i64, ended: i64) -> Option<Fix> {
        let before = self.places().rev().find(|f| f.at <= began).filter(|f| began - f.at <= PLACE_OLD_S);
        before.or_else(|| self.places().find(|f| (began..=ended).contains(&f.at))).copied()
    }
}

fn stamp(ms: i64) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// "  12.500000, 7.250000 (4 min old)"
fn place_said(place: Option<Fix>, began: i64) -> String {
    let Some(f) = place else { return String::new() };
    let old = Some((began - f.at) / 60).filter(|m| *m > 0).map_or(String::new(), |m| format!(" ({m} min old)"));
    format!("  {:.6}, {:.6}{old}", f.north, f.east)
}

/// `began`: s since 1970. `volts`: at the nth second. `None`: it is not known when it was, or how long
pub fn text(began: i64, ms: i64, who: &Who, place: Option<Fix>, volts: impl Fn(i64) -> Option<f32>) -> Option<String> {
    if ms <= 0 || ms > LONGEST_S * 1000 {
        return None;
    }
    let (from, place) = ([who.receiver(), &who.channel].join(" "), place_said(place, began));
    let mut out = String::new();
    for n in 0..(ms + 999) / 1000 {
        let time = moment(began + n)?.time();
        let volts = volts(n).map_or(String::new(), |v| format!("  {v:.1} V"));
        let (from_ms, to_ms) = (stamp(n * 1000), stamp(((n + 1) * 1000).min(ms)));
        let second = (began + n).rem_euclid(60);
        writeln!(out, "{}\n{from_ms} --> {to_ms}\n{time}:{second:02}  {}{volts}{place}\n", n + 1, from.trim_end()).ok()?;
    }
    Some(out)
}

/// Whole on the card, or not there. Under another name until then
pub fn store(path: &Path, text: &str) -> io::Result<()> {
    let new = path.with_extension("new");
    let whole = || {
        let mut out = File::create(&new)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        fs::rename(&new, path)
    };
    whole().inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&new);
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const NOW: i64 = 1_800_000_000;

    fn who() -> Who {
        Who { engine: "open_ofdm".into(), channel: "R1".into(), name: "Whoop".into() }
    }

    fn fix(at: i64, north: f64) -> Fix {
        Fix::new(at, north, -7.25).unwrap()
    }

    #[test]
    fn a_file() {
        let volts = |n: i64| (n == 0).then_some(15.83);
        let time = |at: i64| format!("{}:{:02}", moment(at).unwrap().time(), at % 60);
        let (a, b) = (time(NOW), time(NOW + 1));
        let all = |place: &str| {
            let first = format!("1\n00:00:00,000 --> 00:00:01,000\n{a}  HDZero R1  15.8 V{place}\n\n");
            format!("{first}2\n00:00:01,000 --> 00:00:01,500\n{b}  HDZero R1{place}\n\n")
        };
        let text = |began: i64, ms: i64, place: Option<Fix>| text(began, ms, &who(), place, volts);
        assert_eq!(text(NOW, 1500, None).unwrap(), all(""));
        assert_eq!(text(NOW, 1500, Some(fix(NOW - 30, 12.5))).unwrap(), all("  12.500000, -7.250000"));
        assert_eq!(text(NOW, 1500, Some(fix(NOW - 250, 12.5))).unwrap(), all("  12.500000, -7.250000 (4 min old)"));
        assert_eq!((text(5, 1500, None), text(NOW, 0, None)), (None, None));
        assert_eq!(stamp(3_723_004), "01:02:03,004");
    }

    #[test]
    fn one_place_for_a_recording() {
        let root = Folder::new("flight-place");
        let mut f = Flight::load(root.path("flight"));
        assert_eq!(f.place(NOW, NOW + 100), None);
        for (at, north) in [(0, 1.0), (30, 2.0), (70, 3.0), (5000, 4.0)] {
            f.is_at(fix(NOW + at, north)).unwrap();
        }
        let north = |began: i64, ended: i64| f.place(NOW + began, NOW + ended).map(|f| f.north);
        assert_eq!([north(10, 60), north(80, 90), north(-50, -10), north(-50, 10)], [Some(1.0), Some(3.0), None, Some(1.0)]);
        // that was an hour before
        assert_eq!([north(4000, 4100), north(4000, 6000)], [None, Some(4.0)]);
        f.has_volts(NOW, 15.0).unwrap();
        f.forget_places().unwrap();
        assert_eq!((f.place(NOW + 10, NOW + 60), f.volts(NOW)), (None, Some(15.0)));
        assert_eq!(fs::read_to_string(root.path("flight")).unwrap(), format!("v|{NOW}|15\n"));
    }

    #[test]
    fn what_was_heard_outlasts_the_goggles() {
        let root = Folder::new("flight");
        let mut f = Flight::load(root.path("flight"));
        f.is_at(fix(NOW, 12.5)).unwrap();
        for n in 0..AT_ONCE as i64 + 4 {
            f.has_volts(NOW + n, 16.0 - n as f32 / 10.0).unwrap();
            f.has_volts(NOW + n, 1.0).unwrap(); // the same second
        }
        let again = Flight::load(root.path("flight"));
        assert_eq!((again.heard.len(), again.volts(NOW + 1)), (AT_ONCE, Some(15.9)));
        assert!(again.place(NOW + 5, NOW + 6) == Some(fix(NOW, 12.5)));
        f.keep().unwrap();
        assert_eq!(Flight::load(root.path("flight")).heard, f.heard);
        // cut short in the last line
        let text = fs::read(root.path("flight")).unwrap();
        fs::write(root.path("flight"), &text[..text.len() - 3]).unwrap();
        assert_eq!(Flight::load(root.path("flight")).heard.len(), f.heard.len() - 1);
        f.forget().unwrap();
        assert!(!root.path("flight").exists() && f.is_empty());
        f.forget().unwrap();
    }

    #[test]
    fn an_old_word_is_none() {
        let root = Folder::new("flight-old");
        let mut f = Flight::load(root.path("flight"));
        f.has_volts(NOW, 15.0).unwrap();
        f.has_volts(NOW + 1, 14.0).unwrap();
        assert_eq!([0, 1, 3, 4, -1].map(|n| f.volts(NOW + n)), [Some(15.0), Some(14.0), Some(14.0), None, None]);
    }

    #[test]
    fn it_does_not_grow() {
        let root = Folder::new("flight-most");
        let mut f = Flight::load(root.path("flight"));
        for n in 0..MOST as i64 + 100 {
            f.has_volts(NOW + n, 15.25).unwrap();
        }
        assert!(f.heard.len() <= MOST && fs::metadata(root.path("flight")).unwrap().len() < FILE);
        assert_eq!(f.volts(NOW + MOST as i64 + 99), Some(15.25));
    }

    #[test]
    fn whole_or_not_there() {
        let root = Folder::new("srt");
        root.put("card/x", "", 1);
        store(&root.path("card/a b.srt"), "x").unwrap();
        assert_eq!(fs::read_dir(root.path("card")).unwrap().count(), 2);
        assert!(store(&root.path("nowhere/a.srt"), "x").is_err());
    }
}
