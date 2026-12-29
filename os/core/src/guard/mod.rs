//! Gives DJI's radio back when a receiver is dead and nobody else does it: `tinkerglass_core guard [root]`, a process of its own
//! that the core starts. It never loads, never starts a picture and never ends a program. The design, and why each sign is
//! sure: `DESIGN.md` of the receiver guard.

mod act;
mod between;
mod decide;
mod keep;
mod look;
mod once;
#[cfg(test)]
mod tests;

use std::ffi::OsString;
use std::path::Path;
use std::process::{Child, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use std::{fs, io, thread};

use rustix::fs::{flock, FlockOperation};
use rustix::process::getppid;

use act::Book;
use between::Claim;
use decide::{Act, Case, Memory, Noted, Seen, Word};
use look::{Places, N, RECEIVERS};

pub use keep::Keeper;

const GUARD: &str = "guard";
const ONCE: &str = "guard-once";
/// In `run/`: DJI's radio could not be given back, until the goggles are switched off.
const LOST: &str = "run/radio/lost";
const ROUND: Duration = Duration::from_secs(1);

/// `None`: these are not our words.
pub fn run(args: &[OsString]) -> Option<ExitCode> {
    let (first, rest) = args.split_first()?;
    let error = if first == act::WAY_BACK {
        Some(act::way_back(rest))
    } else if first == GUARD {
        let root = rest.first().map_or(Path::new("/"), |r| Path::new(r));
        guard(root).err()
    } else if first == ONCE {
        let root = rest.first().map_or(Path::new("/"), |r| Path::new(r));
        once::once(root).err()
    } else {
        return None;
    };
    Some(error.map_or(ExitCode::SUCCESS, |e| {
        eprintln!("guard: {e}");
        ExitCode::FAILURE
    }))
}

fn guard(root: &Path) -> io::Result<()> {
    let core = getppid();
    let end = end_word()?;
    let places = Places::new(root);
    let lock = lock_file(&places)?;
    alone(&lock, 3)?;
    let boot = places.boot()?;
    let mut round = Round::new(places, boot);
    eprintln!("guard: ready");
    // with the core it ends, and the next core starts the next one
    while !end.load(Ordering::Relaxed) && getppid() == core {
        round.step();
        thread::sleep(ROUND);
    }
    Ok(())
}

fn end_word() -> io::Result<Arc<AtomicBool>> {
    let end = Arc::new(AtomicBool::new(false));
    signal_hook::flag::register(signal_hook::consts::SIGTERM, end.clone())?;
    Ok(end)
}

/// Home looks at it too: from one receiver straight to the next only while a guard runs.
fn lock_file(places: &Places) -> io::Result<fs::File> {
    fs::File::create(places.data.join("run/core/guard.lock"))
}

/// The guard of a core that died takes a round to see that.
fn alone(lock: &fs::File, rounds: u32) -> io::Result<()> {
    for _ in 0..rounds {
        if flock(lock, FlockOperation::NonBlockingLockExclusive).is_ok() {
            return Ok(());
        }
        thread::sleep(ROUND);
    }
    Err(io::Error::other("another one is running"))
}

struct Round {
    places: Places,
    boot: String,
    book: Book,
    kept: [Option<Case>; N],
    memory: Option<Memory<N>>,
    at_work: Option<(usize, Child)>,
    /// The note is gone, or nothing can be done about it.
    done: bool,
    lost: bool,
}

impl Round {
    fn new(places: Places, boot: String) -> Self {
        Round {
            book: Book::new(&places),
            places,
            boot,
            kept: [None; N],
            memory: None,
            at_work: None,
            done: false,
            lost: false,
        }
    }

    fn is_done(&self) -> bool {
        self.done
    }

    fn step(&mut self) {
        let failed = self.has_ended();
        let receivers = self.places.receivers(&self.boot);
        self.done = false;
        if receivers.iter().all(|r| r.note == Noted::No) {
            self.memory = Some(Memory::new([None; N]));
            self.done = self.at_work.is_none();
            self.say_lost(false);
            return;
        }
        // it was refused beside another one: the receiver's own part began in the same moment
        if let Some(i) = failed.filter(|_| receivers.iter().any(|r| r.held == Seen::Yes)) {
            self.memory = self.memory.take().map(|m| m.not_started(i));
        }
        let first = self.memory.is_none();
        let look = self
            .places
            .look(&self.boot, receivers, self.at_work.is_some());
        let memory = self.memory.take().filter(|_| !first).unwrap_or_else(|| {
            self.kept = self.book.load(&self.boot, look.now);
            Memory::new(self.kept)
        });
        let (memory, act) = memory.next(&look);
        // first on the disk: a guard that dies in the middle has had its try
        let known = self.remember(&memory);
        let given_up = memory.has_given_up();
        self.memory = Some(memory);
        self.say_lost(given_up);
        self.done = given_up;
        match act {
            Act::Nothing => {}
            Act::GiveBack(i) if receivers[i].word == Word::Between => {
                if self.claims(i, look.named) {
                    self.give_back(i);
                }
            }
            Act::GiveBack(i) if !known && receivers[i].word == Word::Ours => {
                eprintln!("guard: not started, the storage cannot be written")
            }
            Act::GiveBack(i) => self.give_back(i),
            Act::RemoveNote(i) => self.remove_note(i),
        }
    }

    /// The receiver whose way back has just failed.
    fn has_ended(&mut self) -> Option<usize> {
        let (i, child) = self.at_work.as_mut()?;
        let i = *i;
        match child.try_wait() {
            Ok(None) => None,
            Ok(Some(status)) => {
                eprintln!("guard: the way back ended ({status})");
                self.at_work = None;
                (!status.success()).then_some(i)
            }
            Err(e) => {
                eprintln!("guard: the way back cannot be looked at: {e}");
                None
            }
        }
    }

    /// The radio is at rest: whether the way back may start now.
    fn claims(&mut self, i: usize, named: bool) -> bool {
        let r = &RECEIVERS[i];
        let claim = between::claim(&self.places, r, &self.boot);
        let Some(memory) = self.memory.take() else {
            return false;
        };
        let (memory, yes) = match claim {
            Ok(Claim::Ours(note)) => (memory.renamed(i, note), true),
            // nobody can come any more, so nobody has to be told
            Err(e) if !named => {
                eprintln!("guard: {}'s note cannot be changed: {e}", r.name);
                (memory, true)
            }
            claim => {
                eprintln!("guard: {}: not now: {claim:?}", r.name);
                (memory.not_started(i), false)
            }
        };
        self.remember(&memory);
        self.memory = Some(memory);
        yes
    }

    /// Once each time.
    fn say_lost(&mut self, lost: bool) {
        if lost == self.lost {
            return;
        }
        self.lost = lost;
        let path = self.places.data.join(LOST);
        let told = if lost {
            eprintln!("guard: DJI's radio is not back: the goggles have to be switched off and on");
            fs::write(path, format!("boot={}\n", self.boot))
        } else {
            fs::remove_file(path)
        };
        if let Err(e) = told {
            eprintln!("guard: {LOST}: {e}");
        }
    }

    fn remember(&mut self, memory: &Memory<N>) -> bool {
        let facts = |c: &Option<Case>| c.map(|c| (c.note, c.took_it, c.tries));
        if memory
            .cases
            .iter()
            .map(facts)
            .eq(self.kept.iter().map(facts))
        {
            return true;
        }
        match self.book.keep(&self.boot, &memory.cases) {
            Ok(()) => {
                self.kept = memory.cases;
                true
            }
            Err(e) => {
                eprintln!("guard: {e}");
                false
            }
        }
    }

    fn tries(&self, i: usize) -> u8 {
        self.kept[i].map_or(0, |c| c.tries)
    }

    fn give_back(&mut self, i: usize) {
        let r = &RECEIVERS[i];
        eprintln!(
            "guard: {} left the radio and nobody has it: DJI's is put back (try {} of {})",
            r.name,
            self.tries(i),
            decide::TRIES
        );
        match act::give_back(&self.places, r) {
            Ok(child) => self.at_work = Some((i, child)),
            // Analog's files are in use for a moment
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                eprintln!("guard: {}: not now: {e}", r.name);
                let Some(memory) = self.memory.take().map(|m| m.not_started(i)) else {
                    return;
                };
                self.remember(&memory);
                self.memory = Some(memory);
            }
            Err(e) => eprintln!("guard: {}: {e}", r.name),
        }
    }

    fn remove_note(&self, i: usize) {
        let r = &RECEIVERS[i];
        let Some(case) = self.kept[i] else { return };
        match look::remove_note(&self.places, r, case.note, &self.boot) {
            Ok(true) => eprintln!("guard: DJI has the radio: {}'s old note is removed", r.name),
            Ok(false) => {}
            Err(e) => eprintln!("guard: {}'s old note: {e}", r.name),
        }
    }
}
