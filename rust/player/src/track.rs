//! Walks over the pictures of a MOV or MP4 with its index. The index stays in the file: of each of its tables only a few KB
//! are in memory, however long the recording is.

use std::fs::File;

use crate::boxes::Part;
use crate::source::LONGEST_US;

const WINDOW: usize = 4096;
/// The first one shown is among so many
const FIRST_LOOK: usize = 32;
/// 19 hours at 60 a second. A damaged index of a few bytes can say 4 billion: counting through them takes minutes
const PICTURES_MOST: u32 = 1 << 22;
/// Key pictures that are remembered for the next search: backwards there are many
const KEYS: usize = 32;

fn word(entry: &[u8], nth: usize) -> u32 {
    entry.get(nth * 4..nth * 4 + 4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// One table of the index. The default: it is missing
#[derive(Debug, Default)]
struct Table {
    /// Its entries
    part: Part,
    /// Bytes of one
    width: usize,
    n: u32,
    /// The entries in `window`
    first: u32,
    window: Vec<u8>,
}

impl Table {
    /// `head`: bytes before the first entry, the last 4 of them say how many there are
    fn open(file: &File, stbl: Part, kind: &[u8; 4], head: u64, width: usize) -> Option<Self> {
        let whole = stbl.find(file, kind)?;
        let n = whole.u32(file, head - 4)?;
        let part = whole.from(head);
        (u64::from(n) * width as u64 <= part.len()).then_some(Self { part, width, n, ..Self::default() })
    }

    fn entry(&mut self, file: &File, i: u32) -> Option<&[u8]> {
        if i >= self.n {
            return None;
        }
        let have = (self.window.len() / self.width) as u32;
        if i < self.first || i - self.first >= have {
            let count = ((WINDOW / self.width) as u32).min(self.n - i) as usize;
            self.first = i;
            self.window.resize(count * self.width, 0);
            if self.part.read(file, u64::from(i) * self.width as u64, &mut self.window).is_none() {
                self.window.clear();
                return None;
            }
        }
        let at = (i - self.first) as usize * self.width;
        self.window.get(at..at + self.width)
    }
}

/// A table of runs, <how many> <value>, and where one is in it
#[derive(Clone, Copy, Debug, Default)]
struct Run {
    next: u32,
    left: u32,
    value: u32,
}

impl Run {
    /// Empty ones are left out. Whether there is one
    fn look(&mut self, table: &mut Table, file: &File) -> bool {
        while self.left == 0 {
            let Some(entry) = table.entry(file, self.next) else { return false };
            (self.left, self.value) = (word(entry, 0), word(entry, 1));
            self.next += 1;
        }
        true
    }
}

/// A place in it, and what is known of the picture there
#[derive(Clone, Copy, Debug, Default)]
pub struct Place {
    n: u32,
    pub size: u32,
    chunk: u32,
    in_chunk: u32,
    per_chunk: u32,
    run: u32,
    times: Run,
    shifts: Run,
    keys_i: u32,
    /// In 1/scale s
    decode: i64,
    /// Where it is in the file
    pub at: i64,
    pub key: bool,
}

impl Place {
    fn shift(&self) -> i64 {
        i64::from(self.shifts.value as i32)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Picture,
    End,
    Broken,
}

#[derive(Debug)]
pub struct Track {
    file: File,
    scale: i64,
    pub pictures: u32,
    /// 0: each has its own
    same_size: u32,
    /// The time of the first one shown
    zero: i64,
    times: Table,
    shifts: Table,
    runs: Table,
    sizes: Table,
    chunks: Table,
    keys: Table,
    /// The last key pictures that were passed
    passed_keys: Vec<Place>,
    /// us: there is no other one between the last of them and that
    passed: i64,
}

impl Track {
    /// None: its tables are broken
    pub fn open(file: File, stbl: Part, scale: u32) -> Option<Self> {
        let head: [u8; 12] = stbl.find(&file, b"stsz")?.get(&file, 0)?;
        let (same_size, pictures) = (word(&head, 1), word(&head, 2));
        if scale == 0 || pictures > PICTURES_MOST {
            return None;
        }
        // more runs than pictures are nonsense, and looking through them would take long
        let table = |kind, head, width| Table::open(&file, stbl, kind, head, width);
        let few = |t: Table| Table { n: t.n.min(pictures), ..t };
        let mut track = Self {
            scale: i64::from(scale),
            pictures,
            same_size,
            zero: 0,
            sizes: if same_size == 0 { table(b"stsz", 12, 4)? } else { Table::default() },
            times: few(table(b"stts", 8, 8)?),
            runs: table(b"stsc", 8, 12)?,
            chunks: table(b"stco", 8, 4).or_else(|| table(b"co64", 8, 8))?,
            // these two may be missing
            shifts: few(table(b"ctts", 8, 8).unwrap_or_default()),
            keys: few(table(b"stss", 8, 4).unwrap_or_default()),
            passed_keys: Vec::new(),
            passed: -1,
            file,
        };
        track.zero = track.first_shown()?;
        Some(track)
    }

    pub fn file(&self) -> &File {
        &self.file
    }

    fn first_shown(&mut self) -> Option<i64> {
        let mut p = self.first()?;
        let mut zero = p.decode + p.shift();
        for _ in 0..FIRST_LOOK {
            if self.step(&mut p) != Step::Picture {
                break;
            }
            zero = zero.min(p.decode + p.shift());
        }
        Some(zero)
    }

    fn first(&mut self) -> Option<Place> {
        let mut p = Place::default();
        (self.pictures > 0 && self.chunk_begin(&mut p) && self.look(&mut p)).then_some(p)
    }

    fn chunk_begin(&mut self, p: &mut Place) -> bool {
        // chunks are counted from 1 there
        if self.runs.entry(&self.file, p.run + 1).is_some_and(|e| word(e, 0).wrapping_sub(1) <= p.chunk) {
            p.run += 1;
        }
        let Some(per_chunk) = self.runs.entry(&self.file, p.run).map(|e| word(e, 1)) else { return false };
        let at = match self.chunks.entry(&self.file, p.chunk) {
            Some(&[a, b, c, d, e, f, g, h]) => i64::from_be_bytes([a, b, c, d, e, f, g, h]),
            Some(short) => i64::from(word(short, 0)),
            None => return false,
        };
        (p.per_chunk, p.at, p.in_chunk) = (per_chunk, at, 0);
        per_chunk > 0 && at >= 0
    }

    /// What the tables say of picture n
    fn look(&mut self, p: &mut Place) -> bool {
        if !p.times.look(&mut self.times, &self.file) || self.shifts.n > 0 && !p.shifts.look(&mut self.shifts, &self.file) {
            return false;
        }
        p.size = self.same_size;
        if p.size == 0 {
            let Some(size) = self.sizes.entry(&self.file, p.n).map(|e| word(e, 0)) else { return false };
            p.size = size;
        }
        p.key = self.keys.n == 0;
        while !p.key {
            let Some(key) = self.keys.entry(&self.file, p.keys_i).map(|e| word(e, 0)).filter(|k| *k <= p.n + 1) else { break };
            p.key = key == p.n + 1;
            p.keys_i += 1;
        }
        true
    }

    pub fn step(&mut self, p: &mut Place) -> Step {
        if p.n + 1 >= self.pictures {
            return Step::End;
        }
        p.n += 1;
        p.decode += i64::from(p.times.value);
        p.times.left -= 1;
        p.shifts.left = p.shifts.left.saturating_sub(1);
        p.at = p.at.saturating_add(i64::from(p.size));
        p.in_chunk += 1;
        if p.in_chunk >= p.per_chunk {
            p.chunk += 1;
            if !self.chunk_begin(p) {
                return Step::Broken;
            }
        }
        if self.look(p) {
            Step::Picture
        } else {
            Step::Broken
        }
    }

    fn to_us(&self, v: i64) -> i64 {
        let us = (v / self.scale).saturating_mul(1_000_000).saturating_add(v % self.scale * 1_000_000 / self.scale);
        us.clamp(-LONGEST_US, LONGEST_US)
    }

    /// When it is shown
    pub fn us(&self, p: &Place) -> i64 {
        self.to_us(p.decode + p.shift() - self.zero)
    }

    /// No later one is shown before that
    pub fn decode_us(&self, p: &Place) -> i64 {
        self.to_us(p.decode - self.zero)
    }

    fn remember(&mut self, p: Place) {
        if self.passed_keys.len() == KEYS {
            self.passed_keys.remove(0);
        }
        self.passed_keys.push(p);
    }

    /// From the last known key picture on, or from the very first one when it is before all that are known
    fn find_from(&mut self, us: i64) -> Option<Place> {
        if let (Some(first), Some(last)) = (self.passed_keys.first(), self.passed_keys.last()) {
            if us >= self.us(first) {
                return Some(*last);
            }
        }
        self.passed_keys.clear();
        self.passed = -1;
        let p = self.first()?;
        // also when it is none: nothing is before it
        self.remember(p);
        Some(p)
    }

    /// The key picture at or before that
    pub fn find(&mut self, us: i64) -> Option<Place> {
        let mut p = self.find_from(us)?;
        if us > self.passed {
            while self.step(&mut p) == Step::Picture {
                // decoded after it: so are all that follow
                if self.us(&p).saturating_sub(self.to_us(p.shift())) > us {
                    break;
                }
                if p.key && self.us(&p) <= us {
                    self.remember(p);
                }
            }
            self.passed = us;
        }
        let before = self.passed_keys.iter().rev().find(|k| self.us(k) <= us);
        before.or(self.passed_keys.first()).copied()
    }

    /// Pictures are not stored in the order they are shown in
    pub fn reorders(&mut self) -> bool {
        let mut first = None;
        for i in 0..self.shifts.n {
            let Some(shift) = self.shifts.entry(&self.file, i).map(|e| word(e, 1)) else { break };
            if *first.get_or_insert(shift) != shift {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{a_box, words, Folder};
    use std::time::{Duration, Instant};

    /// Every 25th is a key picture; 40 a second
    fn open(pictures: u32, times: &[u32]) -> Option<Track> {
        let folder = Folder::new("track");
        let keys: Vec<u32> = [0, 40].into_iter().chain((0..40).map(|k| k * 25 + 1)).collect();
        let table = [
            a_box(b"stsz", &words(&[0, 1, pictures])),
            a_box(b"stts", &words(times)),
            a_box(b"stsc", &words(&[0, 2, 1, 10, 1, 3, 7, 1])),
            a_box(b"stco", &words(&[0, 3, 100, 5000, 70])),
            a_box(b"stss", &words(&keys)),
        ]
        .concat();
        let file = folder.file("m", &table);
        let whole = Part::whole(&file).unwrap();
        Track::open(file, whole, 1000)
    }

    #[test]
    fn a_damaged_index_is_refused_at_once() {
        let began = Instant::now();
        assert!(open(4_000_000, &[0, 1, 4_000_000, 0]).is_some());
        assert!(open(4_000_000_000, &[0, 1, 4_000_000_000, 0]).is_none());
        assert!(open(0, &[0, 1, 0, 0]).is_none());
        assert!(open(10, &[0, 9, 10, 0]).is_none(), "more runs than the table has room for");
        assert!(began.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn times_without_end_stop_somewhere() {
        let folder = Folder::new("track-long");
        let table = [
            a_box(b"stsz", &words(&[0, 1, 100])),
            a_box(b"stts", &words(&[0, 1, 100, u32::MAX])),
            a_box(b"stsc", &words(&[0, 1, 1, 100, 1])),
            a_box(b"stco", &words(&[0, 1, 1])),
        ]
        .concat();
        let file = folder.file("m", &table);
        let whole = Part::whole(&file).unwrap();
        let mut t = Track::open(file, whole, 1).unwrap();
        let last = t.find(i64::MAX).unwrap();
        assert_eq!((last.n, t.us(&last)), (99, LONGEST_US));
    }

    #[test]
    fn it_walks_and_finds() {
        let mut t = open(23, &[0, 3, 0, 9, 3, 25, 20, 50]).unwrap();
        let mut p = t.first().unwrap();
        let mut seen = vec![(p.at, t.us(&p), p.key)];
        while t.step(&mut p) == Step::Picture {
            seen.push((p.at, t.us(&p), p.key));
        }
        assert_eq!(seen.len(), 23);
        assert_eq!((seen[0], seen[1], seen[9]), ((100, 0, true), (101, 25_000, false), (109, 375_000, false)));
        // the second and the third chunk: 10 in it, then 7
        assert_eq!((seen[10].0, seen[19].0, seen[20].0, seen[22].0), (5000, 5009, 70, 72));
        assert_eq!(t.find(10_000_000).unwrap().n, 0);
        assert!(!t.reorders());
    }

    #[test]
    fn the_key_picture_before() {
        let folder = Folder::new("track-keys");
        let keys: Vec<u32> = [0, 40].into_iter().chain((0..40).map(|k| k * 25 + 1)).collect();
        let table = [
            a_box(b"stsz", &words(&[0, 1, 1000])),
            a_box(b"stts", &words(&[0, 1, 1000, 25])),
            a_box(b"stsc", &words(&[0, 1, 1, 1000, 1])),
            a_box(b"co64", &words(&[0, 1, 1, 0])),
            a_box(b"stss", &words(&keys)),
        ]
        .concat();
        let file = folder.file("m", &table);
        let whole = Part::whole(&file).unwrap();
        let mut t = Track::open(file, whole, 1000).unwrap();
        // forwards, backwards further than it remembers, and behind the end
        for us in [0, 625_000, 624_999, 24_000_000, 23_000_000, 100_000, 99_000_000, 12_345_678] {
            let want = (us / 25_000).min(999) / 25 * 25;
            assert_eq!(i64::from(t.find(us).unwrap().n), want, "{us}");
        }
        assert_eq!(t.find(-5).unwrap().n, 0);
        assert_eq!(t.first().unwrap().at, 1 << 32);
    }
}
