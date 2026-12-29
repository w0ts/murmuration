//! The card in the goggles: is there one, and does it open. DJI's system only opens exFAT.
//!
//! DJI's vold owns it. With the cable in it lends the card to the computer, and takes it back when the cable goes. When the computer has
//! ejected it, nobody has it: then vold can be asked for it. Nothing here ever mounts it: with two owners files break.

use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use home_ui::tg;

pub const CARD: &str = "/mnt/media_rw/sdcard0";
const MOUNTS: &str = "/proc/mounts";
/// Names the card while a computer uses it over USB
const LENT: &str = "/sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
/// The first part of the card, or all of it when it has none. The number is not always the same: 0 is the goggles' own storage
const NODES: [&str; 6] =
    ["/dev/block/mmcblk1p1", "/dev/block/mmcblk1", "/dev/block/mmcblk2p1", "/dev/block/mmcblk2", "/dev/block/mmcblk3p1", "/dev/block/mmcblk3"];
/// "CONFIGURED" while a computer is at the cable
const CABLE: &str = "/sys/class/android_usb/android0/state";
/// Nobody has it and vold does nothing with it for so long: nobody will get it. vold needs 0.1 s from the cable, or from a new card, to
/// lending it (seen in its log). Only checking the card takes longer, and that is a program of its own (`CHECKS`)
const LET_GO_MS: i64 = 3000;
const PROCESSES: &str = "/proc";
/// vold runs them, and may lend the card right after
const CHECKS: [&str; 2] = ["exfatfsck", "mkexfatfs"];
/// Between two looks for them while nobody waits for the card: there are hundreds of processes
const CHECKS_MS: i64 = 1000;
/// A cable pulled and put in again may be missed in a longer gap between two looks
const GAP_MS: i64 = 2000;
/// DJI's system may take that long to open a good one, from when it can begin. Measured in vold's log (29 GB card): 0.5 to
/// 0.6 s from asking to open, check included. A larger card or one with faults takes longer to check, and that counts for itself
const OPENS_MS: i64 = 8000;
/// A check that goes on for longer than that has got stuck
const CHECK_MS: i64 = 60_000;
/// "1" there: the card itself, or its adapter, forbids it
const DISKS: &str = "/sys/class/block";
const EXFAT: &str = "exFAT";
/// DJI's vold: a number, a command and a zero go in, "200 <number> ..." comes back
const VOLD: &str = "/dev/socket/vold";
const TAKE_BACK: &[u8] = b"7333 volume detach_pc\0";
/// The number in it
const OURS: &str = "7333";
/// Checking a big card takes time
const ANSWERS: Duration = Duration::from_secs(60);
const ANSWER_MAX: u64 = 65536;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Is {
    #[default]
    Looks,
    Ready,
    Missing,
    AtTheComputer,
    /// The cable is in, and the computer has ejected it
    LetGo,
    Shut,
}

/// Of one that is open. Only what the system says of it: nothing is written to find out
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Writes {
    #[default]
    Yes,
    Protected,
    /// It was opened for reading only, as after a fault on it
    Refused,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub is: Is,
    pub writes: Writes,
    /// Empty: not known
    format: &'static str,
}

impl State {
    #[cfg(test)]
    pub(crate) fn shut(format: &'static str) -> Self {
        Self { is: Is::Shut, format, ..Self::default() }
    }

