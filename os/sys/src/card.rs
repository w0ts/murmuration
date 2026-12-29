//! The card in the goggles: is there one, and does it open. DJI's system only opens exFAT.
//!
//! DJI's vold owns it. With the cable in it lends the card to the computer, and takes it back when the cable goes. When the computer has
//! ejected it, nobody has it: then vold can be asked for it. Nothing here ever mounts it: with two owners files break.
//!
//! Home and the services both look here, so that both say the same.

use std::fs::{self, File};
use std::io::Read;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::thread::{Builder, JoinHandle};

pub const CARD: &str = "/mnt/media_rw/sdcard0";
pub const MOUNTS: &str = "/proc/mounts";
/// Names the card while a computer uses it over USB
const LENT: &str = "/sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
/// The first part of the card, or all of it when it has none. The number is not always the same: 0 is the goggles' own storage
const NODES: [&str; 6] = [
    "/dev/block/mmcblk1p1",
    "/dev/block/mmcblk1",
    "/dev/block/mmcblk2p1",
    "/dev/block/mmcblk2",
    "/dev/block/mmcblk3p1",
    "/dev/block/mmcblk3",
];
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
/// DJI's vold listens there
pub const VOLD: &str = "/dev/socket/vold";
/// DJI's system may take that long to open a good one, from when it can begin. Measured in vold's log (29 GB card): 0.5 to
/// 0.6 s from asking to open, check included. A larger card or one with faults takes longer to check, and that counts for itself
const OPENS_MS: i64 = 8000;
/// A check that goes on for longer than that has got stuck
const CHECK_MS: i64 = 60_000;
/// "1" there: the card itself, or its adapter, forbids it
const DISKS: &str = "/sys/class/block";
const EXFAT: &str = "exFAT";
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
    /// One that does not open, for tests
    pub fn shut(format: &'static str) -> Self {
        Self {
            is: Is::Shut,
            format,
            ..Self::default()
        }
    }

    /// One that the goggles never open
    pub fn other_format(&self) -> Option<&'static str> {
        (self.is == Is::Shut && !self.format.is_empty() && self.format != EXFAT)
            .then_some(self.format)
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

    /// Home's one line
    pub fn why(&self) -> String {
        match self.to_do() {
            "" => self.said(),
            _ if matches!(self.is, Is::Missing | Is::AtTheComputer) => self.said(),
            to_do => format!("{}. {to_do}", self.said()),
        }
    }

    /// What is wrong
    pub fn said(&self) -> String {
        match (self.is, self.other_format()) {
            (_, Some(format)) => format!("SD card is {format}"),
            (Is::Looks, _) => "Checking SD card".into(),
            (Is::Ready, _) => "SD card ready".into(),
            (Is::Missing, _) => "No SD card".into(),
            (Is::AtTheComputer, _) => "SD card in use by computer".into(),
            (Is::LetGo, _) => "SD card ejected".into(),
            (Is::Shut, _) if self.format == EXFAT => "SD card error".into(),
            (Is::Shut, _) => "SD card not supported".into(),
        }
    }

    /// What the user can do about it
    pub fn to_do(&self) -> &'static str {
        match self.is {
            Is::Looks | Is::Ready => "",
            Is::Missing => "Insert a card",
            Is::AtTheComputer => "Eject on computer",
            Is::LetGo => "Open Recordings to use",
            Is::Shut if self.format == EXFAT => "Reinsert the card",
            Is::Shut => "exFAT required",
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

/// It is about to come: what is said, and what the user can do
pub const MOUNTS_NOW: (&str, &str) = ("Mounting SD card", "Please wait");
/// Its owner was asked for it, and it did not come
pub const STAYS_AWAY: (&str, &str) = ("SD card not available", "Unplug USB");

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

impl Slot {
    /// `path`: where one of the system's files is. Elsewhere than it says only in tests
    pub fn new(path: impl Fn(&str) -> PathBuf) -> Self {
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
        self.nodes.iter().find_map(|p| {
            fs::metadata(p)
                .ok()
                .map(|m| (p.clone(), m.ino(), m.ctime()))
        })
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
        let text = |path: &Path| {
            fs::read(path)
                .map(|b| String::from_utf8_lossy(&b).into_owned())
                .unwrap_or_default()
        };
        let mounts = text(&self.mounts);
        // mounted twice: the later one is what is seen
        let options = mounts
            .lines()
            .map(|line| line.split(' ').collect::<Vec<_>>())
            .rfind(|w| w.get(1) == Some(&CARD));
        let mounted = options.is_some();
        // None: it cannot be read, and that is not the same as empty
        let lent = fs::read_to_string(&self.lent)
            .ok()
            .map(|name| !name.trim().is_empty());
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
        State {
            is,
            writes,
            format: "",
        }
    }

    fn is_protected(&self) -> bool {
        let Some((node, ..)) = self.node() else {
            return false;
        };
        let name = node
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        let disk = name.strip_suffix("p1").unwrap_or(name);
        fs::read(self.disks.join(disk).join("ro")).is_ok_and(|b| b.starts_with(b"1"))
    }

    fn watch(&mut self, now: i64, mounted: bool, lent: Option<bool>) {
        let cable = fs::read(&self.cable).is_ok_and(|b| b.starts_with(b"CONFIGURED"));
        let before = self
            .watched
            .take()
            .filter(|w| now - w.looked <= GAP_MS)
            .and_then(|w| w.free);
        let free = cable && !mounted && lent == Some(false) && !self.is_checked_now(now);
        let card = if free { self.node() } else { None };
        self.watched = cable.then(|| Watched {
            looked: now,
            free: card.map(|id| {
                let since = before
                    .filter(|(was, _)| *was == id)
                    .map_or(now, |(_, since)| since);
                (id, since)
            }),
        });
    }

    /// `is_checked`, not asked anew each time while nobody waits for the card
    fn is_checked_now(&mut self, now: i64) -> bool {
        if let Some((_, was)) = self
            .checked
            .filter(|(at, _)| !self.is_awaited && (0..CHECKS_MS).contains(&(now - at)))
        {
            return was;
        }
        let is = self.is_checked();
        self.checked = Some((now, is));
        is
    }

    /// One of `CHECKS` runs, or nobody can tell
    fn is_checked(&self) -> bool {
        let Ok(processes) = fs::read_dir(&self.processes) else {
            return true;
        };
        processes
            .flatten()
            .filter(|p| {
                p.file_name()
                    .as_encoded_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_digit)
            })
            .any(|p| {
                // it may have ended meanwhile
                fs::read_to_string(p.path().join("comm"))
                    .is_ok_and(|name| CHECKS.contains(&name.trim()))
            })
    }

    fn shut(&mut self, id: Id, now: i64) -> State {
        let Some(format) = self.format(id) else {
            // another card
            (self.since, self.check) = (None, None);
            return State::default();
        };
        let state = State {
            is: Is::Shut,
            format,
            ..State::default()
        };
        let free = self
            .watched
            .as_ref()
            .and_then(|w| w.free.as_ref())
            .map(|(_, since)| *since);
        if let Some(free) = free.filter(|_| state.other_format().is_none()) {
            // when it is taken back, its time begins
            (self.since, self.check) = (None, None);
            return State {
                is: if now - free < LET_GO_MS {
                    Is::Looks
                } else {
                    Is::LetGo
                },
                format,
                ..State::default()
            };
        }
        if state.other_format().is_some() {
            return state;
        }
        self.check = if self.is_checked_now(now) {
            self.check.or(Some(now))
        } else {
            None
        };
        if self.check.is_some_and(|from| now - from < CHECK_MS) {
            self.since = Some(now);
        }
        let opens = now - *self.since.get_or_insert(now) < OPENS_MS;
        State {
            is: if opens { Is::Looks } else { Is::Shut },
            format,
            ..State::default()
        }
    }

    /// `None`: not known yet
    fn format(&mut self, id: Id) -> Option<&'static str> {
        if self
            .reads
            .as_ref()
            .is_some_and(|(_, thread)| thread.is_finished())
        {
            // one that panicked has read nothing
            self.known = self
                .reads
                .take()
                .map(|(of, thread)| (of, thread.join().unwrap_or_default()));
        }
        if let Some((_, format)) = self.known.as_ref().filter(|(of, _)| *of == id) {
            return Some(format);
        }
        if self.reads.is_none() {
            let node = id.0.clone();
            // no thread now: at the next look
            self.reads = Builder::new()
                .spawn(move || format_of(&node))
                .ok()
                .map(|thread| (id, thread));
        }
        None
    }
}

