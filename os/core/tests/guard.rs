//! The guard as a program, on made-up files: a `getprop` that says what a file says, and ways back that write down how they were
//! started.

use std::fs::{self, File};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::fs::{flock, FlockOperation};

const CORE: &str = env!("CARGO_BIN_EXE_tinkerglass_core");
const BOOT: &str = "11111111-2222-3333-4444-555555555555";
/// A first way back is done after 8 to 10 s. A look that comes late or a property that is read slowly starts its 5 s anew, on a
/// busy computer more than once.
const SOON: Duration = Duration::from_secs(40);
/// Longer than it would take if it came: the first sign of a way back is there after 6.2 s.
const NEVER: Duration = Duration::from_secs(9);

struct Kind {
    folder: &'static str,
    locks: &'static str,
    lock: &'static str,
    program: &'static str,
    words: &'static str,
}

const HDZERO: Kind = Kind {
    folder: "run/open_ofdm",
    locks: "run/open_ofdm",
    lock: "view.lock",
    program: "open_ofdm/bin/open_ofdm_view",
    words: "stock",
};
const FPVOS: Kind = Kind {
    folder: "run/fpvos",
    locks: "run/fpvos",
    lock: "view.lock",
    program: "fpvos/bin/fpvos_view",
    words: "stock",
};
const RAVEN: Kind = Kind {
    folder: "run/twotoz_analog",
    locks: "run/twotoz_analog",
    lock: "view.lock",
    program: "twotoz_analog/bin/analog_view",
    words: "recover",
};
const ANALOG: Kind = Kind {
    folder: "run/analog",
    locks: "data/analog",
    lock: "service.lock",
    program: "analog/bin/analog_view",
    words: "serve",
};

struct Goggles {
    dir: PathBuf,
    guard: Option<Child>,
}