    /// One that the goggles never open
    pub fn other_format(&self) -> Option<&'static str> {
        (self.is == Is::Shut && !self.format.is_empty() && self.format != EXFAT).then_some(self.format)
    }

    /// Why nothing can be recorded on an open card, or deleted from it
    pub fn cannot_write(&self) -> Option<&'static str> {
        match self.writes {
            _ if self.is != Is::Ready => None,
            Writes::Yes => None,
            Writes::Protected => Some("SD card write-protected"),
            Writes::Refused => Some("SD card write error"),
        }
    }

    pub fn brief(&self) -> &'static str {
        match self.is {
            Is::Looks => "Checking",
            Is::Ready => "Ready",
            Is::Missing => "No card",
            Is::AtTheComputer => "In use by computer",
            Is::LetGo => "Not in use",
            Is::Shut if self.other_format().is_some() => "exFAT needed",
            Is::Shut => "Error",
        }
    }

    pub fn why(&self) -> String {
        match (self.is, self.other_format()) {
            (_, Some(format)) => format!("SD card is {format}. exFAT required"),
            (Is::Looks, _) => "Checking SD card".into(),
            (Is::Ready, _) => "SD card ready".into(),
            (Is::Missing, _) => "No SD card".into(),
            (Is::AtTheComputer, _) => "SD card in use by computer".into(),
            (Is::LetGo, _) => "SD card ejected. Open Recordings to use".into(),
            (Is::Shut, _) if self.format == EXFAT => "SD card error. Reinsert the card".into(),
            (Is::Shut, _) => "SD card not supported. exFAT required".into(),
        }
    }

    pub fn help(&self) -> String {
        match (self.is, self.other_format()) {
            (_, Some(format)) => format!("SD card is {format}. Formatting erases all data"),
            (Is::AtTheComputer, _) => "SD card in use by computer. Eject on computer".into(),
            (Is::Shut, _) => "Reinsert or check on a computer".into(),
            _ => String::new(),
        }
    }
}

/// Asks the owner for a card that the computer has let go of, and waits for nothing. The card is there when `look` says so.
///
/// Only in `Is::LetGo`: vold empties `LENT`, checks the card and mounts it, as when the cable is pulled. From any other state of its own
/// it does nothing, and says "succeeded" all the same. Never its "volume mount": with the cable in that lends the card again
pub fn ask() -> io::Result<()> {
    if !cfg!(target_os = "android") {
        return fs::write(tg::path("/run/card_asked"), "1\n"); // the simulator has no vold
    }
    let vold = UnixStream::connect(VOLD)?;
    vold.set_write_timeout(Some(Duration::from_secs(1)))?;
    vold.set_read_timeout(Some(ANSWERS))?;
    (&vold).write_all(TAKE_BACK)?;
    // beside: the answer comes when the card was checked. Without a thread nobody hears it, and it is done all the same
    let hears = Builder::new().spawn(move || match answer(&vold) {
        Ok(said) => tg::log('I', &format!("vold, asked for the card: {said}")),
        Err(why) => tg::log('E', &format!("vold does not answer about the card: {why}")),
    });
    if let Err(why) = hears {
        tg::log('E', &format!("nobody listens to vold: {why}"));
    }
    Ok(())
}

/// vold tells everybody everything: only what carries our number is the answer. Texts end with a zero
fn answer(vold: impl Read) -> io::Result<String> {
    for text in BufReader::new(vold.take(ANSWER_MAX)).split(0) {
        let text = String::from_utf8_lossy(&text?).into_owned();
        let mut words = text.splitn(3, ' ');
        if let (Some(code), Some(OURS), Some(said)) = (words.next(), words.next(), words.next()) {
            return Ok(format!("{code} {said}"));
        }
    }
    Err(io::ErrorKind::UnexpectedEof.into())
}

/// Another card in the slot has a new node
type Id = (PathBuf, u64, i64);

/// What was seen since the cable is in, without a gap
#[derive(Clone, Debug)]
struct Watched {
    looked: i64,
    /// This card is neither lent nor mounted nor being checked since then. Another one may be lent right after it was put in
    free: Option<(Id, i64)>,
}

