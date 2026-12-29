//! Where the goggles are, for the recordings. Their GPS belongs to DJI's system, which sends the position to the aircraft, so it is
//! never opened here: that program also writes each reading to the system's log, about once a second, and Home reads it there. The
//! chip, DJI's program and what it sends are not touched.
//!
//! No satellites, as in a house: DJI's program says so with each reading, and then there is no position. Never in Home's own log.

use std::io::{self, ErrorKind, Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use home_ui::{socket, tg};

use crate::days::CLOCK_IS_SET;

const LOG: &str = "/dev/socket/logdr";
/// DJI's program for the system
const TAG: &[u8] = b"DUSS5A";
/// The log's own limit for an entry, with its head
const ENTRY: usize = 5120;
/// Some seconds: about 300 come in one
const LINES: usize = 2000;
/// More than the log ever has of them
const OLD_S: i64 = 120;
const WAIT: Duration = Duration::from_millis(500);
/// Android's word for "latitude and longitude are known"
const HAS_PLACE: i32 = 1;

/// Where, and when that was
#[derive(Clone, Copy, PartialEq)]
pub struct Fix {
    /// Seconds of the clock
    pub at: i64,
    /// Degrees
    pub north: f64,
    pub east: f64,
}

/// Not where: this may end up in a log
impl std::fmt::Debug for Fix {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "a position at {}", self.at)
    }
}

impl Fix {
    /// `None`: that is no place, or the zero of a chip that knows none
    pub fn new(at: i64, north: f64, east: f64) -> Option<Self> {
        let is_place = north.abs() <= 90.0 && east.abs() <= 180.0 && (north, east) != (0.0, 0.0);
        is_place.then_some(Self { at, north, east })
    }
}

/// The lines of one reading come one after the other: latitude, longitude, altitude, time, flags
#[derive(Default)]
struct Reading {
    north: Option<f64>,
    east: Option<f64>,
    last: Option<Fix>,
}

impl Reading {
    fn line(&mut self, at: i64, text: &str) {
        let Some((_, text)) = text.split_once("GNSS: ") else { return };
        let Some((what, value)) = text.trim_end().split_once(':') else { return };
        let value = value.trim();
        match what {
            "latitude" => (self.north, self.east) = (value.parse().ok(), None),
            // DJI's spelling
            "longtitude" => self.east = value.parse().ok(),
            "flags" => {
                let place = self.north.take().zip(self.east.take());
                let is_known = value.parse::<i32>().is_ok_and(|flags| flags & HAS_PLACE != 0);
                self.last = place.filter(|_| is_known).and_then(|(north, east)| Fix::new(at, north, east)).or(self.last);
            }
            _ => {}
        }
    }

    /// An entry of the log: its head, a byte for how important it is, the tag, the text
    /// When it was, by the log's clock
    fn entry(&mut self, bytes: &[u8]) -> Option<i64> {
        let number = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
        let head = usize::from(u16::from_le_bytes(bytes.get(2..4)?.try_into().ok()?));
        let mut parts = bytes.get(head + 1..)?.split(|b| *b == 0);
        let at = i64::from(number(12)?);
        if parts.next()? == TAG {
            self.line(at, std::str::from_utf8(parts.next()?).ok()?);
        }
        Some(at)
    }
}

/// The last position that DJI's program has read in the last seconds; `day` is the clock's time now, in seconds. Waits, half a second at most: not for a page
pub fn read(day: i64) -> io::Result<Option<Fix>> {
    let mut line = socket::packets(Path::new(LOG))?;
    line.set_read_timeout(Some(WAIT))?;
    line.write_all(format!("dumpLogs lids=0 tail={LINES}").as_bytes())?;
    let end = Instant::now() + WAIT;
    last(line, Clocks { up: tg::now() / 1000, day }, || Instant::now() >= end)
}

/// The same moment, in seconds
#[derive(Clone, Copy)]
struct Clocks {
    /// Since the start
    up: i64,
    day: i64,
}

impl Clocks {
    /// How long ago an entry is. The log has the clock of the day (measured), though DJI's setting names the other one: either is read
    fn age(self, at: i64) -> i64 {
        if at >= CLOCK_IS_SET {
            self.day - at
        } else {
            self.up - at
        }
    }
}

