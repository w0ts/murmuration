//! The screen, borrowed from DJI's UI through core.display: a locked file, so the kernel gives it back however this program ends.

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::Duration;

use crate::signals::goes_with_a_crash;

/// Names from tinkerglass's contract (device/sdk/tg_contract.h). The test compares them with it
const RUN: &str = "/data/tinkerglass/run";
const GUI_HIDE: &str = "display/gui_hide";
const GUI_HIDDEN: &str = "display/gui_hidden";
/// Up, Down, Left, Right, OK, Back
const KEYS: [u32; 6] = [108, 103, 106, 105, 28, 158];

const TRY: Duration = Duration::from_millis(20);
/// A second: a receiver that was just stopped lets go of it
const TRIES: usize = 50;

pub struct Lease {
    path: PathBuf,
    answer: PathBuf,
    /// Its lock is the lease
    file: Option<File>,
}

/// core.display removes a file that nobody holds: it may have been this one
fn is_still_named(file: &File, path: &Path) -> bool {
    let (Ok(a), Ok(b)) = (file.metadata(), fs::metadata(path)) else { return false };
    (a.dev(), a.ino()) == (b.dev(), b.ino())
}

fn lock(path: &Path) -> Option<File> {
    for _ in 0..TRIES {
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o644).open(path).ok()?;
        if file.try_lock().is_ok() && is_still_named(&file, path) {
            return Some(file);
        }
        drop(file);
        sleep(TRY);
    }
    None
}

impl Lease {
    /// Else somebody else has it, or core.display does not answer
    pub fn take() -> Result<Self, &'static str> {
        let root = std::env::var_os("TG_RUN_ROOT").filter(|root| !root.is_empty()).map_or_else(|| RUN.into(), PathBuf::from);
        let (path, answer) = (root.join(GUI_HIDE), root.join(GUI_HIDDEN));
        let file = lock(&path).ok_or("Another program shows a picture")?;
        let lease = Self { path, answer, file: Some(file) };
        lease.ask().ok_or("The screen does not answer")?;
        Ok(lease)
    }

    /// DJI's UI stays visible: Home's bar is drawn by it. The buttons are Home's. "player": DJI's own signs go meanwhile
    /// (preload/clean.h)
    fn ask(&self) -> Option<()> {
        let file = self.file.as_ref()?;
        goes_with_a_crash(&self.path).ok()?;
        let [up, down, left, right, ok, back] = KEYS;
        let line = format!("{} alpha=255 player keys={up},{down},{left},{right},{ok},{back}\n", std::process::id());
        file.set_len(0).ok()?;
        file.write_all_at(line.as_bytes(), 0).ok()?;
        for _ in 0..TRIES {
            if self.answer.exists() {
                return Some(());
            }
            sleep(TRY);
        }
        None
    }
}

/// Gives it back, and waits a moment until DJI's UI has it
impl Drop for Lease {
    fn drop(&mut self) {
        // core.display may have removed it
        let _ = fs::remove_file(&self.path);
        self.file = None;
        for _ in 0..TRIES / 2 {
            if !self.answer.exists() {
                return;
            }
            sleep(TRY);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_tinkerglass_has_them() {
        let header = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../forks/tinkerglass/device/sdk/tg_contract.h");
        let header = fs::read_to_string(header).unwrap();
        let has = |line: String| assert!(header.lines().any(|l| l == line), "{line}");
        for (name, text) in [("PATH_RUN", RUN), ("FILE_GUI_HIDE", GUI_HIDE), ("FILE_GUI_HIDDEN", GUI_HIDDEN)] {
            has(format!("#define TG_{name} \"{text}\""));
        }
        for (name, code) in ["UP", "DOWN", "LEFT", "RIGHT", "OK", "BACK"].iter().zip(KEYS) {
            has(format!("#define TG_KEY_{name}_CODE {code}"));
        }
    }
}
