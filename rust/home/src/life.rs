//! Home's sign of life (tinkerglass's tg_life.h). While it shows a page, core.display looks at the one behind the page's pixels
//! and ends a hung Home. While it is hidden nothing covers the picture, but no receiver could be stopped: so the same record lies
//! in a file of our own, in RAM, and the next Home, started by Back or Left, looks at that one.

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_ui::{child, tg};

const FILE: &str = "/tmp/tinkerglass-home-life";
const MAGIC: u32 = 0x3146_494c;
const SIZE: usize = 32;
/// TG_LIFE_DONE: closed as it should. Without it DJI's menu names tinkerglass's console (core/menu/way_in.h)
const DONE: u32 = 2;
/// TG_LIFE_BLIND: it runs, and its page cannot be opened
const BLIND: u32 = 3;
const ROUND_MS: u64 = 20;
const ENDED_ROUNDS: u32 = 150;

// How long without a count, as tg_life.h has it
const ROUND_MOST_MS: i64 = 60;
const LOOK_MS: i64 = 500;
const QUIET_MS: i64 = 1500;
const SLOW_MS: i64 = 5000;
const PROMISE_MOST_MS: i64 = 10_000;
/// So much processor time since LOOK_MS, and still no count: in a circle
const BUSY_MS: i64 = 800;

/// `tg_life`
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Record {
    beat: u32,
    /// Of the process, in the kernel's ticks: not a later one with this number
    start: u64,
    pid: i32,
    promise: u32,
    how: u32,
}

impl Record {
    fn bytes(&self) -> [u8; SIZE] {
        let mut b = [0; SIZE];
        // without a start nobody looks at it
        let magic = if self.start == 0 { 0 } else { MAGIC };
        b[..4].copy_from_slice(&magic.to_ne_bytes());
        b[4..8].copy_from_slice(&self.beat.to_ne_bytes());
        b[8..16].copy_from_slice(&self.start.to_ne_bytes());
        b[16..20].copy_from_slice(&self.pid.to_ne_bytes());
        b[20..24].copy_from_slice(&self.promise.to_ne_bytes());
        b[24..28].copy_from_slice(&self.how.to_ne_bytes());
        b
    }

    fn from_bytes(b: &[u8; SIZE]) -> Option<Self> {
        let word = |at: usize| b[at..at + 4].try_into().map(u32::from_ne_bytes).ok();
        let start = u64::from_ne_bytes(b[8..16].try_into().ok()?);
        let pid = i32::from_ne_bytes(b[16..20].try_into().ok()?);
        let is = word(0)? == MAGIC && pid > 1 && start != 0;
        is.then_some(Self { beat: word(4)?, start, pid, promise: word(20)?, how: word(24)? })
    }

    fn read(file: &File) -> Option<Self> {
        let mut b = [0; SIZE];
        file.read_exact_at(&mut b, 0).ok()?;
        Self::from_bytes(&b)
    }

    /// The same process still, and not only its remains
    fn is_there(&self) -> bool {
        Process::read(self.pid).is_some_and(|p| p.start == self.start && !matches!(p.state, 'Z' | 'X'))
    }
}

/// What /proc/<pid>/stat says
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Process {
    state: char,
    start: u64,
    busy_ms: i64,
}

impl Process {
    fn parse(stat: &str, ticks: i64) -> Option<Self> {
        let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_ascii_whitespace().collect();
        let number = |at: usize| rest.get(at)?.parse::<u64>().ok();
        let busy = i64::try_from(number(11)? + number(12)?).ok()?;
        Some(Self { state: rest.first()?.chars().next()?, start: number(19)?, busy_ms: busy.checked_mul(1000)?.checked_div(ticks)? })
    }

    fn read(pid: i32) -> Option<Self> {
        let stat = fs::read(format!("/proc/{pid}/stat")).ok()?;
        Self::parse(&String::from_utf8_lossy(&stat), tg::ticks_a_second())
    }
}