/// Reads the card's first sector beside: a bad card may take seconds for it
#[derive(Debug)]
pub struct Slot {
    mounts: PathBuf,
    lent: PathBuf,
    cable: PathBuf,
    disks: PathBuf,
    processes: PathBuf,
    nodes: [PathBuf; 6],
    /// Since then this card could have been opened: it is in, not left to nobody, and not being checked
    since: Option<i64>,
    /// It is being checked since then
    check: Option<i64>,
    looked: i64,
    watched: Option<Watched>,
    /// Somebody waits for the card
    pub is_awaited: bool,
    /// When it was last looked for `CHECKS`, and whether one ran
    checked: Option<(i64, bool)>,
    known: Option<(Id, &'static str)>,
    reads: Option<(Id, JoinHandle<&'static str>)>,
}

impl Default for Slot {
    fn default() -> Self {
        Self::new(tg::path)
    }
}

impl Slot {
    fn new(path: impl Fn(&str) -> PathBuf) -> Self {
        Self {
            mounts: path(MOUNTS),
            lent: path(LENT),
            cable: path(CABLE),
            disks: path(DISKS),
            processes: path(PROCESSES),
            nodes: NODES.map(&path),
            since: None,
            check: None,
            looked: 0,
            watched: None,
            is_awaited: false,
            checked: None,
            known: None,
            reads: None,
        }
    }

    fn node(&self) -> Option<Id> {
        self.nodes.iter().find_map(|p| fs::metadata(p).ok().map(|m| (p.clone(), m.ino(), m.ctime())))
    }

    /// One was at the cable at the last look
    pub fn has_computer(&self) -> bool {
        self.watched.is_some()
    }

    pub fn look(&mut self, now: i64) -> State {
        // nobody looked for so long: what began before that says nothing about now
        if now - self.looked > OPENS_MS {
            (self.since, self.check) = (None, None);
        }
        self.looked = now;
        let text = |path: &Path| fs::read(path).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
        let mounts = text(&self.mounts);
        // mounted twice: the later one is what is seen
        let options = mounts.lines().map(|line| line.split(' ').collect::<Vec<_>>()).rfind(|w| w.get(1) == Some(&CARD));
        let mounted = options.is_some();
        // None: it cannot be read, and that is not the same as empty
        let lent = fs::read_to_string(&self.lent).ok().map(|name| !name.trim().is_empty());
        self.watch(now, mounted, lent);
        let is = if mounted {
            Is::Ready
        } else if lent == Some(true) {
            Is::AtTheComputer
        } else if let Some(id) = self.node() {
            return self.shut(id, now);
        } else {
            Is::Missing
        };
        // a computer may give it another format
        (self.since, self.check, self.known) = (None, None, None);
        let writes = match options.and_then(|w| w.get(3).map(|o| o.split(',').any(|o| o == "ro"))) {
            Some(_) if self.is_protected() => Writes::Protected,
            Some(true) => Writes::Refused,
            _ => Writes::Yes,
        };
        State { is, writes, format: "" }
    }

    fn is_protected(&self) -> bool {
        let Some((node, ..)) = self.node() else { return false };
        let name = node.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        let disk = name.strip_suffix("p1").unwrap_or(name);
        fs::read(self.disks.join(disk).join("ro")).is_ok_and(|b| b.starts_with(b"1"))
    }

    fn watch(&mut self, now: i64, mounted: bool, lent: Option<bool>) {
        let cable = fs::read(&self.cable).is_ok_and(|b| b.starts_with(b"CONFIGURED"));
        let before = self.watched.take().filter(|w| now - w.looked <= GAP_MS).and_then(|w| w.free);
        let free = cable && !mounted && lent == Some(false) && !self.is_checked_now(now);
        let card = if free { self.node() } else { None };
        self.watched = cable.then(|| Watched {
            looked: now,
            free: card.map(|id| {
                let since = before.filter(|(was, _)| *was == id).map_or(now, |(_, since)| since);
                (id, since)
            }),
        });
    }

    /// `is_checked`, not asked anew each time while nobody waits for the card
    fn is_checked_now(&mut self, now: i64) -> bool {
        if let Some((_, was)) = self.checked.filter(|(at, _)| !self.is_awaited && (0..CHECKS_MS).contains(&(now - at))) {
            return was;
        }
        let is = self.is_checked();
        self.checked = Some((now, is));
        is
    }

    /// One of `CHECKS` runs, or nobody can tell
    fn is_checked(&self) -> bool {
        let Ok(processes) = fs::read_dir(&self.processes) else { return true };
        processes.flatten().filter(|p| p.file_name().as_encoded_bytes()[0].is_ascii_digit()).any(|p| {
            // it may have ended meanwhile
            fs::read_to_string(p.path().join("comm")).is_ok_and(|name| CHECKS.contains(&name.trim()))
        })
    }

    fn shut(&mut self, id: Id, now: i64) -> State {
        let Some(format) = self.format(id) else {
            // another card
            (self.since, self.check) = (None, None);
            return State::default();
        };
        let state = State { is: Is::Shut, format, ..State::default() };
        let free = self.watched.as_ref().and_then(|w| w.free.as_ref()).map(|(_, since)| *since);
        if let Some(free) = free.filter(|_| state.other_format().is_none()) {
            // when it is taken back, its time begins
            (self.since, self.check) = (None, None);
            return State { is: if now - free < LET_GO_MS { Is::Looks } else { Is::LetGo }, format, ..State::default() };
        }
        if state.other_format().is_some() {
            return state;
        }
        self.check = if self.is_checked_now(now) { self.check.or(Some(now)) } else { None };
        if self.check.is_some_and(|from| now - from < CHECK_MS) {
            self.since = Some(now);
        }
        let opens = now - *self.since.get_or_insert(now) < OPENS_MS;
        State { is: if opens { Is::Looks } else { Is::Shut }, format, ..State::default() }
    }

    /// `None`: not known yet
    fn format(&mut self, id: Id) -> Option<&'static str> {
        if self.reads.as_ref().is_some_and(|(_, thread)| thread.is_finished()) {
            // one that panicked has read nothing
            self.known = self.reads.take().map(|(of, thread)| (of, thread.join().unwrap_or_default()));
        }
        if let Some((_, format)) = self.known.as_ref().filter(|(of, _)| *of == id) {
            return Some(format);
        }
        if self.reads.is_none() {
            let node = id.0.clone();
            // no thread now: at the next look
            self.reads = Builder::new().spawn(move || format_of(&node)).ok().map(|thread| (id, thread));
        }
        None
    }
}

/// Whether a computer has it, as `look` tells it, for one who wants to know only that
pub fn is_at_the_computer() -> bool {
    lent_in(&tg::path(MOUNTS), &tg::path(LENT))
}

fn lent_in(mounts: &Path, lent: &Path) -> bool {
    let mounted = fs::read(mounts).is_ok_and(|b| String::from_utf8_lossy(&b).lines().any(|line| line.split(' ').nth(1) == Some(CARD)));
    !mounted && fs::read_to_string(lent).is_ok_and(|name| !name.trim().is_empty())
}

fn format_of(node: &Path) -> &'static str {
    const KNOWN: [(usize, &[u8], &str); 5] =
        [(3, b"EXFAT   ", EXFAT), (3, b"NTFS", "NTFS"), (82, b"FAT32   ", "FAT32"), (54, b"FAT16   ", "FAT16"), (54, b"FAT12   ", "FAT12")];
    let mut sector = [0; 512];
    if File::open(node).and_then(|mut f| f.read_exact(&mut sector)).is_err() {
        return "";
    }
    KNOWN.iter().find(|(at, mark, _)| sector[*at..].starts_with(mark)).map_or("", |k| k.2)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::testing::Folder;

