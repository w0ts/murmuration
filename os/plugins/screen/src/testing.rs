//! Made-up goggles below a folder of the test.

use std::path::{Path, PathBuf};
use std::{env, fs, process};

/// Gone with this. Short: sockets have paths of at most 104 letters.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        Self::below(&env::temp_dir(), name)
    }

    /// For AirPlay's closer look: it writes only into memory, and Linux tells it whether a folder is there.
    pub fn in_memory(name: &str) -> Self {
        if cfg!(target_os = "linux") {
            Self::below(Path::new("/dev/shm"), name)
        } else {
            Self::new(name)
        }
    }

    fn below(all: &Path, name: &str) -> Self {
        let folder = all.join(format!("tg-screen-{}-{name}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }

    pub fn put(&self, name: &str, text: &str) -> PathBuf {
        put(&self.0, name, text)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn put(folder: &Path, name: &str, text: &str) -> PathBuf {
    let file = folder.join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, text).unwrap();
    file
}

pub const MOD: &str = "vendor/tinkerglass/current/mods/home/mod.json";

/// Goggles with Home, and nothing in the air.
pub fn no_aircraft(folder: &Folder) {
    folder.put(MOD, "");
    folder.put("proc/sys/kernel/random/boot_id", "this-start\n");
    folder.put("proc/5/stat", "");
    folder.put("proc/uptime", "100.00 1.00\n");
    dji(folder, "linked=0\narmed=0\nlost=0");
}

/// What Home says of DJI's link.
pub fn dji(folder: &Folder, link: &str) -> PathBuf {
    let text = format!("boot=this-start\npid=5\n{link}\nat=100000\n");
    folder.put("data/tinkerglass/run/radio/dji", &text)
}
