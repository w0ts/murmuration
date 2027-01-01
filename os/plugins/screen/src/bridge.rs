//! PC Display's program (`mods/pcdisplay`): it has the hardware decoder, takes the screen and gives it back. It holds a lock
//! while it runs. One that a service started is never pushed away by another one (`mods/pcdisplay/bridge/owner.h`).

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use std::{fs, thread};

use rustix::process::{kill_process, Pid, Signal};
use tg_receivers::modules::installed;

/// It has this time twice: after a word, and after a signal. The second one is for when the core waits for us: it ends
/// everything after 4 s.
const ENDS_IN: [Duration; 2] = [Duration::from_secs(4), Duration::from_millis(1200)];
/// After its end by force. One that is stuck in a driver does not even end then.
const COLLECT: Duration = Duration::from_millis(300);
const LOOK: Duration = Duration::from_millis(20);

#[derive(Clone)]
pub struct Bridge {
    pub program: PathBuf,
    /// All mods' folders for the time they run.
    pub run: PathBuf,
    /// The plugin ends.
    pub hurry: Arc<AtomicBool>,
}

impl Bridge {
    pub fn goggles() -> Self {
        Bridge {
            program: installed(Path::new("/"), "mods/pcdisplay/bin/pcdisplay_bridge"),
            run: "/data/tinkerglass/run".into(),
            hurry: Arc::default(),
        }
    }

    pub fn folder(&self) -> PathBuf {
        self.run.join("pcdisplay")
    }

    /// `owner`: the service's name, for the one that comes second.
    pub fn start(&self, owner: &str, args: &[&str]) -> Result<Program, String> {
        let folder = self.folder();
        // it is not there before the first start
        fs::create_dir_all(&folder).map_err(|e| format!("Display folder missing: {e}"))?;
        let child = Command::new(&self.program)
            .args(args)
            .env("TG_RUN_DIR", &folder)
            .env("TG_RUN_ROOT", &self.run)
            .env("TG_OWNER", owner)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("PC Display start failed: {e}"))?;
        Ok(Program {
            child,
            folder,
            asked: false,
            hurry: self.hurry.clone(),
        })
    }

    /// From now on its end takes 3 s at most.
    pub fn hurry(&self) {
        self.hurry.store(true, Ordering::Release);
    }
}

/// Ends with this.
pub struct Program {
    child: Child,
    folder: PathBuf,
    /// It knows that it shall end.
    pub asked: bool,
    hurry: Arc<AtomicBool>,
}

impl Program {
    /// It takes connections. The file has the number of the one that does; an old one may still lie there.
    pub fn is_ready(&self) -> bool {
        let said = fs::read_to_string(self.folder.join("ready"));
        said.is_ok_and(|pid| pid.trim() == self.child.id().to_string())
    }

    /// How it ended, as soon as it has.
    pub fn look(&mut self) -> Option<ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    /// For its end, as long as it may take.
    pub fn wait(&mut self) -> Option<ExitStatus> {
        let begun = Instant::now();
        loop {
            let longest = ENDS_IN[usize::from(self.hurry.load(Ordering::Acquire))];
            if let Some(status) = self.look() {
                return Some(status);
            }
            if begun.elapsed() > longest {
                return None;
            }
            thread::sleep(LOOK);
        }
    }
}

/// Asks first: only then it gives the screen back itself. After an end by force the system does, and its guard
/// (`arhome_guard.h`) starts again what it had stopped.
impl Drop for Program {
    fn drop(&mut self) {
        if self.asked && self.wait().is_some() {
            return;
        }
        // a number that was collected may belong to another program by now
        if self.look().is_some() {
            return;
        }
        if let Some(pid) = i32::try_from(self.child.id()).ok().and_then(Pid::from_raw) {
            // it may have ended just now
            let _ = kill_process(pid, Signal::TERM);
        }
        if self.wait().is_some() {
            return;
        }
        let _ = self.child.kill();
        let end = Instant::now() + COLLECT;
        while self.look().is_none() {
            if Instant::now() > end {
                eprintln!("PC Display's program does not end, not even by force");
                return;
            }
            thread::sleep(LOOK);
        }
    }
}
