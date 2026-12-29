//! When the goggles run out of memory: ours end before DJI's, and no service starts when little is left.
//!
//! Off unless [`SWITCH`] exists, as in `device/sdk/tg_oom.h` of tinkerglass, which has the other programs' scores.

use std::fs;
use std::path::{Path, PathBuf};

/// Under the folder of tinkerglass.
const SWITCH: &str = "config/memory_order";
const MEMINFO: &str = "/proc/meminfo";
/// `TG_OOM_SERVICE`: only menus end earlier. Of several services the biggest ends first.
const SERVICE: i32 = 900;
/// What must be free before a service starts. PROVISIONAL: the most that a receiver was calculated to take (30 to 60 MB); how
/// much the goggles have free with DJI alone is not measured yet.
const LEAST_KB: u64 = 60 * 1024;

#[derive(Clone)]
pub struct Memory {
    switch: PathBuf,
    meminfo: PathBuf,
}

impl Memory {
    pub fn new(home: &Path) -> Self {
        Self::read_from(home, Path::new(MEMINFO))
    }

    /// For the tests: another file than the kernel's.
    pub fn read_from(home: &Path, meminfo: &Path) -> Self {
        Memory {
            switch: home.join(SWITCH),
            meminfo: meminfo.into(),
        }
    }

    /// The score that a service begins with.
    pub fn score(&self) -> Option<i32> {
        self.switch.exists().then_some(SERVICE)
    }

    /// Why no service may start now, for the user. One that cannot be told may start.
    pub fn too_little(&self) -> Option<String> {
        if !self.switch.exists() {
            return None;
        }
        let text = fs::read_to_string(&self.meminfo)
            .map_err(|e| eprintln!("{}: {e}", self.meminfo.display()))
            .ok()?;
        let Some(free) = available(&text) else {
            eprintln!("{}: no MemAvailable", self.meminfo.display());
            return None;
        };
        (free < LEAST_KB).then(|| {
            format!(
                "Not enough memory: {} MB free, needs {}",
                free / 1024,
                LEAST_KB / 1024
            )
        })
    }
}

/// In kB.
fn available(meminfo: &str) -> Option<u64> {
    let line = meminfo
        .lines()
        .find_map(|l| l.strip_prefix("MemAvailable:"))?;
    line.split_whitespace().next()?.parse().ok()
}
