//! A real core with this one service, in a folder of the test.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use std::{fs, thread};

use tg_core::{Limits, Phase, Places, Supervisor};
use tg_plugin::{Page, Status};

pub const ID: &str = "firewall";
const SOON: Duration = Duration::from_secs(20);

pub struct Bench {
    pub dir: PathBuf,
    pub core: Supervisor,
}

/// The plugin's program, and a folder for the test. In the containers of kernel.sh both are in `TEST_FOLDER`.
fn program_and_folder() -> (PathBuf, PathBuf) {
    match std::env::var_os("TEST_FOLDER").map(PathBuf::from) {
        Some(all) => (all.join("firewall-apart"), "/tmp".into()),
        None => {
            let program = env!("CARGO_BIN_EXE_firewall-apart");
            (program.into(), env!("CARGO_TARGET_TMPDIR").into())
        }
    }
}

/// What `/proc` is for the test: the real one in the containers, else a small one of its own.
fn proc(dir: &Path) -> PathBuf {
    if std::env::var_os("TEST_FOLDER").is_some() {
        "/proc".into()
    } else {
        dir.join("proc")
    }
}

/// Home says that nothing is connected.
pub fn on_the_ground(dir: &Path) {
    let proc = proc(dir);
    let boot = proc.join("sys/kernel/random/boot_id");
    let me = std::process::id();
    if !boot.exists() {
        fs::create_dir_all(boot.parent().unwrap()).unwrap();
        fs::create_dir_all(proc.join(me.to_string())).unwrap();
        fs::write(&boot, "test-boot\n").unwrap();
        fs::write(proc.join("uptime"), "100.00 1.00\n").unwrap();
    }
    let boot = fs::read_to_string(boot).unwrap();
    fs::create_dir_all(dir.join("run/radio")).unwrap();
    let says = format!("boot={}\npid={me}\nlinked=0\narmed=0\nlost=0", boot.trim());
    let file = dir.join("run/radio/dji");
    let uptime = proc.join("uptime");
    say(&file, &says, &uptime).unwrap();
    // against the real clock an old word counts for nothing: Home, too, says it again and again
    if std::env::var_os("TEST_FOLDER").is_some() {
        thread::spawn(move || {
            while say(&file, &says, &uptime).is_ok() {
                thread::sleep(Duration::from_millis(500));
            }
        });
    }
}

/// With the time since the power-on, and in one piece, as Home does it. Not any more when the test's folder is gone.
fn say(file: &Path, says: &str, uptime: &Path) -> std::io::Result<()> {
    let now = fs::read_to_string(uptime)?;
    let ms = now.split('.').next().unwrap().parse::<u64>().unwrap() * 1000;
    let new = file.with_extension("new");
    fs::write(&new, format!("{says}\nat={ms}\n"))?;
    fs::rename(new, file)
}

impl Bench {
    /// `prepare`: what is there before the core.
    pub fn new(name: &str, prepare: impl Fn(&Path)) -> Self {
        let (program, folder) = program_and_folder();
        let dir = folder.join(format!("firewall-{name}-{}", std::process::id()));
        let plugin = dir.join("plugins").join(ID);
        fs::create_dir_all(&plugin).unwrap();
        let info = Command::new(&program).arg("--info").output().unwrap();
        assert!(info.status.success());
        fs::write(plugin.join("info.json"), info.stdout).unwrap();
        // the core gives a plugin no arguments of the test's, so the place of /proc goes along in a small script
        let script = format!(
            "#!/bin/sh\nTEST_PROC='{}' exec '{}' \"$@\"\n",
            proc(&dir).display(),
            program.display()
        );
        fs::write(plugin.join("program"), script).unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(plugin.join("program"), executable).unwrap();
        // the Wi-Fi, for those who ask for it
        let net = dir.join("plugins/net");
        fs::create_dir_all(&net).unwrap();
        let mut ask = Command::new(&program);
        let info = ask.env("TEST_NET", "1").arg("--info").output().unwrap();
        fs::write(net.join("info.json"), info.stdout).unwrap();
        let script = format!(
            "#!/bin/sh\nTEST_NET=1 exec '{}' \"$@\"\n",
            program.display()
        );
        fs::write(net.join("program"), script).unwrap();
        let executable = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(net.join("program"), executable).unwrap();
        prepare(&dir);
        let places = Places {
            plugins: dir.join("plugins"),
            pack: program,
            choices: dir.join("choices.json"),
            folders: dir.join("run"),
            errors: None,
        };
        let limits = Limits {
            hang: Duration::from_secs(10),
            stop: Duration::from_secs(10),
        };
        let core = Supervisor::open(places, limits).unwrap();
        Bench { dir, core }
    }
    fn view<T>(&self, what: impl Fn(&tg_core::View) -> T) -> T {
        what(&self.core.view().find(|v| v.id == ID).unwrap())
    }
    pub fn phase(&self) -> Phase {
        self.view(|v| v.phase.clone())
    }
    pub fn status(&self) -> Status {
        self.view(|v| v.status.clone())
    }
    pub fn page(&self) -> Page {
        self.view(|v| v.page.clone())
    }
    pub fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + SOON;
        while !done(self) {
            let now = (self.phase(), self.status(), self.page());
            assert!(Instant::now() < end, "not {what}: {now:#?}");
            self.core.step();
            thread::sleep(Duration::from_millis(5));
        }
    }
    pub fn on(&mut self) {
        self.core.switch(ID, true);
        self.until("on", |b| b.phase() == Phase::On);
    }
    pub fn off(&mut self) {
        self.core.switch(ID, false);
        self.until("off", |b| b.phase() == Phase::Off);
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.core.shut_down(Duration::from_secs(10));
        fs::remove_dir_all(&self.dir).unwrap_or_else(|e| eprintln!("{}: {e}", self.dir.display()));
    }
}
