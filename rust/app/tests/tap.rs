//! The real program that taps for the web page (`home --tap`), on devices that are files: whatever ends in the middle of a tap, the
//! button does not stay down.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_ui::pad::{Devices, Helper, Said, Taps, TAP_ARG};
use home_ui::{tg, Key};

const HOME: &str = env!("CARGO_BIN_EXE_home");

/// What ends a program that does not know them
const ENDS: [&str; 9] = ["TERM", "HUP", "INT", "QUIT", "USR1", "USR2", "ALRM", "VTALRM", "PROF"];

struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Made {
    fn new(what: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("home-tap-{}-{what}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        for (i, name) in [(0, "gpio_keys"), (3, "omc_keys")] {
            fs::write(folder.join(format!("event{i}")), []).unwrap();
            fs::write(folder.join(format!("event{i}.name")), name).unwrap();
        }
        Self(folder)
    }

    /// The keys' numbers and what they became
    fn got(&self, i: usize) -> Vec<(u16, i32)> {
        let all = fs::read(self.0.join(format!("event{i}"))).unwrap();
        let events = all.chunks(24).map(|e| (e[16], u16::from_ne_bytes([e[18], e[19]]), i32::from_ne_bytes([e[20], e[21], e[22], e[23]])));
        events.filter(|(kind, ..)| *kind == 1).map(|(_, code, value)| (code, value)).collect()
    }

    fn waits_for(&self, i: usize, many: usize) -> Vec<(u16, i32)> {
        let until = Instant::now() + Duration::from_secs(5);
        while self.got(i).len() < many && Instant::now() < until {
            sleep(Duration::from_millis(2));
        }
        self.got(i)
    }
}

fn helper(at: &Path) -> Helper {
    let mut helper = Helper::new(Path::new(HOME), Devices::at(at), &at.join("tap"));
    helper.ready().unwrap();
    // it has opened the devices
    sleep(Duration::from_millis(300));
    helper
}

fn heard(helper: &mut Helper) -> Said {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(said) = helper.heard() {
            return said;
        }
        assert!(Instant::now() < until, "no answer");
        sleep(Duration::from_millis(2));
    }
}

fn signal(pid: u32, name: &str) {
    assert!(Command::new("sh").args(["-c", &format!("kill -{name} {pid}")]).status().unwrap().success());
}

#[test]
fn one_program_taps_again_and_again() {
    let made = Made::new("again");
    let mut h = helper(&made.0);
    let pid = h.pid();
    for key in [Key::Down, Key::Down, Key::Ok] {
        h.tap(key).unwrap();
        assert!(h.is_busy() && h.tap(Key::Up).is_err(), "one after the other");
        assert_eq!(heard(&mut h), Said::Done);
    }
    assert_eq!((made.got(3), made.got(0)), (vec![(103, 1), (103, 0), (103, 1), (103, 0)], vec![(28, 1), (28, 0)]));
    assert_eq!(h.pid(), pid);
    h.rest();
    assert!(h.pid().is_none() && !h.is_busy());
}

/// Home stops or crashes: its end of the line closes
#[test]
fn home_is_gone_in_the_middle() {
    let made = Made::new("gone");
    let mut h = helper(&made.0);
    h.tap(Key::Back).unwrap();
    assert_eq!(made.waits_for(0, 1), [(158, 1)]);
    drop(h);
    assert_eq!(made.waits_for(0, 2), [(158, 1), (158, 0)]);
}

/// Home itself is killed, by a process that nobody can catch: a shell stands for it
#[test]
fn home_is_killed_in_the_middle() {
    let made = Made::new("killed");
    let line = format!(
        "(sleep 0.3; echo '5 {}'; exec sleep 30) | {HOME} {TAP_ARG} {} {} & echo $! > {}; wait",
        tg::now() + 5000,
        made.0.display(),
        made.0.join("tap").display(),
        made.0.join("pid").display()
    );
    let mut shell = Command::new("setsid").args(["sh", "-c", &line]).spawn().unwrap();
    assert_eq!(made.waits_for(0, 1), [(28, 1)]);
    // the whole group: the one that taps has left it
    assert!(Command::new("sh").args(["-c", &format!("kill -9 -{}", shell.id())]).status().unwrap().success());
    shell.wait().unwrap();
    assert_eq!(made.waits_for(0, 2), [(28, 1), (28, 0)]);
}