    const PART: &str = "dev/block/mmcblk1p1";

    fn slot(d: &Folder) -> Slot {
        Slot::new(|p| d.path(&p[1..]))
    }

    fn sector(d: &Folder, node: &str, at: usize, mark: &str) {
        let mut b = [0; 1024];
        b[at..at + mark.len()].copy_from_slice(mark.as_bytes());
        d.put(node, b, 1);
    }

    /// The clock stands still while it is read
    fn look(s: &mut Slot, now: i64) -> State {
        for _ in 0..400 {
            s.look(now);
            if s.reads.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        s.look(now)
    }

    #[test]
    fn one_that_does_not_fit() {
        let d = Folder::new("slot-format");
        for (at, mark, name) in [(82, "FAT32   ", "FAT32"), (54, "FAT16   ", "FAT16"), (3, "NTFS    ", "NTFS")] {
            let mut s = slot(&d);
            sector(&d, PART, at, mark);
            let c = look(&mut s, 1000);
            assert_eq!((c.other_format(), c.brief(), c.why()), (Some(name), "exFAT needed", format!("SD card is {name}. exFAT required")));
            assert!(c.help().contains("erases all"));
            fs::remove_file(d.path(PART)).unwrap();
            assert_eq!((s.look(2000).is, s.since), (Is::Missing, None));
        }
    }

    #[test]
    fn one_that_does_not_open() {
        let d = Folder::new("slot-shut");
        d.put("proc/332/comm", "vold\n", 1);
        let mut s = slot(&d);
        sector(&d, PART, 3, "EXFAT   ");
        assert_eq!([10_000, 17_900, 18_000].map(|now| look(&mut s, now).is), [Is::Looks, Is::Looks, Is::Shut]);
        assert_eq!(s.look(18_000).why(), "SD card error. Reinsert the card");
        for text in ["nobody knows this", ""] {
            let mut s = slot(&d);
            d.put(PART, text.repeat(60), 1);
            assert_eq!((look(&mut s, 0).is, look(&mut s, OPENS_MS).why()), (Is::Looks, "SD card not supported. exFAT required".into()));
        }
    }

    const LENT_TO: &str = "/dev/block/vold/sdcard0\n";

    #[test]
    fn a_card_at_the_computer_is_told_without_the_rest() {
        let d = Folder::new("slot-lent");
        let is = || lent_in(&d.path(&MOUNTS[1..]), &d.path(&LENT[1..]));
        assert!(!is());
        d.put(&LENT[1..], "\n", 1);
        assert!(!is());
        d.put(&LENT[1..], LENT_TO, 1);
        assert!(is());
        // as `look`: one that is open here is here
        d.put(&MOUNTS[1..], format!("/dev/block/vold/sdcard0 {CARD} exfat rw 0 0\n"), 1);
        assert!(!is());
    }

    /// The cable is in
    fn at_the_cable(d: &Folder, lent: &str) -> Slot {
        sector(d, "dev/block/mmcblk2p1", 3, "EXFAT   ");
        d.put(&LENT[1..], lent, 1);
        d.put(&CABLE[1..], "CONFIGURED\n", 1);
        d.put("proc/332/comm", "vold\n", 1);
        slot(d)
    }

    /// Looks every second, and tells what it is at the end
    fn watch(s: &mut Slot, from: i64, to: i64) -> Is {
        (from..=to).step_by(1000).map(|now| look(s, now).is).last().unwrap()
    }

    #[test]
    fn the_computer_has_let_go() {
        let d = Folder::new("slot-let-go");
        let mut s = at_the_cable(&d, LENT_TO);
        assert_eq!(look(&mut s, 1000).is, Is::AtTheComputer);
        d.put(&LENT[1..], "\n", 1);
        assert_eq!((watch(&mut s, 2000, 4000), look(&mut s, 5000).is), (Is::Looks, Is::LetGo));
        // once more at the computer, and it begins anew
        d.put(&LENT[1..], LENT_TO, 1);
        assert_eq!(look(&mut s, 6000).is, Is::AtTheComputer);
        d.put(&LENT[1..], "\n", 1);
        assert_eq!(look(&mut s, 7000).is, Is::Looks);
        d.put("proc/mounts", format!("x {CARD} exfat rw 0 0\n"), 1);
        assert_eq!(s.look(8000).is, Is::Ready);
    }

    #[test]
    fn a_cable_put_in_again_begins_anew() {
        let d = Folder::new("slot-again");
        let mut s = at_the_cable(&d, LENT_TO);
        look(&mut s, 0);
        d.put(&LENT[1..], "\n", 1);
        assert_eq!(watch(&mut s, 1000, 4000), Is::LetGo);
        d.put(&CABLE[1..], "DISCONNECTED\n", 1);
        assert_ne!(look(&mut s, 5000).is, Is::LetGo);
        d.put(&CABLE[1..], "CONFIGURED\n", 1);
        assert_eq!((watch(&mut s, 6000, 8000), look(&mut s, 9000).is), (Is::Looks, Is::LetGo));
        // nobody looked for a while
        assert_eq!(look(&mut s, 11_001).is, Is::Looks);
    }

    /// The cable was pulled and put in again: vold still checks the card, and lends it right after
    #[test]
    fn one_that_is_being_checked_is_not_let_go() {
        for check in CHECKS {
            let d = Folder::new("slot-checked");
            let mut s = at_the_cable(&d, "\n");
            d.put("proc/11757/comm", format!("{check}\n"), 1);
            assert_ne!(watch(&mut s, 0, 20_000), Is::LetGo);
            fs::remove_dir_all(d.path("proc/11757")).unwrap();
            assert_eq!((watch(&mut s, 21_000, 23_000), look(&mut s, 24_000).is), (Is::Looks, Is::LetGo));
        }
        let d = Folder::new("slot-no-processes");
        let mut s = at_the_cable(&d, "\n");
        fs::remove_dir_all(d.path("proc")).unwrap();
        assert_ne!(watch(&mut s, 0, 20_000), Is::LetGo);
    }

    /// vold gets it back long after the computer let go of it: checks it, then mounts it. That is no error, with the cable and without
    #[test]
    fn one_that_is_taken_back_is_no_error() {
        for cable in ["CONFIGURED\n", "DISCONNECTED\n"] {
            let d = Folder::new("slot-taken-back");
            let mut s = at_the_cable(&d, "\n");
            s.is_awaited = true;
            assert_eq!(watch(&mut s, 0, 60_000), Is::LetGo);
            d.put(&CABLE[1..], cable, 1);
            d.put("proc/11757/comm", "exfatfsck\n", 1);
            for now in (60_200..100_000).step_by(1000) {
                assert_eq!(look(&mut s, now).is, Is::Looks, "{cable} {now}");
            }
            // checked, and not mounted yet
            fs::remove_dir_all(d.path("proc/11757")).unwrap();
            assert_eq!(look(&mut s, 100_000).is, Is::Looks, "{cable}");
            d.put("proc/mounts", format!("x {CARD} exfat rw 0 0\n"), 1);
            assert_eq!(look(&mut s, 100_200).is, Is::Ready);
        }
    }

    /// Home was closed in the middle of it, and is opened when the card is taken back once more
    #[test]
    fn a_time_from_before_a_gap_does_not_count() {
        let d = Folder::new("slot-gap");
        let mut s = at_the_cable(&d, "\n");
        d.put(&CABLE[1..], "DISCONNECTED\n", 1);
        assert_eq!(look(&mut s, 1000).is, Is::Looks);
        assert_eq!([100_000, 107_900, 108_000].map(|now| look(&mut s, now).is), [Is::Looks, Is::Looks, Is::Shut]);
        d.put("proc/11757/comm", "exfatfsck\n", 1);
        assert_eq!(look(&mut s, 109_000).is, Is::Looks);
        assert_eq!(watch(&mut s, 200_000, 259_000), Is::Looks);
    }

    /// Another format is told at once, and nobody looks through the processes for it
    #[test]
    fn one_that_does_not_fit_needs_no_processes() {
        let d = Folder::new("slot-no-need");
        let mut s = slot(&d);
        sector(&d, PART, 82, "FAT32   ");
        assert_eq!((look(&mut s, 1000).is, look(&mut s, 20_000).is, s.checked), (Is::Shut, Is::Shut, None));
    }

    #[test]
    fn one_that_stays_shut_after_that_is_an_error() {
        let d = Folder::new("slot-stays-shut");
        let mut s = at_the_cable(&d, "\n");
        assert_eq!(watch(&mut s, 0, 60_000), Is::LetGo);
        d.put(&CABLE[1..], "DISCONNECTED\n", 1);
        assert_eq!([60_200, 68_100, 68_200].map(|now| look(&mut s, now).is), [Is::Looks, Is::Looks, Is::Shut]);
        // a check that never ends
        d.put("proc/11757/comm", "exfatfsck\n", 1);
        assert_eq!(watch(&mut s, 70_000, 136_000), Is::Looks);
        assert_eq!(watch(&mut s, 137_000, 139_000), Is::Shut);
        // another card in its place begins anew
        fs::remove_dir_all(d.path("proc/11757")).unwrap();
        sector(&d, "other", 3, "EXFAT   ");
        fs::rename(d.path("other"), d.path("dev/block/mmcblk2p1")).unwrap();
        assert_eq!([140_000, 147_900, 148_000].map(|now| look(&mut s, now).is), [Is::Looks, Is::Looks, Is::Shut]);
    }

    /// The cable is in, and a card is put into the empty slot, or in place of another: vold is about to lend it
    #[test]
    fn a_card_put_in_begins_anew() {
        let d = Folder::new("slot-put-in");
        let mut s = at_the_cable(&d, "\n");
        let node = d.path("dev/block/mmcblk2p1");
        fs::rename(&node, d.path("away")).unwrap();
        assert_eq!(watch(&mut s, 0, 20_000), Is::Missing);
        fs::rename(d.path("away"), &node).unwrap();
        assert_eq!((watch(&mut s, 21_000, 23_000), look(&mut s, 24_000).is), (Is::Looks, Is::LetGo));
        sector(&d, "other", 3, "EXFAT   ");
        fs::rename(d.path("other"), &node).unwrap();
        assert_eq!((watch(&mut s, 25_000, 27_000), look(&mut s, 28_000).is), (Is::Looks, Is::LetGo));
    }

    /// Nobody waits: the processes are looked through once a second. Somebody waits: with every look
    #[test]
    fn processes_are_looked_through_no_more_than_needed() {
        let d = Folder::new("slot-seldom");
        let mut s = at_the_cable(&d, "\n");
        s.look(1000);
        d.put("proc/9/comm", "exfatfsck\n", 1);
        s.look(1900);
        assert_eq!(s.checked, Some((1000, false)));
        s.is_awaited = true;
        s.look(1950);
        assert_eq!(s.checked, Some((1950, true)));
        s.is_awaited = false;
        s.look(2950);
        assert_eq!(s.checked, Some((2950, true)));
    }

    #[test]
    fn what_cannot_be_read_is_not_let_go() {
        let d = Folder::new("slot-unread");
        let mut s = at_the_cable(&d, LENT_TO);
        look(&mut s, 0);
        fs::remove_file(d.path(&LENT[1..])).unwrap();
        assert_ne!(watch(&mut s, 1000, 90_000), Is::LetGo);
    }

    #[test]
    fn only_our_answer_counts() {
        let said = |b: &[u8]| answer(b).ok();
        assert_eq!(said(b"651 sdcard0 0\x00651 sdcard0 2\x00200 7333 Command succeeded\0"), Some("200 Command succeeded".into()));
        assert_eq!(said(b"200 0 Command succeeded\0"), None);
        assert_eq!(said(b""), None);
    }

    #[test]
    fn one_that_cannot_be_written_to() {
        let d = Folder::new("slot-read-only");
        let mut s = slot(&d);
        let mut with = |options: &str, ro: &str| {
            d.put("proc/mounts", format!("x {CARD} exfat {options} 0 0\n"), 1);
            d.put("sys/class/block/mmcblk1/ro", ro, 1);
            s.look(0).cannot_write()
        };
        sector(&d, PART, 3, "EXFAT   ");
        assert_eq!([with("rw,noatime,errors=remount-ro", "0\n"), with("rw", "")], [None; 2]);
        assert_eq!([with("ro,noatime", "0\n"), with("noatime,ro", "1\n")], [Some("SD card write error"), Some("SD card write-protected")]);
        d.put("proc/mounts", format!("x {CARD} exfat ro 0 0\nx {CARD} exfat rw 0 0\n"), 1);
        d.put("sys/class/block/mmcblk1/ro", "0", 1);
        assert_eq!(s.look(0).cannot_write(), None);
        fs::remove_file(d.path("proc/mounts")).unwrap();
        assert_eq!(s.look(1).cannot_write(), None);
    }

    #[test]
    fn open_or_at_the_computer() {
        let d = Folder::new("slot-lent");
        let mut s = slot(&d);
        sector(&d, "dev/block/mmcblk1", 82, "FAT32   "); // without parts
        assert_eq!(look(&mut s, 0).is, Is::Shut);
        d.put(&LENT[1..], "/dev/block/mmcblk1\n", 1);
        assert_eq!((s.look(1).is, s.known.is_none()), (Is::AtTheComputer, true));
        d.put(&LENT[1..], "\n", 1);
        assert_eq!(look(&mut s, 2).is, Is::Shut);
        d.put("proc/mounts", format!("tmpfs /tmp tmpfs rw 0 0\n/dev/block/vold/public:179,1 {CARD} exfat rw 0 0\n"), 1);
        assert_eq!(s.look(3).is, Is::Ready);
        d.put("proc/mounts", format!("x {CARD}2 exfat rw 0 0\n"), 1);
        assert_ne!(s.look(4).is, Is::Ready);
    }
}