/// The log does not say where it ends, and goes on with what is new: until an entry from after `now`, or until `is_late`
fn last(mut line: impl Read, now: Clocks, is_late: impl Fn() -> bool) -> io::Result<Option<Fix>> {
    let mut reading = Reading::default();
    let mut bytes = [0; ENTRY];
    while !is_late() {
        let n = match line.read(&mut bytes) {
            Ok(0) => break,
            Ok(n) => n,
            // nothing new comes
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => return Err(e),
        };
        // one that is not whole says nothing
        if reading.entry(&bytes[..n]).is_some_and(|at| now.age(at) < 0) {
            break;
        }
    }
    let place = reading.last.map(|fix| (now.age(fix.at), fix)).filter(|(age, _)| (0..=OLD_S).contains(age));
    Ok(place.map(|(age, fix)| Fix { at: now.day - age, ..fix }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(tag: &str, at: u32, text: &str) -> Vec<u8> {
        let mut e = vec![0, 0, 28, 0];
        for n in [948u32, 950, at, 7, 0, 0] {
            e.extend(n.to_le_bytes());
        }
        e.push(4);
        e.extend([tag.as_bytes(), b"\0", text.as_bytes(), b"\0"].concat());
        e
    }

    fn read(lines: &[&str]) -> Option<Fix> {
        let mut r = Reading::default();
        for (i, l) in lines.iter().enumerate() {
            r.entry(&entry("DUSS5A", 100 + i as u32, &format!("[ZV902] GNSS: {l}\n"))).unwrap();
        }
        r.last
    }

    #[test]
    fn a_reading() {
        let whole = ["latitude:  12.500000", "longtitude: -7.250000", "altitude: 400.000000", "timestamp: 5", "flags: 31"];
        assert!(read(&whole) == Fix::new(104, 12.5, -7.25) && read(&whole).is_some());
        // without satellites, as in a house
        assert_eq!(read(&["latitude:  12.500000", "longtitude: -7.250000", "flags: 0"]), None);
        assert_eq!(read(&["latitude:  0.000000", "longtitude: 0.000000", "flags: 1"]), None);
        assert_eq!(read(&["latitude:  95.000000", "longtitude: 0.000000", "flags: 1"]), None);
        // half of one, and half of the next
        assert_eq!(read(&["longtitude: 7.000000", "flags: 1", "latitude: 3.000000", "flags: 1", "flags: 1"]), None);
        // the last good one stays, with its own time
        let lost = ["latitude: 1.500000", "longtitude: 2.500000", "flags: 1", "latitude: 0.000000", "longtitude: 0.000000", "flags: 0"];
        assert!(read(&lost) == Fix::new(102, 1.5, 2.5));
    }

    /// One entry a time, then nothing more
    struct Log(Vec<Vec<u8>>);

    impl Read for Log {
        fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
            if self.0.is_empty() {
                return Err(ErrorKind::WouldBlock.into());
            }
            let e = self.0.remove(0);
            out[..e.len()].copy_from_slice(&e);
            Ok(e.len())
        }
    }

    fn log(at: &[u32]) -> Log {
        let lines = ["GNSS: latitude: 1.5", "GNSS: longtitude: 2.5", "GNSS: flags: 1"];
        Log(at.iter().flat_map(|at| lines.map(|l| entry("DUSS5A", *at, l))).collect())
    }

    #[test]
    fn either_clock() {
        const DAY: u32 = 1_800_000_000;
        let now = Clocks { up: 1000, day: i64::from(DAY) };
        let at = |l: Log| last(l, now, || false).unwrap().map(|fix| fix.at);
        assert_eq!(at(log(&[990, 997])), Some(1_799_999_997));
        assert_eq!(at(log(&[])), None);
        // it goes on without an end
        assert_eq!(at(log(&[1000, 1001, 1002])), Some(now.day));
        assert_eq!(at(log(&[DAY - 9, DAY - 3])), Some(now.day - 3));
        assert_eq!(at(log(&[DAY - 3, DAY + 1, DAY + 2])), Some(now.day - 3));
        assert_eq!(at(log(&[DAY - 800])), None, "too long ago");
        assert_eq!(at(log(&[800])), None, "too long ago");
        assert_eq!(last(log(&[1000]), now, || true).unwrap(), None, "it takes too long");
        assert!(last(io::Cursor::new([]), now, || false).unwrap().is_none());
    }

    #[test]
    fn others_say_nothing() {
        let mut r = Reading::default();
        for text in ["GNSS: latitude: 1.5", "GNSS: longtitude: 2.5", "GNSS: flags: 1"] {
            r.entry(&entry("Other", 1, text)).unwrap();
        }
        assert_eq!(r.last, None);
        let whole = entry("DUSS5A", 1, "GNSS: flags: 1");
        for n in 0..whole.len() {
            r.entry(&whole[..n]);
        }
        assert_eq!(r.last, None);
    }

    #[test]
    fn it_is_not_written_where_it_is() {
        assert_eq!(format!("{:?}", Fix::new(9, 12.5, 7.25).unwrap()), "a position at 9");
    }
}