#[test]
fn asked_to_end_it_lets_go_first() {
    let made = Made::new("asked");
    let mut h = helper(&made.0);
    h.tap(Key::Left).unwrap();
    made.waits_for(3, 1);
    ENDS.iter().for_each(|name| signal(h.pid().unwrap(), name));
    assert_eq!(heard(&mut h), Said::Done);
    assert_eq!(made.got(3), [(106, 1), (106, 0)]);
}

/// Then Home lets go, and the next tap is another program's
#[test]
fn it_is_killed_or_hangs_in_the_middle() {
    for how in ["KILL", "STOP"] {
        let made = Made::new(how);
        let mut h = helper(&made.0);
        h.tap(Key::Ok).unwrap();
        assert_eq!(made.waits_for(0, 1), [(28, 1)]);
        signal(h.pid().unwrap(), how);
        assert_eq!(heard(&mut h), Said::Failed, "{how}");
        assert_eq!(made.waits_for(0, 2), [(28, 1), (28, 0)], "{how}");
        h.ready().unwrap();
        sleep(Duration::from_millis(300));
        h.tap(Key::Ok).unwrap();
        assert_eq!(heard(&mut h), Said::Done, "{how}");
    }
}

/// As Home does it every round
fn mends(helper: &mut Helper, made: &Made, i: usize) -> Vec<(u16, i32)> {
    let until = Instant::now() + Duration::from_secs(3);
    while made.got(i).len() < 2 && Instant::now() < until {
        helper.mend();
        sleep(Duration::from_millis(5));
    }
    made.got(i)
}

/// Home's screen opens during a tap, and then the one that taps is killed, or hangs
#[test]
fn it_is_lost_after_home_has_come() {
    for how in ["KILL", "STOP"] {
        let made = Made::new(&format!("rest-{how}"));
        let mut h = helper(&made.0);
        h.tap(Key::Down).unwrap();
        assert_eq!(made.waits_for(3, 1), [(103, 1)]);
        let pid = h.pid().unwrap();
        h.rest();
        signal(pid, how);
        assert_eq!(mends(&mut h, &made, 3), [(103, 1), (103, 0)], "{how}");
    }
}

/// Nobody is there who could let go for it
#[test]
fn asked_to_end_while_home_is_gone() {
    for name in ENDS {
        let made = Made::new(&format!("gone-{name}"));
        let mut h = helper(&made.0);
        h.tap(Key::Back).unwrap();
        made.waits_for(0, 1);
        let pid = h.pid().unwrap();
        drop(h);
        signal(pid, name);
        sleep(Duration::from_millis(300));
        assert_eq!(made.got(0), [(158, 1), (158, 0)], "{name}");
    }
}

/// Home and the one that taps are killed in the same tap: the next Home lets go at its start, or the next one that taps does
#[test]
fn both_are_killed() {
    for is_asked in [false, true] {
        let made = Made::new(&format!("both-{is_asked}"));
        let mut h = helper(&made.0);
        h.tap(Key::Ok).unwrap();
        assert_eq!(made.waits_for(0, 1), [(28, 1)]);
        signal(h.pid().unwrap(), "KILL");
        drop(h);
        assert_eq!(made.got(0), [(28, 1)]);
        let mut next = Helper::new(Path::new(HOME), Devices::at(&made.0), &made.0.join("tap"));
        if is_asked {
            next.ready().unwrap();
            assert_eq!(made.waits_for(0, 2), [(28, 1), (28, 0)]);
        } else {
            assert_eq!(mends(&mut next, &made, 0), [(28, 1), (28, 0)]);
        }
    }
}

/// After it has let go nothing is owed: no program is started for nothing, and nothing is let go twice
#[test]
fn nothing_is_owed() {
    let made = Made::new("calm");
    let mut h = helper(&made.0);
    h.tap(Key::Up).unwrap();
    assert_eq!(heard(&mut h), Said::Done);
    h.rest();
    for _ in 0..300 {
        h.mend();
        sleep(Duration::from_millis(5));
    }
    assert!(!h.is_owing());
    assert_eq!(made.got(3), [(108, 1), (108, 0)]);
}

#[test]
fn no_devices() {
    let made = Made::new("none");
    fs::remove_file(made.0.join("event3.name")).unwrap();
    let mut h = helper(&made.0);
    let said = h.tap(Key::Back).map(|()| heard(&mut h));
    assert!(matches!(said, Err(_) | Ok(Said::Failed)), "{said:?}");
}