/// Rounds of looking at one record, each for ROUND_MOST_MS at most: when the whole goggles stand still, no time passes
#[derive(Debug, Default)]
struct Watch {
    last: Record,
    at: i64,
    quiet_ms: i64,
    busy_ms: Option<i64>,
}

impl Watch {
    /// Whether it is hung
    fn look(&mut self, l: &Record, now: i64, process: impl FnOnce() -> Option<Process>) -> bool {
        if self.last == *l {
            self.quiet_ms += (now - self.at).clamp(0, ROUND_MOST_MS);
        } else {
            *self = Self { last: *l, ..Self::default() };
        }
        self.at = now;
        if self.quiet_ms < LOOK_MS {
            return false;
        }
        let p = process();
        if p.is_some_and(|p| p.start != l.start) {
            return false;
        }
        let since = p.map(|p| p.busy_ms - *self.busy_ms.get_or_insert(p.busy_ms));
        if self.quiet_ms < QUIET_MS.max(i64::from(self.last.promise).min(PROMISE_MOST_MS)) {
            return false;
        }
        // waiting for the storage, or for its turn: slow
        self.quiet_ms >= SLOW_MS || p.zip(since).is_some_and(|(p, since)| p.state != 'D' && !(p.state == 'R' && since < BUSY_MS))
    }
}

/// Ours
#[derive(Default)]
pub struct Life {
    record: Record,
    file: Option<File>,
}

impl Life {
    pub fn begin() -> Self {
        let pid = std::process::id() as i32;
        let start = Process::read(pid).map_or(0, |p| p.start);
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o644).custom_flags(libc::O_NOFOLLOW).open(tg::path(FILE));
        let file = file.inspect_err(|why| tg::log('W', &format!("{FILE}: {why}"))).ok();
        let mut life = Self { record: Record { beat: 1, start, pid, ..Record::default() }, file };
        life.put();
        life
    }

    fn put(&mut self) {
        if self.file.as_ref().is_some_and(|f| f.write_all_at(&self.record.bytes(), 0).is_err()) {
            self.file = None;
        }
    }

    pub fn goes_on(&mut self) {
        self.record.beat = self.record.beat.wrapping_add(1);
        self.put();
    }

    /// Whether its page could not be opened: then DJI's menu has the console
    pub fn blind(&mut self, blind: bool) {
        self.record.how = if blind { BLIND } else { 0 };
        self.put();
    }

    /// The last thing Home does
    pub fn done(&mut self) {
        self.record.how = DONE;
        self.put();
    }

    /// What comes next may take so long; 0: done
    pub fn takes(&mut self, ms: u32) {
        self.record.promise = ms;
        self.goes_on();
    }
}

/// The Home that has the lock: does it live? As soon as it counts, yes. Whether it was hung, and has ended
fn hung_has_ended(file: &File) -> bool {
    let Some(first) = Record::read(file).filter(Record::is_there) else { return false };
    let began = Instant::now();
    let mut watch = Watch::default();
    loop {
        let Some(l) = Record::read(file).filter(|l| (l.pid, l.start, l.beat) == (first.pid, first.start, first.beat)) else { return false };
        if watch.look(&l, began.elapsed().as_millis() as i64, || Process::read(l.pid)) {
            break;
        }
        if !l.is_there() {
            return false;
        }
        sleep(Duration::from_millis(ROUND_MS));
    }
    tg::log('W', &format!("the home screen before this one ({}) hangs: ended", first.pid));
    if let Err(why) = child::kill(first.pid) {
        tg::log('E', &format!("{} cannot be ended: {why}", first.pid));
        return false;
    }
    (0..ENDED_ROUNDS).any(|_| {
        let gone = !first.is_there();
        if !gone {
            sleep(Duration::from_millis(ROUND_MS));
        }
        gone
    })
}

