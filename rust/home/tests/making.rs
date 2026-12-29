//! A conversion that is told to end at the worst moment. A process of its own: TG_ROOT, HOME_OOM and SIGTERM count for all of it.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_pages::making::{End, Making, Told};
use home_ui::tg;

const FILE: &str = "OpenOFDM/OFDM_0002.cells";

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Folder {
    fn is(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    fn begin(&self, program: &str, does: &str, card: &Path, bare: bool) -> Making {
        let path = self.0.join(program);
        fs::write(&path, format!("#!/bin/sh\ncd '{}'\n{does}\n", self.0.display())).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        let mut m = Making::default();
        m.begin(&path, &card.join(FILE), Path::new(FILE), bare, tg::now()).unwrap();
        m
    }

    fn waits_for(&self, name: &str) {
        for _ in 0..300 {
            if self.is(name) {
                return;
            }
            sleep(Duration::from_millis(10));
        }
        panic!("{name} never came");
    }
}

/// How it ended, and after how long
fn over(m: &mut Making, most: u64) -> (End, Duration) {
    let from = Instant::now();
    while from.elapsed() < Duration::from_millis(most) {
        if let (_, Some(end)) = m.step(tg::now()) {
            assert!(!m.goes_on());
            return (end, from.elapsed());
        }
        sleep(Duration::from_millis(10));
    }
    panic!("it goes on");
}

/// Told between fork and exec: the child still has Home's own handler, which would swallow it
fn before_exec(d: &Folder) {
    let score = d.0.join("score");
    assert!(Command::new("mkfifo").arg(&score).status().unwrap().success());
    std::env::set_var("HOME_OOM", &score); // the child stands still there until a line comes
    let mut m = std::thread::scope(|s| {
        // begin() itself waits until the other program is there
        let begun = s.spawn(|| d.begin("never", "touch ran; sleep 1", &d.0, false));
        sleep(Duration::from_millis(300));
        OpenOptions::new().read(true).write(true).custom_flags(libc::O_NONBLOCK).open(&score).unwrap().write_all(b"0\n").unwrap();
        begun.join().unwrap()
    });
    std::env::remove_var("HOME_OOM");
    m.end(Told::Needed, tg::now());
    let (end, took) = over(&mut m, 3000);
    assert_eq!(end, End::Stopped(Told::Needed));
    assert!(took < Duration::from_secs(2), "{took:?}");
}

/// Told while the program starts and does not listen yet: it is told again, and ends in its own way, not by force
fn before_it_listens(d: &Folder) {
    let does = "trap '' TERM; touch up; sleep 1; trap 'touch ended; exit 1' TERM; while :; do sleep 0.1; done";
    let mut m = d.begin("deaf", does, &d.0, false);
    d.waits_for("up");
    m.end(Told::ByUser, tg::now());
    let (end, took) = over(&mut m, 7000);
    assert!(took < Duration::from_secs(3) && d.is("ended"), "{took:?}");
    assert_eq!(end, End::Stopped(Told::ByUser));
}

/// One that never listens is ended by force
fn never_listens(d: &Folder) {
    let mut m = d.begin("stuck", "trap '' TERM; touch stuck_up; while :; do sleep 0.1; done", &d.0, false);
    d.waits_for("stuck_up");
    m.end(Told::ByUser, tg::now());
    assert!(over(&mut m, 9000).1 >= Duration::from_secs(5));
}

/// Without the on-screen data: HDZero's program is told so, and only then
fn what_it_is_told(d: &Folder) {
    for (bare, more) in [(false, ""), (true, " --no-osd")] {
        let mut m = d.begin("told", "echo \"$@\" >told_what", Path::new("/card"), bare);
        assert_eq!(over(&mut m, 3000).0, End::Failed("export stopped".into()));
        let line = fs::read_to_string(d.0.join("told_what")).unwrap();
        assert_eq!(line, format!("convert --file OFDM_0002.cells --dir /card/OpenOFDM --backend h264{more}\n"));
    }
}

fn what_it_says(d: &Folder) {
    let state = "data/tinkerglass/run/open_ofdm";
    fs::create_dir_all(d.0.join(state)).unwrap();
    let says = |text: &str| format!("printf '{text}' >{state}/convert.state");
    let mut m = d.begin("done", &format!("{}; sleep 1; {}", says("state=run\\npercent=40\\nleft=7\\n"), says("state=done\\nfile=A.MP4\\n")), &d.0, false);
    d.waits_for(&format!("{state}/convert.state"));
    sleep(Duration::from_millis(600));
    assert!(m.step(tg::now()).0 && m.percent == 40 && m.left == Some(7) && m.is_of(Path::new(FILE)));
    assert_eq!(over(&mut m, 4000).0, End::Done("A.MP4".into()));
    let mut m = d.begin("fails", &says("state=failed\\nwhy=the card is full\\n"), &d.0, false);
    assert_eq!(over(&mut m, 4000).0, End::Failed("the card is full".into()));
    let mut m = d.begin("another", "exit 3", &d.0, false);
    assert_eq!(over(&mut m, 4000).0, End::Failed("another export is running".into()));
}

#[test]
fn conversions() {
    let d = Folder(std::env::temp_dir().join(format!("home-test-{}-making", std::process::id())));
    fs::create_dir_all(&d.0).unwrap();
    std::env::set_var("TG_ROOT", &d.0);
    before_exec(&d);
    before_it_listens(&d);
    never_listens(&d);
    what_it_is_told(&d);
    what_it_says(&d);
}
