//! Everything that a round looks at, from files that others write. The same files as Home's (`mods/home/radio/radio.c`).

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rustix::fs::{flock, FlockOperation};
use rustix::io::Errno;
use rustix::time::{clock_gettime, ClockId};

use super::between;
use super::decide::{Kind, Look, Note, Noted, Receiver, Seen, Service, Word};

/// Longest text of ours. A note is a boot id.
const MOST: u64 = 1024;
/// For `getprop`, which answers at once or hangs.
const PATIENCE: Duration = Duration::from_millis(500);
const SERVICE: &str = "init.svc.dji_sdrs_agent";

pub struct Known {
    pub name: &'static str,
    /// As Home asks for it.
    pub source: &'static str,
    /// Its note, its wish and "flying".
    pub folder: &'static str,
    pub locks: &'static str,
    pub lock: &'static str,
    /// Of its way back, where that is another one.
    pub back_lock: Option<&'static str>,
    pub kind: Kind,
    pub program: &'static str,
    pub words: &'static [&'static str],
    /// A file among its package's assets, after the words.
    pub asset: Option<&'static str>,
}

const PLAIN: Kind = Kind {
    service_on_top: false,
    heeds_armed: false,
};

pub const RECEIVERS: [Known; 4] = [
    Known {
        name: "HDZero",
        source: "open_ofdm",
        folder: "run/open_ofdm",
        locks: "run/open_ofdm",
        lock: "view.lock",
        back_lock: Some("stock.lock"),
        kind: PLAIN,
        program: "open_ofdm/bin/open_ofdm_view",
        words: &["stock"],
        asset: None,
    },
    Known {
        name: "Analog",
        source: "analog",
        // in the memory (forks/analog/now_dir.h); in data/analog are only links, and its lock
        folder: "run/analog",
        locks: "data/analog",
        lock: "service.lock",
        back_lock: None,
        kind: PLAIN,
        program: "analog/bin/analog_view",
        // without a wish it finds the note and gives the radio back
        words: &["serve"],
        asset: Some("analog/assets/radio_hook.bin"),
    },
    Known {
        name: "fpvOS",
        source: "fpvos",
        folder: "run/fpvos",
        locks: "run/fpvos",
        lock: "view.lock",
        back_lock: None,
        // its own way back refuses then, too
        kind: Kind {
            service_on_top: false,
            heeds_armed: true,
        },
        program: "fpvos/bin/fpvos_view",
        words: &["stock"],
        asset: None,
    },
    Known {
        name: "Raven",
        source: "raven",
        folder: "run/twotoz_analog",
        locks: "run/twotoz_analog",
        lock: "view.lock",
        back_lock: None,
        kind: Kind {
            service_on_top: true,
            heeds_armed: true,
        },
        program: "twotoz_analog/bin/analog_view",
        words: &["recover"],
        asset: None,
    },
];
pub const N: usize = RECEIVERS.len();

pub struct Places {
    /// `/` on the goggles.
    pub root: PathBuf,
    pub data: PathBuf,
}

impl Places {
    pub fn new(root: &Path) -> Self {
        Places {
            root: root.into(),
            data: root.join("data/tinkerglass"),
        }
    }

    pub fn of(&self, r: &Known, file: &str) -> PathBuf {
        self.data.join(r.folder).join(file)
    }

    pub fn lock_of(&self, r: &Known, file: &str) -> PathBuf {
        self.data.join(r.locks).join(file)
    }