/// Whether a computer has it, as `look` tells it, for one who wants to know only that
pub fn is_lent(path: impl Fn(&str) -> PathBuf) -> bool {
    let (mounts, lent) = (path(MOUNTS), path(LENT));
    let mounted = fs::read(mounts).is_ok_and(|b| {
        String::from_utf8_lossy(&b)
            .lines()
            .any(|line| line.split(' ').nth(1) == Some(CARD))
    });
    !mounted && fs::read_to_string(lent).is_ok_and(|name| !name.trim().is_empty())
}

fn format_of(node: &Path) -> &'static str {
    const KNOWN: [(usize, &[u8], &str); 5] = [
        (3, b"EXFAT   ", EXFAT),
        (3, b"NTFS", "NTFS"),
        (82, b"FAT32   ", "FAT32"),
        (54, b"FAT16   ", "FAT16"),
        (54, b"FAT12   ", "FAT12"),
    ];
    let mut sector = [0; 512];
    if File::open(node)
        .and_then(|mut f| f.read_exact(&mut sector))
        .is_err()
    {
        return "";
    }
    KNOWN
        .iter()
        .find(|(at, mark, _)| sector.get(*at..).is_some_and(|rest| rest.starts_with(mark)))
        .map_or("", |k| k.2)
}

#[cfg(test)]
#[path = "card_tests.rs"]
mod tests;
