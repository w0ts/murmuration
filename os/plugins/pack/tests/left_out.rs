//! Betaflight setup is left out of the build (os/package/parts.json, `BETAFLIGHT=1` puts it in): what an earlier version kept of it
//! brings nothing back, disturbs nothing, and is still there when the service is.
#![cfg(not(feature = "betaflight"))]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use tg_core::{Limits, Phase, Places, Supervisor};

const PACK: &str = env!("CARGO_BIN_EXE_test-pack");
const LIMITS: Limits = Limits {
    hang: Duration::from_secs(10),
    stop: Duration::from_secs(5),
};
const ID: &str = "betaflight";
const CHOICES: &str = r#"{"at_power_on":["betaflight","smbshare"],"settings":{"betaflight":{"craft_name":"Kestrel"}}}"#;
/// The settings from before a change, of one flight controller
const JOURNAL: &str = "run/betaflight/0123.txt";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn core(&self) -> Supervisor {
        let places = Places {
            plugins: self.0.join("plugins"),
            pack: PACK.into(),
            choices: self.0.join("choices.json"),
            folders: self.0.join("run"),
            errors: None,
        };
        Supervisor::open(places, LIMITS).unwrap()
    }
}

#[test]
fn the_program_does_not_know_it() {
    for args in [&[ID][..], &[ID, "--info"], &[ID, "--ask"]] {
        let out = Command::new(PACK).args(args).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn what_was_kept_of_it_does_nothing_and_stays() {
    let dir = Folder(Path::new("/tmp").join(format!("tg-{}-left-out", std::process::id())));
    for folder in ["plugins", "run/betaflight"] {
        fs::create_dir_all(dir.0.join(folder)).unwrap();
    }
    let info = Command::new(PACK).args(["screencast", "--info"]).output();
    fs::write(dir.0.join("plugins/screencast.json"), info.unwrap().stdout).unwrap();
    fs::write(dir.0.join("choices.json"), CHOICES).unwrap();
    fs::write(dir.0.join(JOURNAL), "kept").unwrap();

    let mut core = dir.core();
    core.power_on();
    core.switch(ID, true);
    for _ in 0..50 {
        core.step();
    }
    let all: Vec<_> = core.view().map(|p| (p.id, p.phase.clone())).collect();
    assert_eq!(all, [("screencast", Phase::Off)]);
    assert!(core.keep_at_power_on(ID, false).is_err());

    // another choice is kept beside the old ones
    core.keep_at_power_on("screencast", true).unwrap();
    let kept = fs::read_to_string(dir.0.join("choices.json")).unwrap();
    for word in [ID, "Kestrel", "screencast"] {
        assert!(kept.contains(word), "{word}: {kept}");
    }
    assert_eq!(fs::read_to_string(dir.0.join(JOURNAL)).unwrap(), "kept");
}
