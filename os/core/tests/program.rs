//! The program, over its socket.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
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
        let dir = std::env::temp_dir().join(format!("{name}{}", std::process::id()));
        for folder in ["v/bin", "v/assets", "data/tinkerglass/log"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        fs::copy(CORE, dir.join("v/bin/tinkerglass_core")).unwrap();
        fs::copy(PACK, dir.join("v/bin/tinkerglass_plugins")).unwrap();
        for id in ["good", "net", "drop", "refuses", "changes"] {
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

#[test]
fn after_a_crash_nothing_runs_and_nothing_starts() {
    let mut g = Goggles::new("b");
    let mut c = g.connect();
    // without the number of a system start, as on a Mac, the core cannot tell a crash from one (power_on.rs)
    let told_apart = std::path::Path::new("/proc/sys/kernel/random/boot_id").exists();
    let at_power_on = if told_apart { "1" } else { "0" };
    c.ask(&format!("power_on\tgood\t{at_power_on}"));
    c.ask("on\tgood");
    c.until("good", "phase", "on");
    g.crash();
    let mut rest = vec![];
    assert!(
        c.from.read_to_end(&mut rest).is_ok(),
        "Home sees that it is gone"
    );
    let state = g.connect().state("good");
    assert_eq!(
        (&state["phase"][0], &state["power_on"][0]),
        (&"off".into(), &at_power_on.into())
    );
    sleep(Duration::from_millis(500));
    let ours = g.dir.join("v/bin/tinkerglass_plugins");
    let all = Command::new("ps").args(["-eo", "args"]).output().unwrap();
    assert!(!String::from_utf8_lossy(&all.stdout).contains(ours.to_str().unwrap()));
}

#[test]
#[cfg(target_os = "linux")]
fn at_power_on_it_starts_what_the_user_wants_unless_that_ended_badly() {
    let mut g = Goggles::new("c");
    let mut c = g.connect();
    c.ask("power_on\tdrop\t1");
    assert_eq!(c.ask("power_on\tdrop\tyes"), "no Invalid value");
    let note = g.home("data/core/power_on");
    for (before, phase) in [
        ("another fine\n", "on"),
        ("another trying\n", "failed"),
        ("another fine\n", "on"),
    ] {
        assert!(g.stop());
        fs::write(&note, before).unwrap();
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
    g.connect().ask("power_on\tdrop\t1");
    assert!(g.stop());
    let note = g.home("data/core/power_on");
    fs::write(&note, "another fine\n").unwrap();
    for folder in ["config", "run/display"] {
        fs::create_dir_all(g.home(folder)).unwrap();
    }
    fs::write(g.home("config/home.conf"), "start_fast=1\n").unwrap();
    g.again();
    let mut c = g.connect();
    sleep(Duration::from_millis(1500));
    assert_eq!(c.state("drop")["phase"], ["off"]);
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