/// Whether the Home that had the lock was hung and has ended; then the lock is ours
pub fn replaces(lock: &File) -> bool {
    let path: &Path = &tg::path(FILE);
    let Ok(file) = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(path) else { return false };
    hung_has_ended(&file)
        && (0..10).any(|_| {
            let ours = tg::lock(lock);
            if !ours {
                sleep(Duration::from_millis(ROUND_MS));
            }
            ours
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_tinkerglass_has_it() {
        let header = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tg/device/sdk/tg_life.h");
        let header = fs::read_to_string(header).unwrap();
        let has = |name: &str, value: &str| {
            assert!(header.lines().any(|l| l.split_ascii_whitespace().collect::<Vec<_>>().get(..3) == Some(&["#define", name, value])), "{name}");
        };
        has("TG_LIFE_MAGIC", "0x3146494cu");
        for (name, value) in [
            ("LIFE_ROUND_MS", ROUND_MOST_MS),
            ("LIFE_LOOK_MS", LOOK_MS),
            ("LIFE_QUIET_MS", QUIET_MS),
            ("LIFE_SLOW_MS", SLOW_MS),
            ("LIFE_PROMISE_MS", PROMISE_MOST_MS),
            ("LIFE_CPU_MS", BUSY_MS),
        ] {
            has(name, &value.to_string());
        }
        assert!(header.contains("uint32_t magic, beat;\n    uint64_t start;") && header.contains("int32_t pid;\n    uint32_t promise_ms, how, spare;"));
        assert!(header.contains("enum { TG_LIFE_HIDE, TG_LIFE_END, TG_LIFE_DONE, TG_LIFE_BLIND };"));
        let r = Record { beat: 7, start: 9, pid: 11, promise: 13, how: DONE };
        assert_eq!(Record::from_bytes(&r.bytes()), Some(r));
        assert_eq!(Record::from_bytes(&Record { start: 0, ..r }.bytes()), None);
    }

    fn quiet_until(l: &Record, p: impl Fn(i64) -> Option<Process>) -> i64 {
        let mut w = Watch::default();
        (0..20_000).step_by(20).find(|ms| w.look(l, *ms, || p(*ms))).unwrap_or(-1)
    }

    #[test]
    fn hung_or_slow() {
        let l = Record { beat: 1, start: 5, pid: 9, ..Record::default() };
        let p = |state, busy_ms| Some(Process { state, start: 5, busy_ms });
        assert_eq!(quiet_until(&l, |_| p('S', 0)), QUIET_MS);
        assert_eq!(quiet_until(&l, |_| p('D', 0)), SLOW_MS);
        assert_eq!(quiet_until(&l, |_| p('R', 0)), SLOW_MS);
        assert_eq!(quiet_until(&l, |ms| p('R', ms)), QUIET_MS);
        assert_eq!(quiet_until(&l, |_| None), SLOW_MS);
        assert_eq!(quiet_until(&Record { promise: 4000, ..l }, |_| p('S', 0)), 4000);
        assert_eq!(quiet_until(&Record { promise: 60_000, ..l }, |_| p('S', 0)), PROMISE_MOST_MS);
        assert_eq!(quiet_until(&l, |_| Some(Process { state: 'S', start: 6, busy_ms: 0 })), -1);
        // a count starts again
        let mut w = Watch::default();
        assert!(!(0..10_000).step_by(20).any(|ms| w.look(&Record { beat: (ms / 1000) as u32, ..l }, ms, || p('S', 0))));
        // the goggles stood still
        let mut w = Watch::default();
        assert!(!w.look(&l, 0, || p('S', 0)) && !w.look(&l, 100_000, || p('S', 0)));
    }

    #[test]
    fn a_process() {
        let stat = "77 (a) b) S 1 2 3 4 5 6 7 8 9 10 150 50 0 0 0 0 0 0 4711 99";
        assert_eq!(Process::parse(stat, 100), Some(Process { state: 'S', start: 4711, busy_ms: 2000 }));
        assert_eq!((Process::parse("77 (a", 100), Process::parse("77 (a) S 1", 100), Process::parse(stat, 0)), (None, None, None));
    }
}