impl Goggles {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("g-{name}{}", std::process::id()));
        let goggles = Goggles { dir, guard: None };
        for folder in ["run/core", "run/radio", "config", "log"] {
            fs::create_dir_all(goggles.home(folder)).unwrap();
        }
        goggles.write("proc/sys/kernel/random/boot_id", &format!("{BOOT}\n"));
        goggles.script("system/bin/getprop", "cat \"$(dirname \"$0\")/$1\"");
        goggles.service("running");
        for kind in [HDZERO, FPVOS, RAVEN, ANALOG] {
            fs::create_dir_all(goggles.home(kind.folder)).unwrap();
            fs::create_dir_all(goggles.home(kind.locks)).unwrap();
            // as a real one: DJI's service runs, and then the note goes
            let text = format!(
                "d='{0}'; echo \"start $*\" >> \"$d/back\"; env > \"$d/back.env\"; ps -o pgid= -p $$ > \"$d/back.group\"; echo $$ > \"$d/back.pid\"\n\
                 [ -e \"$d/back.fails\" ] && exit 1\nsleep 3\necho running > '{1}'; rm -f '{2}/radio'; echo done >> \"$d/back\"",
                goggles.dir.display(),
                goggles.dir.join("system/bin/init.svc.dji_sdrs_agent").display(),
                goggles.home(kind.folder).display()
            );
            goggles.script(
                &format!("vendor/tinkerglass/current/mods/{}", kind.program),
                &text,
            );
        }
        goggles
    }

    fn home(&self, path: &str) -> PathBuf {
        self.dir.join("data/tinkerglass").join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn script(&self, path: &str, text: &str) {
        self.write(path, &format!("#!/bin/sh\n{text}\n"));
        fs::set_permissions(self.dir.join(path), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn service(&self, says: &str) {
        self.write("system/bin/init.svc.dji_sdrs_agent", &format!("{says}\n"));
    }

    fn start(&mut self) {
        let log = File::options()
            .create(true)
            .append(true)
            .open(self.dir.join("guard.log"))
            .unwrap();
        let mut command = Command::new(CORE);
        command
            .arg("guard")
            .arg(&self.dir)
            .stdin(Stdio::null())
            .stderr(log);
        command
            .env("TG_UI_FONTS", "x")
            .env("LD_PRELOAD", "")
            .env(tg_plugin::wire::MARK, "x");
        self.guard = Some(command.spawn().unwrap());
    }

    fn kill(&mut self) {
        if let Some(mut guard) = self.guard.take() {
            guard.kill().unwrap();
            guard.wait().unwrap();
        }
    }

    /// The receiver runs, with its firmware on the radio, long enough to be seen. The lock is held until the file is dropped.
    fn receiver(&self, kind: &Kind) -> File {
        let lock = self.take(kind, kind.lock);
        self.service("stopped");
        fs::write(self.home(kind.folder).join("radio"), format!("{BOOT}\n")).unwrap();
        sleep(Duration::from_millis(2500));
        lock
    }

    fn take(&self, kind: &Kind, name: &str) -> File {
        self.held(&self.home(kind.locks).join(name))
    }

    fn held(&self, path: &Path) -> File {
        let lock = File::create(path).unwrap();
        // the guard may be looking at it just now
        let end = Instant::now() + Duration::from_secs(1);
        while flock(&lock, FlockOperation::NonBlockingLockExclusive).is_err() {
            assert!(Instant::now() < end);
        }
        lock
    }

    fn back(&self) -> String {
        fs::read_to_string(self.dir.join("back")).unwrap_or_default()
    }

    fn wait(&self, what: impl Fn(&Self) -> bool) {
        let end = Instant::now() + SOON;
        while !what(self) {
            let log = fs::read_to_string(self.dir.join("guard.log")).unwrap_or_default();
            assert!(Instant::now() < end, "back: {:?}\n{log}", self.back());
            sleep(Duration::from_millis(20));
        }
    }

    fn nothing_happens(&self) {
        sleep(NEVER);
        assert_eq!(self.back(), "");
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        self.kill();
        if !std::thread::panicking() {
            fs::remove_dir_all(&self.dir).unwrap();
        }
    }
}

fn gives_back(name: &str, kind: &Kind) -> (Goggles, String) {
    let mut g = Goggles::new(name);
    g.start();
    drop(g.receiver(kind));
    let died = Instant::now();
    g.wait(|g| g.back().ends_with("done\n"));
    assert!(died.elapsed() > Duration::from_secs(5 + 3 - 1), "too early");
    sleep(Duration::from_secs(8));
    let back = g.back();
    assert_eq!(back.lines().count(), 2, "more than once: {back}");
    let env = fs::read_to_string(g.dir.join("back.env")).unwrap();
    assert!(env.contains(&format!("TG_RUN_DIR={}\n", g.home(kind.folder).display())));
    for name in [
        "TG_UI_FONTS=",
        "LD_PRELOAD=",
        &format!("{}=", tg_plugin::wire::MARK),
    ] {
        assert!(!env.lines().any(|l| l.starts_with(name)), "{name}");
    }
    (g, back)
}

#[test]
fn hdzero() {
    assert_eq!(
        gives_back("hdzero", &HDZERO).1,
        format!("start {}\ndone\n", HDZERO.words)
    );
}

#[test]
fn fpvos() {
    assert_eq!(
        gives_back("fpvos", &FPVOS).1,
        format!("start {}\ndone\n", FPVOS.words)
    );
}

#[test]
fn raven() {
    assert_eq!(
        gives_back("raven", &RAVEN).1,
        format!("start {}\ndone\n", RAVEN.words)
    );
}

#[test]
fn analog_and_a_wish_that_waits() {
    let mut g = Goggles::new("analog");
    let wish = g.home("run/analog/analog.cmd");
    fs::write(&wish, "set-mode analog\n").unwrap();
    g.start();
    drop(g.receiver(&ANALOG));
    g.wait(|g| g.back().ends_with("done\n"));
    assert_eq!(
        fs::read_to_string(wish).unwrap(),
        "set-mode analog\nset-mode digital\n"
    );
    let hook = g
        .dir
        .join("vendor/tinkerglass/current/mods/analog/assets/radio_hook.bin");
    assert_eq!(
        g.back(),
        format!("start {} {}\ndone\n", ANALOG.words, hook.display())
    );
}

/// The way back of a receiver that is a module: moved out of the version, and named by tgd.
fn as_module(g: &Goggles, name: &str, line: &str) -> PathBuf {
    let to = g.home(&format!("modules/{name}/v1.0.0-0123abcd"));
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::rename(
        g.dir.join("vendor/tinkerglass/current/mods").join(name),
        &to,
    )
    .unwrap();
    fs::write(
        g.home("run/modules"),
        format!("set 1\nmodule other v9 runs\n{line}\n"),
    )
    .unwrap();
    to
}

#[test]
fn a_receiver_that_is_a_module() {
    let mut g = Goggles::new("module");
    let at = as_module(&g, "analog", "module analog v1.0.0-0123abcd runs");
    g.start();
    drop(g.receiver(&ANALOG));
    g.wait(|g| g.back().ends_with("done\n"));
    let hook = at.join("assets/radio_hook.bin");
    assert_eq!(
        g.back(),
        format!("start {} {}\ndone\n", ANALOG.words, hook.display())
    );
}

#[test]
fn a_module_that_was_left_out_or_is_gone_is_not_looked_for() {
    for (name, line, gone) in [
        (
            "left",
            "module analog v1.0.0-0123abcd left damaged: x",
            false,
        ),
        ("more", "module analog v1.0.0-0123abcd runs not", false),
        ("way", "module analog ../analog/v1.0.0-0123abcd runs", false),
        ("gone", "module analog v1.0.0-0123abcd runs", true),
    ] {
        let mut g = Goggles::new(name);
        let version = g.dir.join("vendor/tinkerglass/current/mods/analog");
        let at = as_module(&g, "analog", line);
        let to = if gone {
            version.clone()
        } else {
            g.dir.join("kept")
        };
        fs::rename(&at, &to).unwrap();
        if !gone {
            // both are there: the version's is the one
            fs::create_dir_all(&version).unwrap();
            for from in [&version, &at] {
                fs::create_dir_all(from.join("bin")).unwrap();
                fs::copy(to.join("bin/analog_view"), from.join("bin/analog_view")).unwrap();
            }
        }
        g.start();
        drop(g.receiver(&ANALOG));
        g.wait(|g| g.back().ends_with("done\n"));
        let hook = version.join("assets/radio_hook.bin");
        assert_eq!(
            g.back(),
            format!("start {} {}\ndone\n", ANALOG.words, hook.display()),
            "{name}"
        );
    }
}

#[test]
fn raven_with_djis_service_running_is_left_alone() {
    let mut g = Goggles::new("top");
    g.start();
    let lock = g.receiver(&RAVEN);
    g.service("running");
    sleep(Duration::from_secs(2));
    drop(lock);
    g.nothing_happens();
}

#[test]
fn a_getprop_that_hangs_does_not_hang_the_guard() {
    let mut g = Goggles::new("hangs");
    g.start();
    drop(g.receiver(&HDZERO));
    let said = fs::read_to_string(g.dir.join("system/bin/getprop")).unwrap();
    g.script("system/bin/getprop", "exec sleep 600");
    g.nothing_happens();
    fs::write(g.dir.join("system/bin/getprop"), said).unwrap();
    g.wait(|g| g.back().ends_with("done\n"));
}

#[test]
fn nothing_while_a_version_is_installed_or_analogs_files_are_in_use() {
    let mut g = Goggles::new("install");
    g.start();
    let install = File::open(g.dir.join("vendor")).unwrap();
    flock(&install, FlockOperation::LockExclusive).unwrap();
    let files = g.held(&g.home("run/analog/files.lock"));
    fs::write(g.home("run/analog/analog.cmd"), "").unwrap();
    drop(g.receiver(&ANALOG));
    g.nothing_happens();
    drop(install);
    let log = g.dir.join("guard.log");
    g.wait(|_| read(&log).contains("not now"));
    assert_eq!(g.back(), "");
    drop(files);
    g.wait(|g| g.back().ends_with("done\n"));
}

#[test]
fn one_that_home_still_wants_is_kept_until_it_says_why() {
    let mut g = Goggles::new("kept");
    g.write(
        "data/tinkerglass/run/radio/want",
        &format!("boot={BOOT}\nseq=4\nsource=analog\nup=1\nchannel=R1\nmhz=5658\n"),
    );
    g.start();
    drop(g.receiver(&ANALOG));
    g.nothing_happens();
    g.write(
        "data/tinkerglass/run/radio/why",
        "seq=4\nsource=analog\nwhy=The picture failed several times\n",
    );
    g.wait(|g| g.back().ends_with("done\n"));
}

#[test]
fn nothing_while_the_receiver_or_its_way_back_is_there() {
    let mut g = Goggles::new("held");
    g.start();
    let lock = g.receiver(&HDZERO);
    g.nothing_happens();
    let back = g.take(&HDZERO, "stock.lock");
    drop(lock);
    g.nothing_happens();
    drop(back);
    g.wait(|g| g.back().ends_with("done\n"));
}

#[test]
fn nothing_when_the_service_says_another_word() {
    let mut g = Goggles::new("words");
    g.start();
    drop(g.receiver(&HDZERO));
    for says in ["stopping", "restarting", ""] {
        g.service(says);
        g.nothing_happens();
    }
}

#[test]
fn nothing_when_an_aircraft_is_linked_by_a_program_that_lives() {
    let mut g = Goggles::new("linked");
    fs::create_dir_all(g.dir.join("proc/77")).unwrap();
    g.start();
    g.write(
        "data/tinkerglass/run/radio/dji",
        &format!("boot={BOOT}\npid=77\nlinked=1\n"),
    );
    drop(g.receiver(&HDZERO));
    g.nothing_happens();
    fs::remove_dir(g.dir.join("proc/77")).unwrap();
    g.wait(|g| g.back().ends_with("done\n"));
}

#[test]
fn nothing_after_a_restart_of_the_goggles_or_without_having_seen_it() {
    let mut g = Goggles::new("boot");
    g.start();
    g.service("stopped");
    let note = g.home("run/open_ofdm/radio");
    fs::write(&note, "another start\n").unwrap();
    g.nothing_happens();
    // of this start, but nobody saw the receiver: an update may have stopped the service
    fs::write(&note, format!("{BOOT}\n")).unwrap();
    g.nothing_happens();
}

#[test]
fn an_old_note_is_removed_when_dji_has_the_radio() {
    let mut g = Goggles::new("note");
    g.start();
    fs::write(g.home("run/open_ofdm/view.lock"), "").unwrap();
    let note = g.home("run/open_ofdm/radio");
    fs::write(&note, format!("{BOOT}\n")).unwrap();
    sleep(Duration::from_secs(25));
    assert!(note.exists());
    g.wait(|_| !note.exists());
    assert_eq!(g.back(), "");
}

#[test]
fn a_way_back_outlives_the_guard_and_is_not_started_twice() {
    let mut g = Goggles::new("outlives");
    g.start();
    drop(g.receiver(&HDZERO));
    g.wait(|g| g.back().starts_with("start") && g.dir.join("back.pid").exists());
    g.kill();
    g.start();
    // a session of its own is a group of its own
    sleep(Duration::from_millis(200));
    let read = |name: &str| {
        fs::read_to_string(g.dir.join(name))
            .unwrap()
            .trim()
            .to_owned()
    };
    assert_eq!(read("back.group"), read("back.pid"));
    g.wait(|g| g.back().ends_with("done\n"));
    sleep(NEVER);
    assert_eq!(g.back(), "start stock\ndone\n");
}

#[test]
fn tries_are_counted_over_guards() {
    let mut g = Goggles::new("tries");
    g.write("back.fails", "");
    g.start();
    drop(g.receiver(&HDZERO));
    g.wait(|g| g.back() == "start stock\n");
    g.kill();
    let book = g.home("run/core/guard.known");
    let text = fs::read_to_string(&book).unwrap();
    assert!(text.ends_with(" 1 1\n"), "{text}");
    fs::write(&book, text.replace(" 1 1\n", " 1 3\n")).unwrap();
    g.start();
    sleep(Duration::from_secs(40));
    assert_eq!(g.back(), "start stock\n");
}

#[test]
fn a_second_guard_ends() {
    let mut g = Goggles::new("second");
    g.start();
    sleep(Duration::from_millis(500));
    let second = Command::new(CORE)
        .arg("guard")
        .arg(&g.dir)
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!second.success());
    assert!(g.guard.as_mut().unwrap().try_wait().unwrap().is_none());
}

#[test]
fn the_core_starts_it_only_with_its_switch_and_starts_it_again() {
    let mut g = Goggles::new("c");
    let program = g.dir.join("v/bin/tinkerglass_core");
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::create_dir_all(g.dir.join("v/assets")).unwrap();
    fs::copy(CORE, &program).unwrap();
    let core = Command::new(&program)
        .arg(&g.dir)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let core_pid = core.id();
    g.guard = Some(core);
    sleep(Duration::from_secs(3));
    assert_eq!(guards(core_pid), Vec::<u32>::new());
    fs::write(g.home("config/receiver_guard"), "").unwrap();
    g.wait(|_| guards(core_pid).len() == 1);
    let first = guards(core_pid)[0];
    assert!(Command::new("kill")
        .args(["-9", &first.to_string()])
        .status()
        .unwrap()
        .success());
    g.wait(|_| guards(core_pid).iter().any(|p| *p != first));
    fs::remove_file(g.home("config/receiver_guard")).unwrap();
    g.wait(|_| guards(core_pid).is_empty());
    // and with the core it ends
    fs::write(g.home("config/receiver_guard"), "").unwrap();
    g.wait(|_| guards(core_pid).len() == 1);
    let last = guards(core_pid)[0];
    g.kill();
    g.wait(|_| !lives(last));
}

/// The programs that the core started.
fn guards(core: u32) -> Vec<u32> {
    let all = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,stat="])
        .output()
        .unwrap();
    let text = String::from_utf8(all.stdout).unwrap();
    let mine = text.lines().filter_map(|l| {
        let mut words = l.split_whitespace();
        let pid = words.next()?.parse().ok()?;
        let parent: u32 = words.next()?.parse().ok()?;
        (parent == core && !words.next()?.starts_with('Z')).then_some(pid)
    });
    mine.collect()
}

fn lives(pid: u32) -> bool {
    let said = Command::new("ps")
        .args(["-o", "pid=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    !said.stdout.trim_ascii().is_empty()
}

#[test]
fn the_ways_back_are_where_the_guard_looks() {
    // a program that is not there is said, and costs nothing else
    let mut g = Goggles::new("gone");
    fs::remove_dir_all(g.dir.join("vendor")).unwrap();
    g.start();
    drop(g.receiver(&HDZERO));
    let log = g.dir.join("guard.log");
    g.wait(|_| read(&log).contains("is not there"));
    assert!(g.guard.as_mut().unwrap().try_wait().unwrap().is_none());
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_default()
}

// ---- the radio at rest between two receivers (radio_between.h): a death at each step ----

impl Goggles {
    fn note(&self, kind: &Kind) -> PathBuf {
        self.home(kind.folder).join("radio")
    }

    /// The receiver has let go, and nobody is there any more
    fn rests(&self, kind: &Kind) {
        self.service("stopped");
        fs::write(self.note(kind), format!("{BOOT}\nbetween\n")).unwrap();
    }

    fn want(&self, lines: &str) {
        let text = format!("boot={BOOT}\nseq=9\n{lines}");
        self.write("data/tinkerglass/run/radio/want", &text);
    }

    fn once(&mut self) {
        let log = File::options()
            .create(true)
            .append(true)
            .open(self.dir.join("guard.log"))
            .unwrap();
        let mut command = Command::new(CORE);
        command.arg("guard-once").arg(&self.dir);
        self.guard = Some(command.stdin(Stdio::null()).stderr(log).spawn().unwrap());
    }

    fn ends(&mut self, within: Duration) -> bool {
        let end = Instant::now() + within;
        let guard = self.guard.as_mut().unwrap();
        loop {
            if let Some(status) = guard.try_wait().unwrap() {
                return status.success();
            }
            assert!(Instant::now() < end, "it does not end");
            sleep(Duration::from_millis(50));
        }
    }
}

const STOCK: &str = "start stock\ndone\n";

#[test]
fn at_rest_and_nobody_comes() {
    let mut g = Goggles::new("rest");
    g.start();
    g.rests(&HDZERO);
    let began = Instant::now();
    g.wait(|g| g.back().starts_with("start"));
    assert!(began.elapsed() > Duration::from_secs(4), "too early");
    // from here on a receiver that begins sees that the radio is taken
    assert_eq!(read(&g.note(&HDZERO)), format!("{BOOT}\nreturns\n"));
    g.wait(|g| g.back() == STOCK);
    sleep(NEVER);
    assert_eq!(g.back(), STOCK);
}

#[test]
fn at_rest_while_home_names_the_next_one() {
    let mut g = Goggles::new("named");
    g.want("source=none\nup=0\nchannel=\nnext=open_ofdm\n");
    g.start();
    g.rests(&FPVOS);
    g.nothing_happens();
    // it says why it cannot
    g.want("source=open_ofdm\nup=0\nchannel=R1\n");
    g.write(
        "data/tinkerglass/run/radio/why",
        "seq=9\nsource=open_ofdm\nwhy=x\n",
    );
    g.wait(|g| g.back() == STOCK);
}

#[test]
fn the_next_one_dies_with_only_its_lock() {
    let mut g = Goggles::new("lock");
    g.start();
    g.rests(&HDZERO);
    let next = g.take(&FPVOS, FPVOS.lock);
    g.nothing_happens();
    assert_eq!(read(&g.note(&HDZERO)), format!("{BOOT}\nbetween\n"));
    drop(next);
    g.wait(|g| g.back() == STOCK);
    assert!(!g.note(&HDZERO).exists());
}

#[test]
fn the_next_one_dies_right_after_its_note() {
    let mut g = Goggles::new("notes");
    g.start();
    g.rests(&HDZERO);
    drop(g.receiver(&FPVOS));
    // only one way back, of the one that answers for the radio
    g.wait(|g| !g.note(&HDZERO).exists());
    g.wait(|g| g.back() == STOCK);
    assert!(read(&g.dir.join("back.env")).contains("/run/fpvos\n"));
    sleep(NEVER);
    assert_eq!(g.back(), STOCK);
}

#[test]
fn the_guard_dies_between_its_word_and_the_way_back() {
    let mut g = Goggles::new("word");
    g.rests(&ANALOG);
    fs::write(g.note(&ANALOG), format!("{BOOT}\nreturns\n")).unwrap();
    g.start();
    g.wait(|g| g.back().ends_with("done\n"));
    assert!(g.back().starts_with("start serve"));
}

#[test]
fn at_rest_with_an_aircraft_that_may_be_armed() {
    let mut g = Goggles::new("armed");
    g.write("data/tinkerglass/run/radio/flying", "");
    g.start();
    g.rests(&FPVOS);
    g.nothing_happens();
    fs::remove_file(g.home("run/radio/flying")).unwrap();
    g.wait(|g| g.back() == STOCK);
}

#[test]
fn switched_off_in_the_middle() {
    let mut g = Goggles::new("power");
    g.start();
    g.service("stopped");
    for word in ["between", "returns"] {
        fs::write(g.note(&HDZERO), format!("another start\n{word}\n")).unwrap();
        g.nothing_happens();
    }
}

#[test]
fn a_note_that_cannot_be_changed_stops_nothing_when_nobody_can_come() {
    let mut g = Goggles::new("full");
    g.want("source=none\nup=0\nchannel=\n");
    g.rests(&HDZERO);
    fs::set_permissions(g.note(&HDZERO), fs::Permissions::from_mode(0o444)).unwrap();
    g.start();
    g.wait(|g| g.back() == STOCK);
}

/// The receiver's own part began in the same moment: refused beside it, and that was no try
#[test]
fn a_way_back_that_was_refused_is_no_try() {
    let mut g = Goggles::new("both");
    let text = format!("echo start >> '{}/back'; sleep 2; exit 1", g.dir.display());
    g.script(
        "vendor/tinkerglass/current/mods/open_ofdm/bin/open_ofdm_view",
        &text,
    );
    g.start();
    g.rests(&HDZERO);
    g.wait(|g| g.back() == "start\n");
    let own = g.take(&HDZERO, "stock.lock");
    sleep(Duration::from_secs(4));
    drop(own);
    // 5 s and not 30
    g.wait(|g| g.back() == "start\nstart\n");
    let book = read(&g.home("run/core/guard.known"));
    assert!(book.ends_with(" 1 1\n"), "{book}");
}

#[test]
fn after_the_last_session_only_with_the_switch() {
    let mut g = Goggles::new("off");
    g.rests(&HDZERO);
    g.once();
    assert!(g.ends(Duration::from_secs(2)));
    assert_eq!(g.back(), "");
}

#[test]
fn after_the_last_session() {
    let mut g = Goggles::new("once");
    g.write("data/tinkerglass/config/receiver_guard", "");
    g.once();
    assert!(g.ends(Duration::from_secs(2)), "nothing to do");
    g.rests(&HDZERO);
    // the last guard is still ending
    let last = g.held(&g.home("run/core/guard.lock"));
    g.once();
    sleep(Duration::from_secs(7));
    assert_eq!(g.back(), "");
    drop(last);
    assert!(g.ends(Duration::from_secs(20)));
    assert_eq!(g.back(), STOCK);
}

#[test]
fn after_the_last_session_and_a_new_one_begins() {
    let mut g = Goggles::new("new");
    g.write("data/tinkerglass/config/receiver_guard", "");
    g.rests(&HDZERO);
    g.once();
    sleep(Duration::from_secs(2));
    let _core = g.held(&g.home("run/core/core.lock"));
    assert!(g.ends(Duration::from_secs(3)));
    assert_eq!(g.back(), "");
}

#[test]
fn the_way_back_fails_each_time() {
    let mut g = Goggles::new("fails");
    g.write("data/tinkerglass/config/receiver_guard", "");
    g.write("back.fails", "");
    g.rests(&HDZERO);
    g.once();
    assert!(g.ends(Duration::from_secs(120)));
    assert_eq!(g.back(), "start stock\n".repeat(3));
    assert_eq!(read(&g.home("run/radio/lost")), format!("boot={BOOT}\n"));
    // it is the receiver that answers for the radio, so nobody is told that it is free
    assert_eq!(read(&g.note(&HDZERO)), format!("{BOOT}\nreturns\n"));
}
