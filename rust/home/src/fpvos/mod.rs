//! fpvOS as its authors make it knows nothing of Home. It has small files of its own for another program (include/fpvos_front.h,
//! fpvos_readings.h, fpvos_screen.h and fpvos_probe.h there), and here they are joined with Home's, as in run/radio:
//!
//! - asks.rs: starts and ends it as run/radio/want says, and says how it ended. In Home's round, beside the look at the radio
//! - mirror.rs: its picture's signs, its screen for a recording, and which signs Home shows. On a thread of its own: a page that waits
//!   for the storage must not make them old
//! - reads.rs: what is in the files
//! - held.rs: asks fpvOS's session for the air unit's power and bandwidth, and for others
//! - power.rs: what the rows say of them

mod asks;
pub mod held;
mod mirror;
pub mod power;
mod reads;

pub use asks::Asks;
pub use mirror::begin;

use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind};
use std::path::Path;

use crate::notes;

pub(crate) const ME: &str = "fpvos";
/// In run/fpvos, as gen/tg_fpvos_contract.h there has them
const LOCK: &str = "view.lock";
const NOTE: &str = "radio";
const PAIR: &str = "pair";
/// The process that has the list of all receivers: as long as it lives, fpvOS has no row in DJI's own
const CHOOSER: &str = "chooser";
/// The lock's file begins so while somebody has it who only listens (fpvos_session_held). Its own look writes nothing more
const LOOKS: &str = "look";
const FILE: u64 = 1023;

/// The receiver that runs pairs: it looks for this some times a second, and says so in its signs
pub fn pair(root: &Path) -> io::Result<()> {
    notes::store(&root.join("run/fpvos").join(PAIR), "1")
}

fn chooses(root: &Path, pid: u32) -> io::Result<()> {
    let run = root.join("run/fpvos");
    fs::create_dir_all(&run)?;
    notes::store(&run.join(CHOOSER), &format!("{pid}\n"))
}

/// The last channel's number in "CH 15"
fn number_of(label: &str) -> Option<u32> {
    label.strip_prefix("CH ")?.parse().ok()
}

/// Somebody has it. Taken for a moment to see that, together with others who only look
fn is_held(path: &Path) -> bool {
    File::open(path).is_ok_and(|file| matches!(file.try_lock_shared(), Err(TryLockError::WouldBlock)))
}

/// Who has fpvOS's lock
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Holds {
    Nobody,
    Looks,
    /// The search for drones (mods/listener). It gives way by itself
    Listens,
    Session,
}

fn holds(run: &Path) -> Holds {
    let lock = run.join(LOCK);
    if !is_held(&lock) {
        Holds::Nobody
    } else {
        match notes::beginning(&lock, 16).unwrap_or_default().strip_prefix(LOOKS) {
            Some("\n") => Holds::Looks,
            Some(_) => Holds::Listens,
            None => Holds::Session,
        }
    }
}

fn boot_of(file: &Path) -> String {
    notes::beginning(file, 63).unwrap_or_default().trim().into()
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