    pub fn boot(&self) -> io::Result<String> {
        let text = read(&self.root.join("proc/sys/kernel/random/boot_id"))?;
        let id = text.trim();
        if id.is_empty() {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(id.into())
    }

    pub fn receivers(&self, boot: &str) -> [Receiver; N] {
        std::array::from_fn(|i| self.receiver(&RECEIVERS[i], boot))
    }

    pub fn any_note(&self, boot: &str) -> bool {
        let of = |r| note(&self.of(r, "radio"), boot).0;
        RECEIVERS.iter().any(|r| of(r) != Noted::No)
    }

    fn receiver(&self, r: &Known, boot: &str) -> Receiver {
        let (note, word) = note(&self.of(r, "radio"), boot);
        // its lock is taken for a moment to look at it, so only when there is a reason. Whoever has the radio has a note
        let held = if note == Noted::No {
            Seen::No
        } else {
            let back = r.back_lock.map_or(Seen::No, |l| held(&self.lock_of(r, l)));
            either(held(&self.lock_of(r, r.lock)), back)
        };
        Receiver {
            kind: r.kind,
            held,
            note,
            word,
        }
    }

    /// The rest of a round. Only with a note of this start of the goggles.
    pub fn look(&self, boot: &str, receivers: [Receiver; N], at_work: bool) -> Look<N> {
        let known = |r: &Known| {
            // one without a note may be about to take the radio
            let lock = held(&self.lock_of(r, r.lock));
            r.back_lock
                .map_or(lock, |l| either(lock, held(&self.lock_of(r, l))))
        };
        let receivers = std::array::from_fn(|i| Receiver {
            held: either(
                receivers[i].held,
                if receivers[i].note == Noted::No {
                    known(&RECEIVERS[i])
                } else {
                    Seen::No
                },
            ),
            ..receivers[i]
        });
        let rests = either(
            held(&self.data.join("run/radio/rest.lock")),
            is_of(&self.data.join("run/radio/rest.on"), boot),
        );
        // tgd's lock (tgd_lock_vendor): it ends all programs of ours. With TG_FLAT it is on the other folder
        let installs = either(held(&self.root.join("vendor")), held(&self.data));
        let armed = RECEIVERS.iter().map(|r| there(&self.of(r, "flying")));
        Look {
            now: now(),
            receivers,
            service: self.service(),
            linked: self.linked(boot),
            armed: armed.fold(there(&self.data.join("run/radio/flying")), either),
            waits: either(rests, installs),
            asked: self.asked(boot),
            kept: self.kept(boot),
            named: between::is_named(self, boot),
            at_work,
        }
    }

    /// Exactly the two words. "stopping", "restarting" and nothing at all say that nobody can tell.
    fn service(&self) -> Service {
        match self.property(SERVICE).as_deref().map(str::trim) {
            Ok("running") => Service::Running,
            Ok("stopped") => Service::Stopped,
            _ => Service::CannotTell,
        }
    }

    fn property(&self, name: &str) -> io::Result<String> {
        let mut command = Command::new(self.root.join("system/bin/getprop"));
        let mut child = command
            .arg(name)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let end = Instant::now() + PATIENCE;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= end {
                child.kill()?;
                child.wait()?;
                return Err(ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(5));
        };
        let mut text = String::new();
        match child.stdout.take() {
            Some(out) if status.success() => out.take(MOST).read_to_string(&mut text)?,
            _ => return Err(ErrorKind::Other.into()),
        };
        Ok(text)
    }

    /// Only what a program that lives says (`mods/home/preload/dji_say.h`). How old the word is does not matter here: an old
    /// "linked" still holds the guard back, and "not known" never did, or a hung screen would keep the radio from DJI for good.
    fn linked(&self, boot: &str) -> bool {
        let said = read(&self.data.join("run/radio/dji")).unwrap_or_default();
        let pid = field(&said, "pid")
            .and_then(|p| p.parse::<u32>().ok())
            .filter(|p| *p > 0);
        field(&said, "boot") == Some(boot)
            && field(&said, "linked") == Some("1")
            && pid.is_some_and(|p| {
                self.root
                    .join(format!("proc/{p}"))
                    .try_exists()
                    .unwrap_or(true)
            })
    }

    fn asked(&self, boot: &str) -> Option<u64> {
        let said = read(&self.data.join("run/radio/want")).ok()?;
        let source = field(&said, "source")?;
        let waits = field(&said, "boot") == Some(boot)
            && field(&said, "up") == Some("0")
            && RECEIVERS.iter().any(|r| r.source == source);
        waits.then(|| field(&said, "seq")?.parse().ok()).flatten()
    }

    /// The receiver that Home still wants. After a crash its part in DJI's interface keeps the radio for Home's next request
    /// (`radio_give_back` in `mods/home/radio/radio_obey.h`, the same conditions).
    fn kept(&self, boot: &str) -> Option<usize> {
        let said = read(&self.data.join("run/radio/want")).ok()?;
        let seq = field(&said, "seq")?;
        if field(&said, "boot") != Some(boot) || field(&said, "channel")? == "probe" {
            return None;
        }
        let why = read(&self.data.join("run/radio/why")).unwrap_or_default();
        if field(&why, "seq") == Some(seq) {
            return None;
        }
        let source = field(&said, "source")?;
        RECEIVERS.iter().position(|r| r.source == source)
    }
}

/// `CLOCK_MONOTONIC`: the goggles' other clock jumps when they learn the time.
fn now() -> Duration {
    let t = clock_gettime(ClockId::Monotonic);
    Duration::new(t.tv_sec.unsigned_abs(), t.tv_nsec.unsigned_abs() as u32)
}

pub fn field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut all = text.lines().filter_map(|l| l.split_once('='));
    all.find(|(k, _)| *k == key).map(|(_, v)| v)
}

