//! The program, over its socket.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};

const CORE: &str = env!("CARGO_BIN_EXE_tinkerglass_core");
const PACK: &str = env!("CARGO_BIN_EXE_test-plugins");
const SOON: Duration = Duration::from_secs(15);

/// The lines of one service, or of one setting: word and the rest.
type State = BTreeMap<String, Vec<String>>;

struct Goggles {
    dir: PathBuf,
    core: Child,
}

impl Goggles {
    /// `name` is short: the path of a socket may have 103 letters. So not in the build's folder either, which may be deep.
    fn new(name: &str) -> Self {
        // the same name in two tests at once: one writes the program that the other starts
        static NUMBER: AtomicU32 = AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("{name}{}-{number}", std::process::id()));
        for folder in ["v/bin", "v/assets", "data/tinkerglass/log"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::copy(CORE, dir.join("v/bin/tinkerglass_core")).unwrap();
        fs::copy(PACK, dir.join("v/bin/tinkerglass_plugins")).unwrap();
        for id in ["good", "net", "drop", "refuses", "changes", "guard"] {
            let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
            fs::write(dir.join(format!("v/assets/{id}.json")), info.stdout).unwrap();
        }
        let core = Self::run(&dir);
        Goggles { dir, core }
    }
    fn run(dir: &PathBuf) -> Child {
        let mut command = Command::new(dir.join("v/bin/tinkerglass_core"));
        command.arg(dir).stdin(Stdio::null()).stderr(Stdio::null());
        command.spawn().unwrap()
    }
    fn home(&self, path: &str) -> PathBuf {
        self.dir.join("data/tinkerglass").join(path)
    }
    fn connect(&self) -> Client {
        let end = Instant::now() + SOON;
        loop {
            match UnixStream::connect(self.home("run/core/core.sock")) {
                Ok(stream) => return Client::new(stream),
                Err(e) => assert!(Instant::now() < end, "{e}: {}", self.log()),
            }
            sleep(Duration::from_millis(10));
        }
    }
    fn log(&self) -> String {
        fs::read_to_string(self.home("log/tinkerglass.log")).unwrap_or_default()
    }
    /// As tgd does after its end
    fn again(&mut self) {
        self.core.wait().unwrap();
        self.core = Self::run(&self.dir);
    }
    fn crash(&mut self) {
        self.core.kill().unwrap();
        self.again();
    }
    fn stop(&mut self) -> bool {
        let pid = self.core.id().to_string();
        Command::new("kill").arg(pid).status().unwrap();
        self.core.wait().unwrap().success()
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = self.core.kill();
        let _ = self.core.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

struct Client {
    to: UnixStream,
    from: BufReader<UnixStream>,
    number: u32,
}

impl Client {
    fn new(to: UnixStream) -> Self {
        to.set_read_timeout(Some(SOON)).unwrap();
        let mut from = BufReader::new(to.try_clone().unwrap());
        let mut hello = String::new();
        from.read_line(&mut hello).unwrap();
        assert_eq!(hello, "tg-core\t1\n");
        Client {
            to,
            from,
            number: 0,
        }
    }
    fn line(&mut self) -> String {
        let mut line = String::new();
        assert!(self.from.read_line(&mut line).unwrap() > 0, "it closed");
        line.trim_end_matches('\n').into()
    }
    /// The answer, without its number.
    fn ask(&mut self, what: &str) -> String {
        self.number += 1;
        let number = self.number.to_string();
        writeln!(self.to, "{number}\t{what}").unwrap();
        loop {
            let line = self.line();
            let fields: Vec<_> = line.splitn(3, '\t').collect();
            if matches!(fields[0], "ok" | "no") && fields[1] == number {
                return [&[fields[0]], &fields[2..]].concat().join(" ");
            }
        }
    }
    /// Of a service, in the next whole state.
    fn state(&mut self, id: &str) -> State {
        while self.line() != "state" {}
        let (mut all, mut here) = (State::new(), false);
        loop {
            let line = self.line();
            let (word, rest) = line.split_once('\t').unwrap_or((&line, ""));
            match word {
                "end" => return all,
                "service" => here = rest.starts_with(&format!("{id}\t")),
                _ if here => all.entry(word.into()).or_default().push(rest.into()),
                _ => {}
            }
        }
    }
    fn until(&mut self, id: &str, word: &str, value: &str) -> State {
        let end = Instant::now() + SOON;
        loop {
            let state = self.state(id);
            if state.get(word).is_some_and(|v| v[0] == value) {
                return state;
            }
            assert!(Instant::now() < end, "not {word} {value}: {state:?}");
        }
    }
}

#[test]
fn it_shows_everything_and_does_what_it_is_asked() {
    let g = Goggles::new("a");
    let mut c = g.connect();
    let state = c.until("good", "phase", "off");
    assert_eq!(state["setting"], ["mode\tchoice\tMode", "key\tsecret\tKey"]);
    assert_eq!(state["choice"], ["a", "b"]);
    assert_eq!(state["value"], ["a", ""]);
    assert_eq!(state["power_on"], ["0"]);
    assert_eq!(c.ask("set\tgood\tmode\tz"), "no Invalid value");
    assert_eq!(c.ask("set\tgood\tnone\tz"), "no Unknown setting");
    assert_eq!(c.ask("on\tnobody"), "no Not installed");
    assert_eq!(c.ask("dance\tgood"), "no Unknown");
    assert_eq!(c.ask("press\tgood\trow"), "no Off");
    writeln!(c.to, "a line from a newer Home\twith\tfields").unwrap();
    assert_eq!(c.ask("set\tgood\tkey\tver\ty secret"), "ok");
    assert_eq!(c.state("good")["value"], ["a", "set"]);
    assert_eq!(c.ask("on\tgood\tand a field from a newer Home"), "ok");
    let state = c.until("good", "status", "good\tmode a\t");
    assert_eq!(
        (&state["note"][0], &state["row"][0]),
        (&"note".into(), &"row\t".into())
    );
    assert_eq!(c.ask("press\tgood\trow"), "ok");
    c.until("good", "status", "warning\tpressed row\t");
    assert_eq!(c.ask("press\tgood\tfail"), "ok");
    assert_eq!(c.until("good", "phase", "failed")["why"], ["No signal"]);
    assert_eq!(c.ask("set\tgood\tkey\t"), "ok");
    assert_eq!(c.state("good")["value"], ["a", ""]);
    for line in [
        "I good: starting",
        "I good: on",
        "W good: failed: No signal",
    ] {
        let (level, text) = line.split_once(' ').unwrap();
        let end = Instant::now() + SOON;
        let is =
            |l: &str| l.contains(&format!("Z {level} core[")) && l.ends_with(&format!("] {text}"));
        while !g.log().lines().any(is) {
            assert!(Instant::now() < end, "not in the log: {line}\n{}", g.log());
            sleep(Duration::from_millis(10));
        }
    }
    assert!(!g.log().contains("secret"), "{}", g.log());
    let modes = ["run/core/core.sock", "run/core", "data/core/choices.json"]
        .map(|p| fs::metadata(g.home(p)).unwrap().permissions().mode() & 0o777);
    assert_eq!(modes, [0o600, 0o700, 0o600]);
}

/// As after another power-on
#[cfg(target_os = "linux")]
fn powered_on(g: &Goggles, note: &str) {
    fs::write(g.home("data/core/power_on"), note).unwrap();
    let now = g.home("data/core/now.json");
    let text = fs::read_to_string(&now).unwrap();
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    assert!(text.contains(boot.trim()));
    fs::write(&now, text.replace(boot.trim(), "another")).unwrap();
}

/// The note says "trying" until the core has run for a minute.
#[cfg(target_os = "linux")]
fn lasted(g: &Goggles) {
    let note = g.home("data/core/power_on");
    let text = fs::read_to_string(&note).unwrap();
    fs::write(&note, text.replace(" trying", " fine")).unwrap();
}

/// Until what is on is on the storage.
#[cfg(target_os = "linux")]
fn kept(g: &Goggles, on: &str) {
    let end = Instant::now() + SOON;
    let file = g.home("data/core/now.json");
    while !fs::read_to_string(&file).unwrap_or_default().contains(on) {
        assert!(
            Instant::now() < end,
            "not kept: {on}, {:?}",
            fs::read_to_string(&file)
        );
        sleep(Duration::from_millis(10));
    }
}

#[test]
#[cfg(target_os = "linux")]
fn after_an_end_in_good_order_all_that_was_on_comes_back_and_nothing_else() {
    let mut g = Goggles::new("m");
    let mut c = g.connect();
    // with Auto-start and switched off by hand; without Auto-start and switched on by hand; failed
    for id in ["good", "guard"] {
        c.ask(&format!("power_on\t{id}\t1"));
        c.ask(&format!("on\t{id}"));
        g.connect().until(id, "phase", "on");
    }
    c.ask("off\tgood");
    c.ask("on\tdrop");
    c.ask("on\trefuses");
    g.connect().until("drop", "phase", "on");
    g.connect().until("refuses", "phase", "failed");
    for _ in 0..3 {
        assert!(g.stop());
        g.again();
        for id in ["guard", "net", "drop"] {
            g.connect().until(id, "phase", "on");
        }
        g.connect().until("refuses", "phase", "failed");
        assert_eq!(
            (
                &*g.connect().state("good")["phase"][0],
                &*g.connect().state("changes")["phase"][0]
            ),
            ("off", "off")
        );
    }
    let log = g.log();
    for line in [
        "after an end in good order",
        "] starts: drop, guard, net, refuses",
        "] was off, stays off: changes, good",
    ] {
        assert!(log.contains(line), "{line}\n{log}");
    }
    // the network off by hand, the filter stays
    let mut c = g.connect();
    c.ask("off\tnet");
    g.connect().until("net", "phase", "off");
    assert!(g.stop());
    g.again();
    let mut c = g.connect();
    g.connect().until("guard", "phase", "on");
    g.connect().until("drop", "status", "quiet\tWi-Fi off\t");
    assert_eq!(g.connect().state("net")["phase"], ["off"]);
    c.ask("on\tnet");
    g.connect().until("drop", "phase", "on");
}

#[test]
#[cfg(target_os = "linux")]
fn after_a_crash_they_come_back_once_and_then_say_why_not() {
    let mut g = Goggles::new("b");
    let mut c = g.connect();
    c.ask("power_on\tguard\t1");
    c.ask("on\tdrop");
    c.until("drop", "phase", "on");
    kept(&g, "\"net\"");
    g.crash();
    let mut rest = vec![];
    assert!(
        c.from.read_to_end(&mut rest).is_ok(),
        "Home sees that it is gone"
    );
    let mut c = g.connect();
    c.until("drop", "phase", "on");
    assert_eq!(c.state("good")["phase"], ["off"]);
    lasted(&g);
    for _ in 0..2 {
        g.crash();
        let mut c = g.connect();
        for id in ["guard", "net", "drop"] {
            let state = g.connect().until(id, "phase", "failed");
            assert_eq!(state["why"], ["Not started: crash"]);
        }
        assert_eq!(c.state("good")["phase"], ["off"]);
        sleep(Duration::from_millis(500));
        let ours = g.dir.join("v/bin/tinkerglass_plugins");
        let all = Command::new("ps").args(["-eo", "args"]).output().unwrap();
        assert!(!String::from_utf8_lossy(&all.stdout).contains(ours.to_str().unwrap()));
        assert!(
            g.log()
                .contains("does not start: drop, guard, net (Not started: crash)"),
            "{}",
            g.log()
        );
    }
    // one press, and what it needs, the filter first
    let mut c = g.connect();
    c.ask("on\tdrop");
    c.until("drop", "phase", "on");
    assert_eq!(c.state("guard")["phase"], ["on"]);
}

#[test]
#[cfg(target_os = "linux")]
fn a_crash_in_the_first_minute_brings_nothing_back() {
    let mut g = Goggles::new("i");
    g.connect().ask("power_on\tgood\t1");
    assert!(g.stop());
    powered_on(&g, "another fine\n");
    g.again();
    g.connect().until("good", "phase", "on");
    g.crash();
    assert_eq!(
        g.connect().until("good", "phase", "failed")["why"],
        ["Not started: crash"]
    );
    // and that was no power loss
    fs::remove_file(g.home("data/core/now.json")).unwrap();
    let note = fs::read_to_string(g.home("data/core/power_on")).unwrap();
    assert!(note.ends_with(" fine\n"), "{note}");
}

#[test]
#[cfg(target_os = "linux")]
fn a_crash_of_the_screen_counts_as_one() {
    let mut g = Goggles::new("j");
    let mut c = g.connect();
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    fs::create_dir_all(g.home("state")).unwrap();
    for (crash, phase) in [("first", "on"), ("first", "on"), ("second", "failed")] {
        assert!(g.stop());
        fs::write(g.home("state/last_crash"), crash).unwrap();
        g.again();
        g.connect().until("good", "phase", phase);
    }
}

/// After a load over a version that did not write what is on
#[test]
#[cfg(target_os = "linux")]
fn after_an_older_version_auto_start_counts() {
    let mut g = Goggles::new("k");
    let mut c = g.connect();
    c.ask("power_on\tnet\t1");
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    assert!(g.stop());
    fs::remove_file(g.home("data/core/now.json")).unwrap();
    g.again();
    let mut c = g.connect();
    c.until("net", "phase", "on");
    assert_eq!(c.state("good")["phase"], ["off"]);
}

/// The core forgets with its end that it was by hand
#[test]
#[cfg(target_os = "linux")]
fn a_filter_switched_off_by_hand_stays_off_after_a_restart_and_with_the_network() {
    let mut g = Goggles::new("p");
    let mut c = g.connect();
    c.ask("power_on\tguard\t1");
    c.ask("on\tguard");
    c.until("guard", "phase", "on");
    c.ask("off\tguard");
    c.until("guard", "phase", "off");
    assert!(g.stop());
    g.again();
    g.connect().ask("on\tnet");
    g.connect().until("net", "phase", "on");
    assert_eq!(g.connect().state("guard")["phase"], ["off"]);
}

/// Without the count a crash could go round
#[test]
#[cfg(target_os = "linux")]
fn nothing_starts_when_that_cannot_be_kept() {
    let mut g = Goggles::new("q");
    g.connect().ask("power_on\tgood\t1");
    assert!(g.stop());
    let now = g.home("data/core/now.json");
    fs::remove_file(&now).unwrap();
    // a folder in its place: it cannot be written
    fs::create_dir(&now).unwrap();
    g.again();
    let state = g.connect().until("good", "phase", "failed");
    assert_eq!(state["why"], ["Not started: storage full"]);
    g.connect().ask("on\tgood");
    g.connect().until("good", "phase", "on");
}

#[test]
#[cfg(target_os = "linux")]
fn one_switched_off_by_hand_is_not_new_when_it_is_installed_again() {
    let mut g = Goggles::new("r");
    let mut c = g.connect();
    c.ask("power_on\tgood\t1");
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    c.ask("off\tgood");
    c.until("good", "phase", "off");
    let (there, away) = (g.dir.join("v/assets/good.json"), g.dir.join("good.json"));
    assert!(g.stop());
    fs::rename(&there, &away).unwrap();
    g.again();
    g.connect();
    assert!(g.stop());
    fs::rename(&away, &there).unwrap();
    g.again();
    g.connect().ask("on\tnet");
    g.connect().until("net", "phase", "on");
    assert_eq!(g.connect().state("good")["phase"], ["off"]);
}

/// Plugins switched off and on again: the service was not there in between
#[test]
#[cfg(target_os = "linux")]
fn one_that_was_not_installed_for_a_while_comes_back() {
    let mut g = Goggles::new("l");
    let mut c = g.connect();
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    let (there, away) = (g.dir.join("v/assets/good.json"), g.dir.join("good.json"));
    assert!(g.stop());
    fs::rename(&there, &away).unwrap();
    g.again();
    g.connect().ask("on\tnet");
    kept(&g, "\"net\"");
    assert!(g.stop());
    fs::rename(&away, &there).unwrap();
    g.again();
    let mut c = g.connect();
    c.until("good", "phase", "on");
    g.connect().until("net", "phase", "on");
}

#[test]
#[cfg(target_os = "linux")]
fn at_power_on_it_starts_what_the_user_wants_unless_that_ended_badly() {
    let mut g = Goggles::new("c");
    let mut c = g.connect();
    c.ask("power_on\tnet\t1");
    c.ask("power_on\tdrop\t1");
    assert_eq!(c.ask("power_on\tdrop\tyes"), "no Invalid value");
    let note = g.home("data/core/power_on");
    for (before, phase) in [
        ("another fine\n", "on"),
        ("another trying\n", "failed"),
        ("another fine\n", "on"),
    ] {
        assert!(g.stop());
        powered_on(&g, before);
        g.again();
        g.connect().until("drop", "phase", phase);
        let how = if phase == "on" { "trying" } else { "fine" };
        assert!(fs::read_to_string(&note)
            .unwrap()
            .ends_with(&format!(" {how}\n")));
    }
    assert!(g.stop());
    assert!(
        fs::read_to_string(&note).unwrap().ends_with(" fine\n"),
        "an orderly end is not a crash"
    );
}

#[test]
#[cfg(target_os = "linux")]
fn with_a_fast_start_the_services_wait_for_home() {
    let mut g = Goggles::new("f");
    g.connect().ask("power_on\tnet\t1");
    g.connect().ask("power_on\tdrop\t1");
    assert!(g.stop());
    let note = g.home("data/core/power_on");
    powered_on(&g, "another fine\n");
    for folder in ["config", "run/display"] {
        fs::create_dir_all(g.home(folder)).unwrap();
    }
    fs::write(g.home("config/home.conf"), "start_fast=1\n").unwrap();
    g.again();
    let mut c = g.connect();
    sleep(Duration::from_millis(1500));
    let state = c.state("drop");
    assert_eq!(
        (&*state["phase"][0], &*state["status"][0]),
        ("waiting", "quiet\tQueued\t")
    );
    assert_eq!(
        fs::read_to_string(&note).unwrap(),
        "another fine\n",
        "nothing was tried yet"
    );
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    fs::write(
        g.home("run/display/at_start"),
        format!("{} 7\n", boot.trim()),
    )
    .unwrap();
    c.until("drop", "phase", "on");
    assert!(fs::read_to_string(&note).unwrap().ends_with(" trying\n"));
}

/// A load right after power-on, before Home was there
#[test]
#[cfg(target_os = "linux")]
fn what_the_user_did_while_the_services_wait_is_kept() {
    let mut g = Goggles::new("n");
    g.connect().ask("power_on\tgood\t1");
    assert!(g.stop());
    fs::create_dir_all(g.home("config")).unwrap();
    fs::write(g.home("config/home.conf"), "start_fast=1\n").unwrap();
    powered_on(&g, "another fine\n");
    g.again();
    let mut c = g.connect();
    c.until("good", "phase", "waiting");
    c.ask("off\tgood");
    c.ask("on\tnet");
    c.until("net", "phase", "on");
    assert!(g.stop());
    fs::remove_file(g.home("config/home.conf")).unwrap();
    g.again();
    g.connect().until("net", "phase", "on");
    assert_eq!(g.connect().state("good")["phase"], ["off"]);
}

/// All of the package are known before the first one starts
#[test]
#[cfg(target_os = "linux")]
fn nothing_starts_before_all_are_known() {
    let mut g = Goggles::new("o");
    for id in ["good", "net", "drop", "guard"] {
        g.connect().ask(&format!("power_on\t{id}\t1"));
    }
    assert!(g.stop());
    fs::remove_file(g.home("log/tinkerglass.log")).unwrap();
    powered_on(&g, "another fine\n");
    g.again();
    g.connect().until("drop", "phase", "on");
    let log = g.log();
    let at = |what: &str| log.find(what).unwrap_or_else(|| panic!("{what}\n{log}"));
    assert!(at("ready: 6 services") < at(": starting"), "{log}");
    assert!(at("guard: on") < at("net: starting"), "{log}");
}

/// As Betaflight setup, which was in earlier versions
#[test]
#[cfg(target_os = "linux")]
fn what_was_kept_of_a_service_that_is_gone_disturbs_nothing() {
    let mut g = Goggles::new("g");
    g.connect();
    assert!(g.stop());
    let choices = r#"{"at_power_on":["betaflight","drop","net"],"settings":{"betaflight":{"craft_name":"Kestrel"}}}"#;
    fs::write(g.home("data/core/choices.json"), choices).unwrap();
    powered_on(&g, "another fine\n");
    g.again();
    let mut c = g.connect();
    c.until("drop", "phase", "on");
    assert_eq!(c.state("betaflight"), State::new(), "no row");
    assert_eq!(c.ask("on\tbetaflight"), "no Not installed");
    sleep(Duration::from_secs(1));
    assert!(!g.log().contains("betaflight"), "{}", g.log());
    // for the version that has it again
    assert_eq!(c.ask("set\tgood\tmode\tb"), "ok");
    let kept = fs::read_to_string(g.home("data/core/choices.json")).unwrap();
    assert!(kept.contains("Kestrel"), "{kept}");
}

#[test]
fn there_is_only_one() {
    let g = Goggles::new("d");
    g.connect();
    assert!(!Goggles::run(&g.dir).wait().unwrap().success());
    assert!(g.log().contains("another core is running"));
    g.connect();
}

#[test]
fn a_program_that_does_not_read_holds_up_nobody() {
    let g = Goggles::new("e");
    let (mut lazy, mut c) = (g.connect(), g.connect());
    c.ask("on\tgood");
    let closed = Instant::now() + Duration::from_secs(40);
    let mut n = 0;
    // each answer makes a new state, five a second at most, until the lazy one's side is full
    lazy.to.set_nonblocking(true).unwrap();
    while lazy.to.write_all(b"1\tset\tgood\tmode\ta\n").is_ok() {
        n += 1;
        let t = Instant::now();
        assert_eq!(c.ask("set\tgood\tmode\tb"), "ok");
        assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
        assert!(
            Instant::now() < closed,
            "{n} requests, and it is still connected"
        );
    }
}

#[test]
fn it_ends_in_time_and_writes_a_log_as_tinkerglass_does() {
    let mut g = Goggles::new("f");
    let mut c = g.connect();
    c.ask("on\tnet");
    c.until("net", "phase", "on");
    let t = Instant::now();
    assert!(g.stop());
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
    let log = g.log();
    let last = log.lines().last().unwrap();
    assert!(
        last.ends_with("] stopped") && last.contains("Z I core["),
        "{last}"
    );
}

#[test]
fn a_plugin_cannot_fill_the_log_and_is_heard_to_the_end() {
    let mut g = Goggles::new("g");
    let mut c = g.connect();
    let logged = |g: &Goggles, what: &str| {
        let end = Instant::now() + SOON;
        while !g.log().contains(what) {
            assert!(Instant::now() < end, "not in the log: {what}\n{}", g.log());
            sleep(Duration::from_millis(10));
        }
    };
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    c.ask("press\tgood\tshout");
    logged(&g, "] good: shouted 0\n");
    c.ask("off\tgood");
    c.until("good", "phase", "off");
    let log = g.log();
    assert!(log.lines().count() < 200, "{} lines", log.lines().count());
    assert!(log.contains("lines left out"), "{log}");

    // without the core it writes itself
    assert!(g.stop());
    fs::remove_file(g.home("log/tinkerglass.log")).unwrap();
    g.again();
    let mut c = g.connect();
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    g.crash();
    logged(&g, "\ncleared up\n");
}

#[test]
fn clearing_up_after_a_plugin_cannot_fill_the_log() {
    let g = Goggles::new("h");
    let mut c = g.connect();
    c.ask("on\tchanges");
    c.until("changes", "phase", "on");
    fs::write(g.home("run/changes/loud"), "").unwrap();
    c.ask("press\tchanges\tcrash");
    let end = Instant::now() + SOON;
    while !g.log().contains("changes: cleared up after it") {
        assert!(Instant::now() < end, "{}", g.log());
        sleep(Duration::from_millis(10));
    }
    let log = g.log();
    assert!(log.contains("] changes: clearing 0\n"), "{log}");
    assert!(log.lines().count() < 200, "{} lines", log.lines().count());
}

/// The first start of all, and nothing can be written into data/: everything runs, and what is to be kept is kept once
/// there is room
#[test]
fn it_starts_on_a_full_storage() {
    let mut goggles = Goggles::new("full");
    goggles.connect();
    assert!(goggles.stop());
    let data = goggles.home("data");
    fs::remove_dir_all(&data).unwrap();
    fs::create_dir(&data).unwrap();
    let takes = |mode| fs::set_permissions(&data, fs::Permissions::from_mode(mode)).unwrap();
    takes(0o500); // as with a full storage: no new folder
    fs::remove_file(goggles.home("log/tinkerglass.log")).unwrap();
    goggles.again();
    goggles.connect();
    sleep(Duration::from_millis(500));
    assert!(
        goggles.core.try_wait().unwrap().is_none(),
        "{}",
        goggles.log()
    );
    assert_eq!(goggles.log().matches("nothing can be saved yet").count(), 1);
    takes(0o700);
    let end = Instant::now() + SOON;
    while !goggles.home("data/core/choices.json").exists() {
        assert!(Instant::now() < end, "{}", goggles.log());
        sleep(Duration::from_millis(50));
    }
}

#[test]
fn the_login_is_set_and_never_told() {
    let g = Goggles::new("l");
    let mut c = g.connect();
    let lines = |c: &mut Client| {
        while c.line() != "state" {}
        [c.line(), c.line()]
    };
    assert_eq!(lines(&mut c), ["login\tuser\tgoggles", "login\tpassword\t"]);
    assert_eq!(c.ask("set\tgoggles\tuser\tmia"), "ok");
    assert_eq!(c.ask("set\tgoggles\tpassword\tmade-up-1"), "ok");
    let end = Instant::now() + SOON;
    while lines(&mut c) != ["login\tuser\tmia", "login\tpassword\tset"] {
        assert!(Instant::now() < end);
    }
    let why = "no Password: 8 to 63 letters, digits and symbols";
    assert_eq!(c.ask("set\tgoggles\tpassword\tshort"), why);
    assert_eq!(c.ask("on\tgoggles"), "no Not installed");
    assert!(!g.log().contains("made-up-1"));
}
