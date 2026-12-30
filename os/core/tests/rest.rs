//! A service that only waits to be pressed has no process, and is on all the same.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use tg_core::{Limits, Memory, Phase, Places, Supervisor};

const PACK: &str = env!("CARGO_BIN_EXE_test-plugins");
const LIMITS: Limits = Limits {
    hang: Duration::from_secs(4),
    stop: Duration::from_secs(1),
};
const ID: &str = "rests";

struct Bench {
    dir: PathBuf,
    core: Supervisor,
}

impl Bench {
    fn new(name: &str) -> Self {
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("rest-{name}-{}", std::process::id()));
        let plugins = dir.join("plugins");
        fs::create_dir_all(&plugins).unwrap();
        for id in [ID, "gives"] {
            let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
            assert!(info.status.success());
            fs::write(plugins.join(format!("{id}.json")), info.stdout).unwrap();
        }
        let places = Places {
            plugins,
            pack: PACK.into(),
            choices: dir.join("choices.json"),
            folders: dir.join("run"),
            errors: None,
        };
        let core = Supervisor::open(places, LIMITS).unwrap();
        Bench { dir, core }
    }
    fn phase(&self) -> Phase {
        self.core.view().find(|p| p.id == ID).unwrap().phase.clone()
    }
    fn text(&self) -> String {
        let view = self.core.view().find(|p| p.id == ID).unwrap();
        view.status.text.clone()
    }
    fn rows(&self) -> usize {
        let view = self.core.view().find(|p| p.id == ID).unwrap();
        view.page.rows.len()
    }
    fn file(&self, id: &str, name: &str) -> String {
        fs::read_to_string(self.dir.join("run").join(id).join(name)).unwrap_or_default()
    }
    fn starts(&self) -> usize {
        self.file(ID, "starts").len()
    }
    /// Its last process is there.
    fn has_process(&self, id: &str) -> bool {
        let pid = self.file(id, "pid");
        let mut look = Command::new("kill");
        look.args(["-0", &pid]).stderr(Stdio::null());
        !pid.is_empty() && look.status().unwrap().success()
    }
    fn put(&self, name: &str) {
        fs::write(self.dir.join("run").join(ID).join(name), "").unwrap();
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !done(self) {
            let (phase, text) = (self.phase(), self.text());
            assert!(Instant::now() < end, "not {what}: {phase:?} {text}");
            self.core.step();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// On, and without a process.
    fn rested(name: &str) -> Self {
        let mut b = Bench::new(name);
        b.core.switch(ID, true);
        b.until("at rest", |b| b.starts() == 1 && !b.has_process(ID));
        b.core.step();
        b
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.core.shut_down(Duration::from_millis(200));
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn it_has_no_process_until_it_is_pressed() {
    let mut b = Bench::rested("press");
    for _ in 0..50 {
        b.core.step();
        assert_eq!(
            (b.phase(), b.text(), b.rows()),
            (Phase::On, "ready".into(), 1)
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(b.starts(), 1, "nothing starts it by itself");

    // two at once, in their order; nobody sees that it was away
    assert!(b.core.press(ID, "one") && b.core.press(ID, "two"));
    let end = Instant::now() + Duration::from_secs(15);
    while b.text() != "one two" {
        assert!(
            Instant::now() < end && b.phase() == Phase::On,
            "{:?} {}",
            b.phase(),
            b.text()
        );
        b.core.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(b.starts(), 2);
    assert!(b.has_process(ID), "it stays while it works");
    b.core.press(ID, "done");
    b.until("at rest again", |b| !b.has_process(ID));
    assert_eq!((b.phase(), b.starts()), (Phase::On, 2));
}

#[test]
fn a_press_is_never_lost_however_it_falls() {
    let mut b = Bench::new("race");
    b.core.switch(ID, true);
    b.until("on", |b| b.phase() == Phase::On);
    for n in 0..60 {
        let row = format!("n{n}");
        assert!(b.core.press(ID, &row));
        b.until(&row, |b| b.text().split(' ').any(|t| t == row));
        assert!(b.core.press(ID, "done"));
        // another moment of its end each time
        for _ in 0..n {
            b.core.step();
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    assert!(b.starts() > 5, "it did rest between them: {}", b.starts());
}

#[test]
fn off_is_off_from_every_state() {
    let mut b = Bench::rested("off");
    b.core.switch(ID, false);
    b.until("off", |b| b.phase() == Phase::Off);
    assert!(b.text().is_empty() && b.rows() == 0);
    assert!(!b.core.press(ID, "one"), "nothing to press");
    for wait in [0, 1, 5, 20, 40] {
        b.core.switch(ID, true);
        b.until("on", |b| b.phase() == Phase::On);
        b.core.press(ID, "done");
        for _ in 0..wait {
            b.core.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        b.core.press(ID, "one");
        b.core.switch(ID, false);
        b.until("off", |b| b.phase() == Phase::Off);
        for _ in 0..100 {
            b.core.step();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            !b.has_process(ID) && b.phase() == Phase::Off,
            "after {wait} ms"
        );
    }
}

#[test]
fn all_goes_off_also_what_rests() {
    let mut b = Bench::rested("all");
    b.core.shut_down(Duration::from_secs(2));
    assert_eq!(b.phase(), Phase::Off);
    assert!(!b.has_process(ID));
}

#[test]
fn one_that_fails_at_a_press_says_so() {
    let mut b = Bench::rested("fail");
    b.put("broken");
    assert!(b.core.press(ID, "one"));
    b.until("failed", |b| b.phase() == Phase::Failed("Broken".into()));
    fs::remove_file(b.dir.join("run").join(ID).join("broken")).unwrap();
    b.core.switch(ID, true);
    b.until("on", |b| b.phase() == Phase::On && b.text() == "ready");
    b.core.press(ID, "crash");
    b.until("crashed", |b| b.phase() == Phase::Failed("Crashed".into()));
}

#[test]
fn one_that_does_not_end_is_ended_and_says_so() {
    let mut b = Bench::new("stuck");
    fs::create_dir_all(b.dir.join("run").join(ID)).unwrap();
    b.put("stuck");
    b.core.switch(ID, true);
    b.until("ended", |b| b.phase() == Phase::Failed("Crashed".into()));
    assert!(!b.has_process(ID));
}

#[test]
fn what_others_need_stays() {
    let mut b = Bench::new("gives");
    b.core.switch("gives", true);
    let end = Instant::now() + Duration::from_millis(500);
    while Instant::now() < end {
        b.core.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(b.has_process("gives"));
}

#[test]
fn a_press_starts_it_with_little_memory_too() {
    let mut b = Bench::rested("memory");
    let meminfo = b.dir.join("meminfo");
    fs::write(&meminfo, "MemAvailable:   40960 kB\n").unwrap();
    fs::create_dir_all(b.dir.join("config")).unwrap();
    fs::write(b.dir.join("config/memory_order"), "").unwrap();
    b.core.watch_memory(Memory::read_from(&b.dir, &meminfo));
    assert!(b.core.press(ID, "one"));
    b.until("pressed", |b| b.text() == "one");
    assert_eq!(b.phase(), Phase::On);
}

#[test]
fn one_that_cannot_start_any_more_says_so_and_shows_nothing_old() {
    let mut b = Bench::rested("no-start");
    let folder = b.dir.join("run").join(ID);
    fs::remove_dir_all(&folder).unwrap();
    fs::write(&folder, "").unwrap();
    assert!(!b.core.press(ID, "one"));
    let failed = Phase::Failed("Start failed".into());
    assert_eq!((b.phase(), b.text(), b.rows()), (failed, String::new(), 0));
}
