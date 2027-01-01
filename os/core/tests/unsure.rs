//! Choices that are damaged or cannot be read: what opens something is closed, nothing of it is lost for good without a copy, and nothing
//! starts by itself. All names and passwords are made up.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant};
use std::{env, fs};

use tg_core::{Limits, Phase, Places, Supervisor};
use tg_plugin::login;

const PACK: &str = env!("CARGO_BIN_EXE_test-plugins");
const SOON: Duration = Duration::from_secs(20);
const LOST: &str = "Wi-Fi networks lost: settings damaged";
const UNREADABLE: &str = "Not started: settings unreadable";

/// "a" is delivered and open here, "b" is closed. "good" had it closed, "net" open.
fn chosen() -> String {
    let of = format!(r#""{}":{{"{}":"made-up-1"}}"#, login::ID, login::PASSWORD);
    let settings = format!(r#""good":{{"mode":"b","key":"made-up-2"}},"net":{{"mode":"a"}},{of}"#);
    format!(r#"{{"at_power_on":["good","net"],"settings":{{{settings}}}}}"#)
}

fn damaged() -> Vec<String> {
    let whole = chosen();
    vec![
        "\0".repeat(whole.len()),
        whole[..whole.len() / 2].into(),
        String::new(),
        "null".into(),
        whole.replace(r#""a""#, r#"{"made-up-3":1}"#),
        whole.replace(r#"["good","net"]"#, r#""made-up-3""#),
        format!("{whole}\0\0\0"),
    ]
}

fn folder(name: &str) -> PathBuf {
    static NUMBER: AtomicU32 = AtomicU32::new(0);
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    env::temp_dir().join(format!("{name}{}-{number}", std::process::id()))
}

/// The infos of the test's plugins. The first two have a setting that opens something.
fn infos(to: &Path) {
    fs::create_dir_all(to).unwrap();
    for id in ["good", "net", "guard", "drop"] {
        let info = Command::new(PACK).args([id, "--info"]).output().unwrap();
        let mut info: serde_json::Value = serde_json::from_slice(&info.stdout).unwrap();
        if id == "good" {
            info["settings"][0]["unsure"] = "b".into();
        }
        if id == "net" {
            let mode = tg_plugin::Setting::choice("mode", "Mode", &["a", "b"]).unsure("b");
            info["settings"] = serde_json::json!([mode]);
        }
        fs::write(to.join(format!("{id}.json")), info.to_string()).unwrap();
    }
}

fn set_mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

fn mode_of(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

struct Bench {
    dir: PathBuf,
    core: Supervisor,
}

impl Bench {
    /// `None`: there is no file.
    fn new(choices: Option<&str>) -> Self {
        let dir = folder("u");
        infos(&dir.join("plugins"));
        if let Some(text) = choices {
            fs::write(dir.join("choices.json"), text).unwrap();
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
        Supervisor::open(places, Limits::default()).unwrap()
    }
    fn again(&mut self) {
        self.core.shut_down(Duration::from_secs(2));
        self.core = Self::open(&self.dir);
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }
    /// Of the choices, in order.
    fn names(&self) -> Vec<String> {
        let all = fs::read_dir(&self.dir).unwrap();
        let all = all.map(|f| f.unwrap().file_name().into_string().unwrap());
        let mut all: Vec<String> = all.filter(|name| name.starts_with("cho")).collect();
        all.sort();
        all
    }
    fn mode(&self, id: &str) -> String {
        self.core.settings(id)["mode"].clone()
    }
    fn phase(&self, id: &str) -> Phase {
        let mut all = self.core.view();
        all.find(|p| p.id == id).unwrap().phase.clone()
    }
    fn text(&self, id: &str) -> String {
        let mut all = self.core.view();
        all.find(|p| p.id == id).unwrap().status.text.clone()
    }
    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + SOON;
        while !done(self) {
            assert!(Instant::now() < end, "not {what}");
            self.core.step();
            sleep(Duration::from_millis(5));
        }
    }
    fn wait(&mut self, time: Duration) {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.core.step();
            sleep(Duration::from_millis(5));
        }
    }
    fn auto(&self) -> Vec<&str> {
        self.core.at_power_on().iter().map(String::as_str).collect()
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn damaged_ones_are_closed_at_once_and_stay_so() {
    for text in damaged() {
        let mut b = Bench::new(Some(&text));
        for _ in 0..2 {
            assert_eq!((&*b.mode("good"), &*b.mode("net")), ("b", "b"), "{text:?}");
            assert_eq!(b.auto(), ["guard"], "who watches over the network");
            assert!(!b.core.is_new() && !b.core.login().1);
            assert_eq!(b.text("net"), LOST);
            let kept = fs::read_to_string(b.file("choices.json")).unwrap();
            assert!(serde_json::from_str::<serde_json::Value>(&kept).unwrap()["lost"] == true);
            assert_eq!(fs::read_to_string(b.file("choices.broken")).unwrap(), text);
            let modes = ["choices.json", "choices.broken"].map(|f| mode_of(&b.file(f)));
            assert_eq!(modes, [0o600; 2]);
            assert!(!b.file("choices.broken2").exists(), "one copy of one");
            // also with the change of another setting
            b.core.set("good", "mode", "b").unwrap();
            b.again();
        }
        // not by itself, whoever asks for it
        b.core.queue(&["net".to_string()].into());
        b.core.start_queued();
        b.wait(Duration::from_millis(300));
        assert_eq!((b.phase("net"), &*b.text("net")), (Phase::Off, LOST));
        b.core.switch("net", true);
        b.until("on by hand", |b| b.phase("net") == Phase::On);
        // chosen anew
        b.core.set("net", "mode", "a").unwrap();
        b.again();
        assert_eq!((&*b.mode("net"), &*b.text("net")), ("a", ""));
        assert_eq!(b.mode("good"), "b");
    }
}

#[test]
fn only_the_two_newest_copies_are_kept() {
    let mut b = Bench::new(Some("first"));
    for text in ["second", "third"] {
        fs::write(b.file("choices.json"), text).unwrap();
        b.core = Bench::open(&b.dir);
    }
    let copies = ["choices.broken", "choices.broken2"];
    assert_eq!(
        copies.map(|f| fs::read_to_string(b.file(f)).unwrap()),
        ["third", "second"]
    );
    let all = fs::read_dir(&b.dir)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap());
    assert_eq!(all.filter(|name| name.starts_with("choices")).count(), 3);
}

#[test]
fn without_a_file_but_with_a_copy_it_was_damaged() {
    let mut b = Bench::new(None);
    assert!(b.core.is_new());
    assert_eq!(
        (&*b.mode("good"), &*b.text("net")),
        ("a", ""),
        "new: as delivered"
    );
    fs::write(b.file("choices.broken"), "x").unwrap();
    b.again();
    assert!(!b.core.is_new());
    assert_eq!((&*b.mode("good"), &*b.text("net")), ("b", LOST));
}

#[test]
fn one_that_is_gone_from_goggles_in_use_was_damaged_too() {
    // of an earlier version: only the file and the notes of the core's starts. Or saved here for the first time
    for from_before in [true, false] {
        let mut b = Bench::new(from_before.then(chosen).as_deref());
        if !from_before {
            b.core.keep_all().unwrap();
        }
        fs::remove_file(b.file("choices.json")).unwrap();
        b.again();
        assert_eq!(
            (b.core.is_new(), &*b.mode("good"), &*b.text("net")),
            (false, "b", LOST),
            "{from_before}"
        );
    }
    let b = Bench::new(None);
    std::os::unix::fs::symlink(b.dir.join("nowhere"), b.file("choices.json")).unwrap();
    assert!(!Bench::open(&b.dir).is_new());
    assert!(b.file("choices.json").exists(), "a whole one in its place");
}

/// The services run on what the core has read: nothing of it changes with the file, also for one that starts anew
#[test]
fn what_runs_keeps_what_was_surely_read() {
    let whole = chosen().replace(r#""mode":"b""#, r#""mode":"a""#);
    for how in ["gone", "zeros", "unreadable", "without a line"] {
        let mut b = Bench::new(Some(&whole));
        let file = b.file("choices.json");
        b.core.switch("net", true);
        b.core.switch("good", true);
        b.until("on", |b| {
            b.text("good") == "mode a" && b.phase("net") == Phase::On
        });
        match how {
            "gone" => fs::remove_file(&file).unwrap(),
            "zeros" => fs::write(&file, "\0\0\0").unwrap(),
            "unreadable" => set_mode(&file, 0),
            _ => fs::write(&file, r#"{"settings":{}}"#).unwrap(),
        }
        b.core.press("good", "crash");
        b.until("crashed", |b| matches!(b.phase("good"), Phase::Failed(_)));
        b.core.switch("good", true);
        b.until("on again", |b| b.text("good") == "mode a");
        assert_eq!(
            (&*b.mode("good"), &*b.mode("net"), b.core.login().1),
            ("a", "a", true),
            "{how}"
        );
        // the next change makes it whole again
        b.core.set("good", "key", "made-up-4").unwrap();
        b.again();
        assert_eq!(
            (&*b.mode("good"), b.core.login().1, &*b.text("net")),
            ("a", true, ""),
            "{how}"
        );
        assert_eq!(b.auto(), ["good", "net"]);
    }
}

#[test]
fn a_value_that_is_none_closes_that_setting_only() {
    let b = Bench::new(Some(
        r#"{"settings":{"good":{"mode":""},"net":{"mode":"a"}}}"#,
    ));
    assert_eq!(
        (&*b.mode("good"), &*b.mode("net"), &*b.text("net")),
        ("b", "a", "")
    );
    let b = Bench::new(Some(r#"{"settings":{}}"#));
    assert_eq!(b.mode("good"), "a", "nobody chose: as delivered");
}

/// Not readable: made so, and made readable again
fn hide(file: &Path, as_folder: bool) {
    if as_folder {
        fs::rename(file, file.with_extension("away")).unwrap();
        fs::create_dir(file).unwrap();
    } else {
        set_mode(file, 0);
    }
}
fn show(file: &Path, as_folder: bool) {
    if as_folder {
        fs::remove_dir(file).unwrap();
        fs::rename(file.with_extension("away"), file).unwrap();
    } else {
        set_mode(file, 0o600);
    }
}

#[test]
fn unreadable_ones_are_never_written_over_and_count_once_they_can_be_read() {
    for as_folder in [false, true] {
        let whole = chosen().replace(r#""mode":"b""#, r#""mode":"a""#);
        let mut b = Bench::new(Some(&whole));
        let file = b.file("choices.json");
        hide(&file, as_folder);
        b.again();
        assert!(b.core.is_unreadable() && !b.core.is_new());
        assert_eq!((&*b.mode("good"), &*b.mode("net")), ("b", "b"));
        let e = b.core.set("good", "mode", "a").unwrap_err().to_string();
        assert_eq!(e, "settings unreadable");
        assert!(b.core.keep_at_power_on("good", true).is_err());
        assert!(b.core.set_login(login::USER, "mia").is_err());
        assert_eq!(b.text("net"), UNREADABLE);
        // the network waits, the others run closed
        b.core.switch("net", true);
        b.core.switch("good", true);
        b.until("on", |b| b.text("good") == "mode b");
        b.wait(Duration::from_millis(2500));
        assert_eq!(
            (b.phase("net"), &*b.text("net")),
            (Phase::Waiting, UNREADABLE)
        );
        assert!(b.core.network().is_none() && !b.file("choices.broken").exists());
        show(&file, as_folder);
        assert_eq!(fs::read_to_string(&file).unwrap(), whole);
        b.until("on by itself", |b| b.phase("net") == Phase::On);
        b.until("told", |b| {
            b.text("good") == "mode is a" || b.text("good") == "key is made-up-2"
        });
        assert_eq!((&*b.mode("good"), b.core.login().1), ("a", true));
        assert_eq!(b.auto(), ["good", "net"]);
        b.core.set("good", "mode", "b").unwrap();
        b.core.shut_down(Duration::from_secs(2));
    }
}

#[test]
fn a_new_password_gives_up_one_that_cannot_be_read() {
    let mut b = Bench::new(Some(&chosen()));
    let file = b.file("choices.json");
    hide(&file, false);
    b.again();
    b.core.switch("net", true);
    b.wait(Duration::from_millis(100));
    assert!(b.core.set_login(login::PASSWORD, "").is_err());
    assert!(b.core.set_login(login::PASSWORD, "short").is_err());
    assert!(b.core.is_unreadable(), "only for a new one");
    b.core.set_login(login::PASSWORD, "made-up-9").unwrap();
    b.until("on", |b| b.phase("net") == Phase::On);
    b.again();
    assert!(b.core.login().1);
    assert_eq!((&*b.mode("good"), &*b.text("net")), ("b", LOST));
    // the old password is not to stay anywhere
    assert!(!b.names().contains(&"choices.broken".to_string()));
}

#[test]
fn as_long_as_nothing_was_ever_saved_the_goggles_are_new() {
    let mut b = Bench::new(None);
    for note in ["power_on", "now.json"] {
        fs::write(b.file(note), "x").unwrap();
    }
    // no room for the choices, at one start and the next
    fs::create_dir(b.file("choices.new")).unwrap();
    for _ in 0..3 {
        assert!(b.core.keep_all().is_err());
        b.again();
        assert!(b.core.is_new() && !b.core.was_damaged());
        assert_eq!((&*b.mode("good"), &*b.text("net")), ("a", ""));
    }
    fs::remove_dir(b.file("choices.new")).unwrap();
    b.core.keep_all().unwrap();
    // the power goes after the first of the two writes, or before anything else is done
    fs::remove_file(b.file("chosen")).unwrap();
    b.again();
    assert!(!b.core.is_new() && b.file("chosen").exists());
    assert_eq!((&*b.mode("good"), &*b.text("net")), ("a", ""));
}

/// Two copies, of other goggles' times, and a whole file
fn with_copies(choices: &str) -> Bench {
    let mut b = Bench::new(Some(choices));
    let info = b.file("plugins/good.json");
    let mut good: serde_json::Value = serde_json::from_slice(&fs::read(&info).unwrap()).unwrap();
    let ours = good["settings"].as_array_mut().unwrap();
    ours.push(serde_json::json!(tg_plugin::Setting::text(
        "ssid_1", "SSID", ""
    )));
    let password = tg_plugin::Setting::secret("psk_1", "Password").goes_with("ssid_1");
    ours.push(serde_json::json!(password));
    fs::write(&info, good.to_string()).unwrap();
    for name in COPIES {
        fs::write(b.file(name), "made-up-0").unwrap();
    }
    b.again();
    b
}
const COPIES: [&str; 2] = ["choices.broken", "choices.broken2"];
const NETWORK: &str =
    r#"{"settings":{"good":{"ssid_1":"Made up","psk_1":"made-up-5","key":"made-up-2"}}}"#;

#[test]
fn a_password_that_is_deleted_or_changed_does_not_stay_in_a_copy() {
    type Change = fn(&mut Supervisor);
    let goes: [(&str, Change); 7] = [
        ("network forgotten", |c| {
            c.set("good", "ssid_1", "").unwrap()
        }),
        ("another network", |c| {
            c.set("good", "ssid_1", "Other").unwrap()
        }),
        ("its password", |c| {
            c.set("good", "psk_1", "made-up-6").unwrap()
        }),
        ("a phrase", |c| c.set("good", "key", "").unwrap()),
        ("the password", |c| {
            c.set_login(login::PASSWORD, "made-up-9").unwrap()
        }),
        ("no password", |c| c.set_login(login::PASSWORD, "").unwrap()),
        ("the user", |c| c.set_login(login::USER, "mia").unwrap()),
    ];
    for (what, change) in goes {
        let mut b = with_copies(NETWORK);
        change(&mut b.core);
        assert_eq!(b.names(), ["choices.json", "chosen"], "{what}");
        let kept = fs::read_to_string(b.file("choices.json")).unwrap();
        assert!(!kept.contains("clears"), "{what}");
        b.again();
        assert!(!b.core.was_damaged(), "{what}");
    }
    let stays: [(&str, Change); 4] = [
        ("another setting", |c| c.set("good", "mode", "b").unwrap()),
        ("the same", |c| c.set("good", "ssid_1", "Made up").unwrap()),
        ("Auto-start", |c| c.keep_at_power_on("good", true).unwrap()),
        ("all", |c| c.keep_all().unwrap()),
    ];
    for (what, change) in stays {
        let mut b = with_copies(NETWORK);
        change(&mut b.core);
        assert_eq!(b.names().len(), 4, "{what}");
    }
    // a network that is added: the lost ones may still be wanted
    let mut b = with_copies("{}");
    b.core.set("good", "ssid_1", "Made up").unwrap();
    b.core.set("good", "psk_1", "made-up-5").unwrap();
    assert_eq!(b.names().len(), 4);
}

#[test]
fn the_copies_go_after_the_new_file_is_there_and_else_at_the_next_start() {
    let mut b = with_copies(NETWORK);
    fs::create_dir(b.file("choices.new")).unwrap();
    assert!(b.core.set("good", "ssid_1", "").is_err());
    assert!(COPIES.iter().all(|name| b.file(name).exists()), "not saved");
    fs::remove_dir(b.file("choices.new")).unwrap();
    // one that cannot be removed: a folder
    fs::remove_file(b.file(COPIES[0])).unwrap();
    fs::create_dir(b.file(COPIES[0])).unwrap();
    b.core.set("good", "ssid_1", "").unwrap();
    assert_eq!(b.names(), ["choices.broken", "choices.json", "chosen"]);
    b.core.set("good", "mode", "b").unwrap();
    b.again();
    assert_eq!(b.names().len(), 3);
    assert_eq!((&*b.mode("good"), b.core.is_new()), ("b", false));
    fs::remove_dir(b.file(COPIES[0])).unwrap();
    fs::write(b.file(COPIES[0]), "made-up-0").unwrap();
    for _ in 0..2 {
        b.again();
        assert_eq!(b.names(), ["choices.json", "chosen"]);
        assert_eq!(b.mode("good"), "b");
        let kept = fs::read_to_string(b.file("choices.json")).unwrap();
        assert!(!kept.contains("clears") && !kept.contains("made-up-5"));
    }
}

/// There may be a part of a password in it
#[test]
fn an_unfinished_file_goes_at_once_when_a_save_fails() {
    let mut b = Bench::new(Some(NETWORK));
    // it cannot take the name of a folder
    fs::remove_file(b.file("choices.json")).unwrap();
    fs::create_dir_all(b.file("choices.json/in the way")).unwrap();
    assert!(b.core.set("good", "key", "made-up-7").is_err());
    assert_eq!(b.names(), ["choices.json", "chosen"]);
    assert_eq!(b.core.settings("good")["key"], "made-up-2");
}

/// Nobody can tell any more whether there was another one: it may be in the copy
#[test]
fn a_new_phrase_after_damage_leaves_no_copy() {
    for (key, value, copies) in [
        ("key", "made-up-7", 0),
        ("mode", "a", 1),
        ("ssid_1", "Made up", 1),
    ] {
        let mut b = with_copies(NETWORK);
        for name in COPIES {
            fs::remove_file(b.file(name)).unwrap();
        }
        fs::write(b.file("choices.json"), &NETWORK[..NETWORK.len() - 3]).unwrap();
        b.again();
        assert!(b.core.was_damaged());
        b.core.set("good", key, value).unwrap();
        assert_eq!(b.names().len(), 2 + copies, "{key}");
        let holds = |name: &String| {
            fs::read_to_string(b.file(name))
                .unwrap()
                .contains("made-up-2")
        };
        assert_eq!(b.names().iter().any(holds), copies == 1, "{key}");
    }
}

#[test]
fn an_unfinished_file_does_not_stay() {
    let mut b = Bench::new(Some(NETWORK));
    fs::write(b.file("choices.new"), &NETWORK[..70]).unwrap();
    b.again();
    assert_eq!(b.names(), ["choices.json", "chosen"]);
}

/// The program itself
struct Goggles {
    dir: PathBuf,
    core: Child,
}

impl Goggles {
    fn new(choices: &str) -> Self {
        Self::with(|core| fs::write(core.join("choices.json"), choices).unwrap())
    }
    /// `before`: with the folder of the core's data.
    fn with(before: impl Fn(&Path)) -> Self {
        let dir = folder("v");
        for of in [
            "v/bin",
            "data/tinkerglass/log",
            "data/tinkerglass/data/core",
            "data/tinkerglass/config",
        ] {
            fs::create_dir_all(dir.join(of)).unwrap();
        }
        fs::copy(
            env!("CARGO_BIN_EXE_tinkerglass_core"),
            dir.join("v/bin/tinkerglass_core"),
        )
        .unwrap();
        fs::copy(PACK, dir.join("v/bin/tinkerglass_plugins")).unwrap();
        infos(&dir.join("v/assets"));
        before(&dir.join("data/tinkerglass/data/core"));
        let core = Self::run(&dir);
        Goggles { dir, core }
    }
    fn run(dir: &Path) -> Child {
        let mut core = Command::new(dir.join("v/bin/tinkerglass_core"));
        core.arg(dir)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
    fn home(&self, path: &str) -> PathBuf {
        self.dir.join("data/tinkerglass").join(path)
    }
    fn log(&self) -> String {
        fs::read_to_string(self.home("log/tinkerglass.log")).unwrap_or_default()
    }
    fn count(&self, what: &str) -> usize {
        self.log().matches(what).count()
    }
    fn until(&self, what: &str, times: usize) {
        let end = Instant::now() + SOON;
        while self.count(what) < times {
            assert!(
                Instant::now() < end,
                "not {times} times {what}: {}",
                self.log()
            );
            sleep(Duration::from_millis(20));
        }
    }
    fn end(&mut self, crash: bool) {
        if crash {
            self.core.kill().unwrap();
        } else {
            let pid = self.core.id().to_string();
            Command::new("kill").arg(pid).status().unwrap();
        }
        self.core.wait().unwrap();
    }
    fn start(&mut self) {
        self.core = Self::run(&self.dir);
    }
    /// What the core remembers of this power-on is gone.
    fn power_off(&self) {
        for name in ["now.json", "power_on"] {
            let _ = fs::remove_file(self.home("data/core").join(name));
        }
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = self.core.kill();
        let _ = self.core.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

const NET_ON: &str = "net: on";
const READY: &str = "ready: ";

/// The first starts have no room for the choices, only for the notes of the start
#[test]
fn new_goggles_with_a_full_storage_are_not_locked() {
    let mut g = Goggles::with(|core| fs::create_dir(core.join("choices.new")).unwrap());
    for n in 1..4 {
        g.until(READY, n);
        g.until("nothing can be saved yet", n);
        g.end(n == 2);
        assert!(g.home("data/core/power_on").exists() && g.home("data/core/now.json").exists());
        assert!(!g.home("data/core/chosen").exists());
        g.start();
    }
    g.until(READY, 4);
    fs::remove_dir(g.home("data/core/choices.new")).unwrap();
    let end = Instant::now() + SOON;
    while !g.home("data/core/chosen").exists() {
        assert!(Instant::now() < end, "{}", g.log());
        sleep(Duration::from_millis(20));
    }
    g.end(false);
    assert_eq!(g.count("settings damaged"), 0, "{}", g.log());
    // from now on they are in use
    fs::remove_file(g.home("data/core/choices.json")).unwrap();
    g.start();
    g.until("settings damaged", 1);
}

#[test]
fn what_cannot_be_removed_is_told_without_a_name() {
    let clears = NETWORK.replacen('{', r#"{"clears":true,"#, 1);
    let mut g = Goggles::with(|core| {
        fs::write(core.join("choices.json"), &clears).unwrap();
        fs::create_dir(core.join("choices.broken")).unwrap();
        fs::write(core.join("choices.broken2"), "made-up-0").unwrap();
    });
    g.until("old copies of the settings are not removed yet", 1);
    g.until(READY, 1);
    assert!(!g.home("data/core/choices.broken2").exists());
    g.end(false);
    fs::remove_dir(g.home("data/core/choices.broken")).unwrap();
    g.start();
    g.until("old copies of the settings are removed", 1);
    assert!(!g.log().to_lowercase().contains("made"), "{}", g.log());
}

#[test]
#[cfg(target_os = "linux")]
fn after_damage_nothing_comes_back_by_itself() {
    // with the core's own notes of the last start beside it, or without
    for (power_off, is_gone) in [(false, false), (true, false), (false, true)] {
        let mut g = Goggles::new(&chosen());
        g.until(NET_ON, 1);
        g.until("good: on", 1);
        g.end(false);
        let file = g.home("data/core/choices.json");
        fs::write(&file, damaged()[4].clone()).unwrap();
        if is_gone {
            fs::remove_file(&file).unwrap();
        }
        // tinkerglass' own Network had a file: it was taken over long ago
        fs::write(g.home("config/network.conf"), "mode=a\n").unwrap();
        if power_off {
            g.power_off();
        }
        for n in 2..4 {
            g.start();
            g.until(READY, n);
            sleep(Duration::from_millis(700));
            g.end(false);
        }
        assert_eq!(
            (g.count(NET_ON), g.count("good: on")),
            (1, 1),
            "{}",
            g.log()
        );
        let kept = fs::read_to_string(g.home("data/core/choices.json"))
            .unwrap()
            .replace([' ', '\n'], "");
        assert!(kept.contains(r#""net":{"mode":"b"}"#), "{kept}");
        assert!(!g.log().contains("made-up"), "{}", g.log());
    }
}

#[test]
#[cfg(target_os = "linux")]
fn while_unreadable_no_restart_starts_anything_and_afterwards_all_comes() {
    for power_off in [false, true] {
        let mut g = Goggles::new(&chosen());
        g.until(NET_ON, 1);
        g.until("good: on", 1);
        g.end(false);
        if power_off {
            g.power_off();
        }
        let file = g.home("data/core/choices.json");
        let before = fs::read(&file).unwrap();
        set_mode(&file, 0);
        // the core crashes and is started again, as tgd does it
        for n in 2..6 {
            g.start();
            g.until(READY, n);
            g.end(true);
        }
        g.start();
        g.until(READY, 6);
        sleep(Duration::from_secs(1));
        assert_eq!(
            (g.count(NET_ON), g.count("good: on")),
            (1, 1),
            "{}",
            g.log()
        );
        assert!(g.core.try_wait().unwrap().is_none(), "it runs");
        assert!(!g.home("state").exists(), "nothing for rescue to see");
        set_mode(&file, 0o600);
        assert_eq!(fs::read(&file).unwrap(), before);
        g.until(NET_ON, 2);
        g.until("good: on", 2);
        assert!(!g.log().contains("made-up"), "{}", g.log());
    }
}
