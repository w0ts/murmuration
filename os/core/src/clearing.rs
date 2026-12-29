//! After a plugin that did not end in order: its own [`tg_plugin::Plugin::clear`] gives back what it had changed in the system.
//! A mark in its folder says that this is still to be done, also for the next core.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use std::{fs, io};

use tg_plugin::wire;
use tg_sys::spare;

use crate::family;
use crate::running::{self, Program};

const LONGEST: Duration = Duration::from_secs(5);
/// New at every start of the system: after one there is nothing to give back.
const BOOT: &str = "/proc/sys/kernel/random/boot_id";
const MARK: &str = "to-clear";

/// Before the plugin starts.
pub fn mark(folder: &Path) -> io::Result<()> {
    let mark = folder.join(MARK);
    spare::save(&mark, 0, || {
        fs::create_dir_all(folder)?;
        fs::write(&mark, boot())
    })
}

/// All is given back.
pub fn unmark(folder: &Path) {
    if let Err(e) = fs::remove_file(folder.join(MARK)) {
        if e.kind() != io::ErrorKind::NotFound {
            eprintln!("{}: {e}", folder.display());
        }
    }
}

/// Whether an earlier run left something, since the system started.
pub fn is_due(folder: &Path) -> bool {
    match fs::read_to_string(folder.join(MARK)) {
        Ok(at) if at == boot() => true,
        Ok(_) => {
            unmark(folder);
            false
        }
        Err(_) => false,
    }
}

fn boot() -> String {
    fs::read_to_string(BOOT).unwrap_or_default()
}

pub struct Clearing {
    child: Child,
    by: Instant,
    folder: PathBuf,
    /// Reads its errors.
    errors: JoinHandle<()>,
}

impl Clearing {
    pub fn start(
        id: &str,
        program: &Program,
        score: Option<i32>,
        folder: &Path,
    ) -> io::Result<Self> {
        let (from, theirs) = io::pipe()?;
        let mut command = Command::new(&program.file);
        if let Some(score) = score {
            command.env(wire::SCORE, score.to_string());
        }
        let child = command
            .args(&program.args)
            .env_remove("LD_PRELOAD")
            .env(wire::MARK, &program.mark)
            .env(wire::CLEAR, folder)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(theirs)
            .spawn()?;
        Ok(Clearing {
            child,
            by: Instant::now() + LONGEST,
            folder: folder.into(),
            errors: running::read_errors(id.into(), from),
        })
    }

    /// `None`: it is over. When it did not work the mark stays, and the plugin's next start or the next core tries again.
    pub fn step(mut self, id: &str, program: &Program) -> Option<Self> {
        match self.child.try_wait() {
            Ok(None) if Instant::now() < self.by => return Some(self),
            Ok(Some(status)) if status.success() => {
                unmark(&self.folder);
                family::end(&program.mark);
                running::last_lines(&self.errors);
                eprintln!("{id}: cleared up after it");
            }
            _ => self.end(id, program),
        }
        None
    }

    pub fn end(mut self, id: &str, program: &Program) {
        // it may have ended just now
        let _ = self.child.kill();
        running::collect(self.child);
        family::end(&program.mark);
        running::last_lines(&self.errors);
        eprintln!("{id}: not all of it could be cleared up. Its next start tries again, and so does the next core");
    }
}
