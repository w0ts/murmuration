//! For the tests: the goggles' programs made up, among them ones that never end.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("tg-slow-{name}-{}", std::process::id()));
    fs::create_dir_all(dir.join("system/bin")).unwrap();
    fs::create_dir_all(dir.join("proc/net")).unwrap();
    dir
}

/// Below `system/bin`.
pub fn program(dir: &Path, name: &str, text: &str) {
    let file = dir.join("system/bin").join(name);
    fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Home says that no aircraft is connected, below the same folder.
pub fn on_the_ground(dir: &Path) {
    let boot = dir.join("proc/sys/kernel/random");
    for folder in [&boot, &dir.join("proc/5"), &dir.join("run/radio")] {
        fs::create_dir_all(folder).unwrap();
    }
    fs::write(boot.join("boot_id"), "abc\n").unwrap();
    fs::write(dir.join("proc/uptime"), "100.00 1.00\n").unwrap();
    let says = "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n";
    fs::write(dir.join("run/radio/dji"), says).unwrap();
}
