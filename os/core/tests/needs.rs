//! What a service needs beside the network, and what is cleared up after one that did not end in order.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rustix::fs::{flock, FlockOperation};
use tg_core::{Limits, Memory, Needs, Phase, Places, Supervisor};

const PACK: &str = env!("CARGO_BIN_EXE_test-plugins");
const LIMITS: Limits = Limits {
    hang: Duration::from_secs(4),
    stop: Duration::from_secs(3),
};
const MOUNTS: &str = "proc/mounts";
const MOUNTED: &str = "/dev/block/mmcblk2p1 /mnt/media_rw/sdcard0 exfat rw 0 0\n";
const LENT: &str = "sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
const USB: &str = "sys/class/udc/a.dwc3/state";

struct Bench {
    dir: PathBuf,
    core: Supervisor,
}

impl Bench {
    fn new(name: &str, ids: &[&str]) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("needs-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("plugins")).unwrap();
        for id in ids {
            let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
            fs::write(dir.join(format!("plugins/{id}.json")), info.stdout).unwrap();
        }
        let core = Self::open(&dir);
        Bench { dir, core }
    }
    fn open(dir: &Path) -> Supervisor {
        let places = Places {
            plugins: dir.join("plugins"),
            pack: PACK.into(),
            choices: dir.join("choices.json"),
            folders: dir.join("run"),
            errors: None,
        };
        let mut core = Supervisor::open(places, LIMITS).unwrap();
        core.watch_needs(Needs::new(dir));
        core
    }
    fn put(&self, file: &str, text: &str) {
        let file = self.dir.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    fn is(&self, id: &str, phase: Phase, text: &str) -> bool {
        let view = self.core.view().find(|v| v.id == id).unwrap();
        *view.phase == phase && view.status.text == text
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !done(self) {
            let now = |b: &Self| {
                let all = b.core.view();
                all.map(|v| (v.phase.clone(), v.status.clone()))
                    .collect::<Vec<_>>()
            };
            assert!(Instant::now() < end, "not {what}: {:?}", now(self));
            self.core.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn waits(&mut self, id: &str, text: &str) {
        self.until(text, |b| b.is(id, Phase::Waiting, text));
    }
    fn has(&mut self, id: &str) {
        self.until("on", |b| b.is(id, Phase::On, "has it"));
    }
    fn changed(&self) -> bool {
        self.dir.join("run/changes/changed").exists()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.core.shut_down(Duration::from_millis(200));
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_card_comes_and_goes() {
    let mut b = Bench::new("card", &["card"]);
    b.put(MOUNTS, "proc /proc proc rw 0 0\n");
    b.core.switch("card", true);
    b.waits("card", "No SD card");
    // the number changes from start to start
    b.put("dev/block/mmcblk1p1", "");
    b.waits("card", "Mounting SD card");
    b.put(MOUNTS, MOUNTED);
    b.has("card");
    // the cable goes in
    b.put(MOUNTS, "");
    b.put(LENT, "/dev/block/mmcblk2p1\n");
    b.waits("card", "SD card in use by computer");
    let detail = b.core.view().next().unwrap().status.detail.clone();
    assert!(detail.contains("Eject on computer"), "{detail}");
    b.put(LENT, "\n");
    b.put(MOUNTS, MOUNTED);
    b.has("card");
    fs::remove_file(b.dir.join("dev/block/mmcblk1p1")).unwrap();
    b.put(MOUNTS, "");
    b.waits("card", "No SD card");
    b.core.switch("card", false);
    b.put(MOUNTS, MOUNTED);
    let end = Instant::now() + Duration::from_millis(1500);
    b.until("a while", |_| Instant::now() > end);
    assert!(b.is("card", Phase::Off, ""));
}

#[test]
fn one_that_stops_slowly_does_not_start_without_it() {
    let mut b = Bench::new("slowly", &["card"]);
    b.put(MOUNTS, MOUNTED);
    b.put("run/card/slow", "");
    b.core.switch("card", true);
    b.has("card");
    b.put(MOUNTS, "");
    b.waits("card", "No SD card");
    let end = Instant::now() + Duration::from_millis(3500);
    b.until("a while", |_| Instant::now() > end);
    let starts = fs::read_to_string(b.dir.join("run/card/starts")).unwrap();
    assert_eq!(starts, "+");
}

#[test]
fn nothing_goes_on_clearing_after_the_core() {
    let mut b = Bench::new("last", &["changes"]);
    b.put("run/changes/slow", "");
    b.core.switch("changes", true);
    b.until("on", |b| b.is("changes", Phase::On, ""));
    b.core.press("changes", "crash");
    let crashed = Phase::Failed("Crashed".into());
    b.until("crashed", |b| b.is("changes", crashed.clone(), ""));
    let own = b.dir.join("run/changes/clears");
    b.until("clearing", |_| {
        fs::read_to_string(&own).is_ok_and(|t| !t.is_empty())
    });
    let own = fs::read_to_string(own).unwrap();
    b.core.shut_down(Duration::from_millis(300));
    let there = Command::new("ps").args(["-o", "pid=", "-p", &own]).output();
    assert_eq!(String::from_utf8(there.unwrap().stdout).unwrap(), "");
    // still to be done, by the next core
    assert!(b.dir.join("run/changes/to-clear").exists());
}

#[test]
fn one_that_ends_because_the_card_goes_did_not_crash() {
    let mut b = Bench::new("goes", &["card"]);
    b.put(MOUNTS, MOUNTED);
    b.core.switch("card", true);
    b.has("card");
    b.core.press("card", "end");
    let crashed = Phase::Failed("Crashed".into());
    b.until("ended", |b| b.is("card", crashed.clone(), ""));
    b.put(MOUNTS, "");
    b.put(LENT, "/dev/block/mmcblk2p1\n");
    b.waits("card", "SD card in use by computer");
    b.put(MOUNTS, MOUNTED);
    b.has("card");
    // switched off by the user in between: it stays off
    b.core.press("card", "end");
    b.until("ended", |b| b.is("card", crashed.clone(), ""));
    b.core.switch("card", false);
    b.put(MOUNTS, "");
    let end = Instant::now() + Duration::from_millis(1500);
    b.until("a while", |_| Instant::now() > end);
    assert!(b.is("card", Phase::Off, ""));
}

#[test]
fn a_computer_on_the_cable() {
    let mut b = Bench::new("usb", &["usb"]);
    b.put(USB, "not attached\n");
    b.core.switch("usb", true);
    b.waits("usb", "USB not connected");
    b.put(USB, "configured\n");
    b.has("usb");
    b.put(USB, "not attached\n");
    b.waits("usb", "USB not connected");
}

#[test]
fn the_screen_is_only_looked_at_before_the_start() {
    let mut b = Bench::new("screen", &["screen"]);
    b.put("vendor/tinkerglass/current/mods/home/mod.json", "");
    b.put("proc/sys/kernel/random/boot_id", "now\n");
    b.put("proc/5/stat", "");
    b.put("proc/uptime", "100.00 1.00\n");
    let dji = "data/tinkerglass/run/radio/dji";
    b.put(
        dji,
        "boot=now\npid=5\nlinked=1\narmed=0\nlost=0\nat=100000\n",
    );
    b.core.switch("screen", true);
    b.waits("screen", "Not available");
    let detail = b.core.view().next().unwrap().status.detail.clone();
    assert_eq!(detail, "DJI drone connected");
    let lock = b
        .dir
        .join("data/tinkerglass/run/pcdisplay/tinkerglass.lock");
    b.put(lock.to_str().unwrap(), "7\nAirPlay\n");
    let lock = File::open(lock).unwrap();
    flock(&lock, FlockOperation::LockExclusive).unwrap();
    b.put(
        dji,
        "boot=now\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n",
    );
    b.until("told who has it", |b| {
        let view = b.core.view().next().unwrap();
        view.status.detail.starts_with("Screen in use by AirPlay")
    });
    flock(&lock, FlockOperation::Unlock).unwrap();
    b.has("screen");
    flock(&lock, FlockOperation::LockExclusive).unwrap();
    let end = Instant::now() + Duration::from_millis(1500);
    b.until("a while", |_| Instant::now() > end);
    assert!(b.is("screen", Phase::On, "has it"), "its own picture");
}

/// Only the service can ask the user, on its own page, and only it knows the answer.
#[test]
fn a_question_about_an_aircraft_is_the_services_own() {
    let mut b = Bench::new("asks", &["screen"]);
    b.put("vendor/tinkerglass/current/mods/home/mod.json", "");
    b.put("proc/sys/kernel/random/boot_id", "now\n");
    b.put("proc/5/stat", "");
    b.put("proc/uptime", "100.00 1.00\n");
    let dji = "data/tinkerglass/run/radio/dji";
    b.put(
        dji,
        "boot=now\npid=5\nlinked=1\narmed=0\nlost=0\nat=100000\n",
    );
    b.core.switch("screen", true);
    b.waits("screen", "Not available");
    b.put(
        dji,
        "boot=now\npid=5\nlinked=0\narmed=-1\nlost=1\naloft=1\nat=100000\n",
    );
    b.has("screen");
    // that it runs is no permission: its own guard refuses the picture until the user has answered
    let own = tg_screen::Guard::new(&b.dir);
    let why = "DJI drone lost while armed";
    assert_eq!(own.may_start(), Err(why.into()));
    assert_eq!(own.may_go_on(), Err(why.into()));
    // the core keeps nothing from its last look: with a sign of an aircraft it does not start again
    b.put("data/tinkerglass/run/radio/flying", "1");
    b.core.switch("screen", false);
    b.until("off", |b| b.is("screen", Phase::Off, ""));
    b.core.switch("screen", true);
    b.waits("screen", "Not available");
}

#[test]
fn what_cannot_be_told_stops_nothing() {
    let mut b = Bench::new("unknown", &["card", "usb"]);
    for id in ["card", "usb"] {
        b.core.switch(id, true);
        b.has(id);
    }
}

#[test]
fn it_is_cleared_up_after_a_crash_and_a_hang() {
    let mut b = Bench::new("clear", &["changes"]);
    for how in ["crash", "hang"] {
        b.core.switch("changes", true);
        b.until("on", |b| b.is("changes", Phase::On, ""));
        assert!(b.changed());
        b.core.press("changes", how);
        b.until("cleared", |b| !b.changed());
        // the next start waits for the end of that
        b.until("no mark", |b| !b.dir.join("run/changes/to-clear").exists());
    }
}

/// Also what an earlier core left: that one is found before this core knows about memory.
#[test]
fn clearing_up_ends_as_early_as_the_plugin_when_memory_runs_out() {
    let mut b = Bench::new("score", &["changes"]);
    b.put("config/memory_order", "");
    b.put("meminfo", "MemAvailable: 512000 kB\n");
    let memory = Memory::read_from(&b.dir, &b.dir.join("meminfo"));
    b.core.watch_memory(memory.clone());
    b.core.switch("changes", true);
    b.until("on", |b| b.is("changes", Phase::On, ""));
    let mark = fs::read_to_string(b.dir.join("run/changes/to-clear")).unwrap();
    b.core.press("changes", "crash");
    b.until("cleared", |b| !b.changed());
    let score = b.dir.join("run/changes/score");
    assert_eq!(fs::read_to_string(&score).unwrap(), "900");
    fs::remove_file(&score).unwrap();
    b.until("no mark", |b| !b.dir.join("run/changes/to-clear").exists());

    b.put("run/changes/changed", "");
    b.put("run/changes/to-clear", &mark);
    b.core = Bench::open(&b.dir);
    b.core.watch_memory(memory);
    b.until("cleared", |b| !b.changed());
    assert_eq!(fs::read_to_string(&score).unwrap(), "900");
}

#[test]
fn one_that_ends_in_order_is_left_alone() {
    let mut b = Bench::new("order", &["changes"]);
    b.core.switch("changes", true);
    b.until("on", |b| b.is("changes", Phase::On, ""));
    b.core.switch("changes", false);
    b.until("off", |b| b.is("changes", Phase::Off, ""));
    assert!(b.changed(), "clear was called");
    assert!(!b.dir.join("run/changes/to-clear").exists());
}

#[test]
fn a_new_core_clears_up_after_the_last_one() {
    let mut b = Bench::new("core", &["changes"]);
    b.core.switch("changes", true);
    b.until("on", |b| b.is("changes", Phase::On, ""));
    // as after the end of both by force
    let mark = fs::read_to_string(b.dir.join("run/changes/to-clear")).unwrap();
    b.core.switch("changes", false);
    b.until("off", |b| b.is("changes", Phase::Off, ""));
    b.put("run/changes/to-clear", &mark);
    b.core = Bench::open(&b.dir);
    b.until("cleared", |b| !b.changed());

    // of an earlier power-on
    b.put("run/changes/to-clear", "another start\n");
    b.put("run/changes/changed", "");
    b.core = Bench::open(&b.dir);
    let end = Instant::now() + Duration::from_millis(500);
    b.until("a while", |_| Instant::now() > end);
    assert!(b.changed() && !b.dir.join("run/changes/to-clear").exists());
}

#[test]
fn a_clearing_that_hangs_is_ended_and_the_next_start_goes_on() {
    let mut b = Bench::new("slow", &["changes"]);
    b.put("run/changes/slow", "");
    b.core.switch("changes", true);
    b.until("on", |b| b.is("changes", Phase::On, ""));
    b.core.press("changes", "crash");
    let crashed = Phase::Failed("Crashed".into());
    b.until("crashed", |b| b.is("changes", crashed.clone(), ""));
    let begun = Instant::now();
    b.core.switch("changes", true);
    b.until("on again", |b| b.is("changes", Phase::On, ""));
    assert!(begun.elapsed() > Duration::from_secs(3), "it did not wait");
}

#[test]
fn one_that_only_reads_the_card_starts_again_without_it() {
    let mut b = Bench::new("reads", &["card"]);
    let file = b.dir.join("plugins/card.json");
    let mut info: tg_plugin::Info = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    (info.needs, info.reads_card) = (vec![], true);
    fs::write(file, serde_json::to_vec(&info).unwrap()).unwrap();
    b.core = Bench::open(&b.dir);
    b.put(MOUNTS, MOUNTED);
    b.core.switch("card", true);
    b.has("card");
    b.core.press("card", "end");
    let crashed = Phase::Failed("Crashed".into());
    b.until("ended", |b| b.is("card", crashed.clone(), ""));
    b.put(MOUNTS, "");
    b.has("card");
    // without a card it is a crash like any other, not a circle
    b.core.press("card", "end");
    b.until("ended", |b| b.is("card", crashed.clone(), ""));
    let end = Instant::now() + Duration::from_millis(1500);
    b.until("a while", |_| Instant::now() > end);
    assert!(b.is("card", crashed, ""));
}
