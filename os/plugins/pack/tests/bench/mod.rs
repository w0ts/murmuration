//! A core with our plugins, in a folder of the test.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{fs, thread};

use tg_core::{Limits, Phase, Places, Supervisor};
use tg_plugin::Status;

pub const PACK: &str = env!("CARGO_BIN_EXE_test-pack");
const LIMITS: Limits = Limits {
    hang: Duration::from_secs(10),
    stop: Duration::from_secs(5),
};
const SOON: Duration = Duration::from_secs(20);

pub struct Bench {
    pub dir: PathBuf,
    pub core: Supervisor,
}

impl Bench {
    /// `prepare`: what is there before the core.
    pub fn new(name: &str, ids: &[&str], prepare: impl Fn(&Path)) -> Self {
        // short: a socket's path has at most 103 characters on a Mac, and a build folder may be deep
        let dir = Path::new("/tmp").join(format!("tg-{}-{name}", std::process::id()));
        let plugins = dir.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        for id in ids {
            let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
            assert!(info.status.success());
            fs::write(plugins.join(format!("{id}.json")), info.stdout).unwrap();
        }
        prepare(&dir);
        let core = Self::open(&dir);
        Bench { dir, core }
    }
    /// As after the goggles were off.
    pub fn open(dir: &Path) -> Supervisor {
        let places = Places {
            plugins: dir.join("plugins"),
            pack: PACK.into(),
            choices: dir.join("choices.json"),
            folders: dir.join("run"),
            errors: None,
        };
        Supervisor::open(places, LIMITS).unwrap()
    }
    pub fn phase(&self, id: &str) -> Phase {
        self.core.view().find(|p| p.id == id).unwrap().phase.clone()
    }
    pub fn status(&self, id: &str) -> Status {
        self.core
            .view()
            .find(|p| p.id == id)
            .unwrap()
            .status
            .clone()
    }
    pub fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + SOON;
        while !done(self) {
            let all = || {
                self.core
                    .view()
                    .map(|p| format!("{} {:?} {:?}", p.id, p.phase, p.status))
                    .collect::<Vec<_>>()
            };
            assert!(Instant::now() < end, "not {what}: {:#?}", all());
            self.core.step();
            thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn on(&mut self, id: &str) {
        self.core.switch(id, true);
        self.until("on", |b| b.phase(id) == Phase::On);
    }
    pub fn off(&mut self, id: &str) {
        self.core.switch(id, false);
        self.until("off", |b| b.phase(id) == Phase::Off);
    }
    pub fn fails(&mut self, id: &str, why: &str) {
        self.until(why, |b| b.phase(id) == Phase::Failed(why.into()));
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}