fn either(a: Seen, b: Seen) -> Seen {
    match (a, b) {
        (Seen::Yes, _) | (_, Seen::Yes) => Seen::Yes,
        (Seen::No, Seen::No) => Seen::No,
        _ => Seen::CannotTell,
    }
}

pub fn read(path: &Path) -> io::Result<String> {
    let mut text = String::new();
    File::open(path)?.take(MOST).read_to_string(&mut text)?;
    Ok(text)
}

fn there(path: &Path) -> Seen {
    match path.try_exists() {
        Ok(true) => Seen::Yes,
        Ok(false) => Seen::No,
        Err(_) => Seen::CannotTell,
    }
}

fn is_of(path: &Path, boot: &str) -> Seen {
    match read(path) {
        Ok(text) if text.contains(boot) => Seen::Yes,
        Ok(_) => Seen::No,
        Err(e) if e.kind() == ErrorKind::NotFound => Seen::No,
        Err(_) => Seen::CannotTell,
    }
}

pub fn note(path: &Path, boot: &str) -> (Noted, Word) {
    let look = || -> io::Result<(Noted, Word)> {
        let mut file = File::open(path)?;
        let mut text = String::new();
        (&mut file).take(MOST).read_to_string(&mut text)?;
        let m = file.metadata()?;
        let at = i128::from(m.mtime()) * 1_000_000_000 + i128::from(m.mtime_nsec());
        // one that is being written is empty for a moment
        Ok(match between::word(&text, boot) {
            _ if text.trim().is_empty() => (Noted::CannotTell, Word::Ours),
            Some(word) => (Noted::Yes(Note { inode: m.ino(), at }), word),
            None => (Noted::No, Word::Ours),
        })
    };
    match look() {
        Ok(noted) => noted,
        Err(e) if e.kind() == ErrorKind::NotFound => (Noted::No, Word::Ours),
        Err(_) => (Noted::CannotTell, Word::Ours),
    }
}

/// The kernel lets go of a lock only when the last program that holds it is gone. One that hangs still holds it.
pub fn held(path: &Path) -> Seen {
    let file = match File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Seen::No,
        Err(_) => return Seen::CannotTell,
    };
    match flock(&file, FlockOperation::NonBlockingLockShared) {
        Ok(()) => Seen::No,
        Err(Errno::WOULDBLOCK) => Seen::Yes,
        Err(_) => Seen::CannotTell,
    }
}

/// Removes the note `was`, unless somebody has the receiver's lock or wrote another one meanwhile.
pub fn remove_note(places: &Places, r: &Known, was: Note, boot: &str) -> io::Result<bool> {
    let mut locks = vec![];
    for name in [Some(r.lock), r.back_lock].into_iter().flatten() {
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(places.lock_of(r, name))?;
        if flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
            return Ok(false);
        }
        locks.push(lock);
    }
    let path = places.of(r, "radio");
    if note(&path, boot).0 != Noted::Yes(was) {
        return Ok(false);
    }
    fs::remove_file(path)?;
    Ok(true)
}
