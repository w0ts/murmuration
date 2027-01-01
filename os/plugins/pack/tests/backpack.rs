//! ELRS Backpack in a real core, beside Network. Its program is a script that says what the test wants.

mod bench;
#[path = "radio/goggles.rs"]
mod goggles;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use bench::Bench;
use goggles::goggles;
use tg_core::Phase;

/// It has "changed the driver" while the file `changed` is there.
const PROGRAM: &str = r#"#!/bin/sh
echo "$1" >> "$TG_RUN_DIR/calls"
if [ "$1" = down ]; then rm -f "$TG_RUN_DIR/changed"; exit $(cat "$TG_RUN_DIR/down" 2>/dev/null || echo 0); fi
echo $$ > "$TG_RUN_DIR/pid"
touch "$TG_RUN_DIR/changed"
trap 'rm "$TG_RUN_DIR/changed"; exit $(cat "$TG_RUN_DIR/code" 2>/dev/null || echo 0)' TERM
trap 'echo recenter >> "$TG_RUN_DIR/calls"' USR1
while :; do
    if mv "$TG_RUN_DIR/say" "$TG_RUN_DIR/said" 2>/dev/null; then cat "$TG_RUN_DIR/said"; fi
    sleep 0.03
done
"#;
const CHECK: &str = "Check bind phrase and radio setting Backpack > Telemetry > ESPNOW";
const LISTENS: &str = "status green|Waiting|No radio yet\nlistens 1\n";

struct Radio(Bench);

impl Radio {
    fn new(name: &str) -> Self {
        let mut b = Bench::new(name, &["backpack", "network"], |dir| {
            goggles(dir);
            // Home runs, and nothing is in the air
            let current = dir.join("vendor/tinkerglass/current/mods");
            fs::create_dir_all(current.join("home")).unwrap();
            fs::write(current.join("home/mod.json"), "").unwrap();
            let program = current.join("backpack/bin/backpack");
            fs::create_dir_all(program.parent().unwrap()).unwrap();
            fs::write(&program, PROGRAM).unwrap();
            fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
            fs::write(dir.join("proc/5/stat"), "").unwrap();
            let radio = dir.join("data/tinkerglass/run/radio");
            fs::create_dir_all(&radio).unwrap();
            let nothing = "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n";
            fs::write(radio.join("dji"), nothing).unwrap();
        });
        b.core.set("backpack", "bind_phrase", "made up").unwrap();
        Radio(b)
    }
    fn own(&self, file: &str) -> PathBuf {
        self.0.dir.join("run/backpack").join(file)
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.own(file)).unwrap_or_default()
    }
    fn says(&self, lines: &str) {
        fs::write(self.own("new"), lines).unwrap();
        fs::rename(self.own("new"), self.own("say")).unwrap();
    }
    fn starts(&mut self) {
        self.0.on("backpack");
        let changed = self.own("changed");
        self.0.until("started", |_| changed.exists());
    }
    fn is(&mut self, text: &str) {
        self.0.until(text, |b| b.status("backpack").text == text);
    }
    fn rows(&self) -> Vec<String> {
        let all = self.0.core.view().find(|p| p.id == "backpack").unwrap();
        let rows = all.page.rows.iter();
        rows.map(|r| format!("{}: {}", r.label, r.value)).collect()
    }
    fn note(&self) -> String {
        let all = self.0.core.view().find(|p| p.id == "backpack").unwrap();
        all.page.note.clone()
    }
    fn settings(&self) -> PathBuf {
        self.0.dir.join("data/backpack/settings")
    }
}

#[test]
fn network_comes_after_it_and_both_stay() {
    let mut r = Radio::new("bp-first");
    r.0.core.switch("backpack", true);
    r.0.core.switch("network", true);
    let changed = r.own("changed");
    r.0.until("started", |_| changed.exists());
    for _ in 0..60 {
        r.0.core.step();
        std::thread::sleep(Duration::from_millis(5));
        assert_eq!(r.0.phase("network"), Phase::Waiting);
    }
    r.says(LISTENS);
    r.is("No radio yet");
    r.0.until("up", |b| b.core.network().is_some());
    assert_eq!(r.0.phase("backpack"), Phase::On);
    r.says("wifi 2437\nheard 2\nhead sends\nstatus green|Head tracking|Sending\n");
    r.is("Head tracking");
    assert_eq!(r.0.status("backpack").detail, "Best on Wi-Fi channel 1");
    let shown = [
        "Radio Backpack: Receiving",
        "Head tracking: Sending",
        "Recenter: ",
        "Radio module bay: No signal",
        "Wi-Fi channel: 6",
    ];
    r.0.until("the page", |b| {
        b.core.view().any(|p| p.page.rows.len() == shown.len())
    });
    assert_eq!(r.rows(), shown);
    r.0.core.press("backpack", "recenter");
    let calls = r.own("calls");
    r.0.until("told", |_| {
        fs::read_to_string(&calls).unwrap().contains("recenter")
    });
}

#[test]
fn it_says_that_it_only_listens() {
    let mut r = Radio::new("bp-mute");
    r.starts();
    r.says(&format!("{LISTENS}head waits\nsends 0\n"));
    r.is("No radio yet");
    r.0.until("told", |b| b.status("backpack").detail == "Receive only");
    assert!(r.rows().contains(&"Head tracking: Not available".into()));
}

#[test]
fn the_phrase_is_only_in_a_file_of_its_own_while_it_runs() {
    let mut r = Radio::new("bp-phrase");
    r.starts();
    let file = r.settings();
    let text = fs::read_to_string(&file).unwrap();
    assert_eq!(
        text,
        "head_tracking=1\nanalog=Off\ncalls=1\nbind_phrase=made up\n"
    );
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    r.0.core.set("backpack", "bind_phrase", "another").unwrap();
    r.0.until("told", |_| {
        fs::read_to_string(&file).unwrap().ends_with("=another\n")
    });
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    r.0.off("backpack");
    assert!(!file.exists() && !r.own("changed").exists());
    assert_eq!(r.read("calls"), "serve\n", "it ends in order");
    for file in fs::read_dir(r.own("")).unwrap() {
        let text = fs::read(file.unwrap().path()).unwrap();
        assert!(!String::from_utf8_lossy(&text).contains("made up"));
    }
}

const BUSY: &str = "listens 0\nstatus amber|Wi-Fi in use|Restart Network once\n";

impl Radio {
    fn runs(&self) -> usize {
        self.read("calls").matches("serve").count()
    }
    fn both(name: &str) -> Self {
        let mut r = Radio::new(name);
        r.starts();
        r.listens();
        r.0.core.switch("network", true);
        r.0.until("up", |b| b.core.network().is_some());
        r
    }
    fn listens(&mut self) {
        self.says(LISTENS);
        self.is("No radio yet");
    }
    /// Its program and Network start again, in order.
    fn both_again(&mut self, runs: usize) {
        let calls = self.own("calls");
        let count = || fs::read_to_string(&calls).unwrap().matches("serve").count();
        self.0.until("started again", |_| count() == runs);
        self.0.until("on", |b| b.phase("backpack") == Phase::On);
        assert_eq!(self.0.phase("network"), Phase::Waiting, "behind it");
        self.listens();
        self.0.until("up again", |b| b.core.network().is_some());
    }
    /// For longer than it keeps its page back.
    fn nothing_restarts(&mut self, runs: usize) {
        for _ in 0..500 {
            self.0.core.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!((self.runs(), self.0.phase("network")), (runs, Phase::On));
        assert_eq!(self.0.status("backpack").detail, "Network restart required");
        assert_eq!(self.rows(), ["Restart Network: "]);
    }
}

#[test]
fn another_phrase_restarts_both_once_and_then_only_a_press() {
    let mut r = Radio::both("bp-phrases");
    let phrase = |r: &mut Radio, to: &str| r.0.core.set("backpack", "bind_phrase", to).unwrap();
    phrase(&mut r, "another");
    r.says(BUSY);
    r.both_again(2);
    // within ten minutes
    phrase(&mut r, "a third");
    r.says(BUSY);
    r.nothing_restarts(2);
    assert_eq!(r.note(), "Automatic Network restart: once in 10 min");
    r.0.core.press("backpack", "restart_network");
    r.both_again(3);
    assert_eq!(r.note(), CHECK);
}

/// The program comes back beside a Network that runs. While it waits for that nothing is restarted, not even for a new phrase.
#[test]
fn it_comes_back_beside_network_by_itself() {
    let mut r = Radio::both("bp-beside");
    for phrase in ["another", "a third", "a fourth"] {
        r.0.core.set("backpack", "bind_phrase", phrase).unwrap();
        r.says("listens 0\nstatus amber|Not listening|Wi-Fi connecting\n");
        r.is("Not listening");
        assert_eq!(r.0.status("backpack").detail, "Wi-Fi connecting");
        r.0.until("the page", |b| {
            b.core
                .view()
                .any(|p| p.page.rows.iter().any(|row| row.value == "Not listening"))
        });
        r.listens();
    }
    assert_eq!((r.runs(), r.0.phase("network")), (1, Phase::On));
}

/// Somebody may be using the Wi-Fi, and a fault would come again without end.
#[test]
fn a_fault_or_a_drone_restarts_nothing_by_itself() {
    let mut r = Radio::both("bp-lost");
    for why in ["Wi-Fi fault", "DJI drone connected"] {
        r.says(&format!("listens 0\nstatus amber|Not listening|{why}\n"));
        r.is("Not listening");
        r.says(BUSY);
        r.is("Wi-Fi in use");
        r.nothing_restarts(1);
        assert_eq!(r.note(), "", "nobody asked for one");
    }
    // not with a drone there, also when it is pressed
    let link = r.0.dir.join("data/tinkerglass/run/radio/dji");
    let free = fs::read_to_string(&link).unwrap();
    fs::write(&link, free.replace("linked=0", "linked=1")).unwrap();
    r.0.core.press("backpack", "restart_network");
    r.nothing_restarts(1);
    fs::write(&link, free).unwrap();
    r.0.core.press("backpack", "restart_network");
    r.both_again(2);
}

#[test]
fn what_the_radio_wants_goes_to_home() {
    let mut r = Radio::new("bp-wants");
    r.starts();
    r.says(&format!(
        "{LISTENS}channel 5658 R1 0\nchannel 5658 R1 0\nrecord 0 0 0\nrecord 1 0 0\n"
    ));
    let radio = r.0.dir.join("data/tinkerglass/run/radio");
    let read = |name: &str| fs::read_to_string(radio.join(name)).unwrap_or_default();
    r.0.until("a recording", |_| {
        read("backpack.record").contains("\non=1\n")
    });
    r.0.until("a channel", |_| {
        read("backpack.channel").ends_with("end=1\n")
    });
    let asked = read("backpack.channel");
    assert!(
        asked.contains("\nmhz=5658\nname=R1\nreceiver=\nask=1\n"),
        "{asked}"
    );
    let number = asked.lines().find(|l| l.starts_with("seq=")).unwrap();
    let said = format!("boot=abc\n{number}\nsaid=R1 is set\n");
    fs::write(radio.join("backpack.channel.said"), said).unwrap();
    r.says("heard 1\n");
    r.0.until("told", |b| b.status("backpack").detail == "R1 is set");
}

#[test]
fn whether_the_drone_is_armed_goes_to_home() {
    let mut r = Radio::new("bp-arm");
    r.starts();
    let file = r.0.dir.join("data/tinkerglass/run/radio/backpack.arm");
    let read = || fs::read_to_string(&file).unwrap_or_default();
    r.says(&format!("{LISTENS}arm none\n"));
    r.0.until("nothing said", |_| read().contains("\narmed=-1\nat=0\n"));
    assert!(read().starts_with("boot=abc\npid="));
    r.says("arm 0 1 0\n");
    r.0.until("disarmed", |_| read().contains("\narmed=0\n"));
    r.says("arm 1 2 0\n");
    r.0.until("armed", |_| read().contains("\narmed=1\n"));
    r.0.core.set("backpack", "bind_phrase", "").unwrap();
    r.0.until("no phrase", |_| !file.exists());
    r.0.core.set("backpack", "bind_phrase", "made up").unwrap();
    r.0.until("again", |_| file.exists());
    r.0.off("backpack");
    assert!(!file.exists());
}

#[test]
fn what_it_leaves_is_given_back() {
    let mut r = Radio::new("bp-back");
    r.starts();
    fs::write(r.own("code"), "3").unwrap();
    r.0.core.switch("backpack", false);
    r.0.fails("backpack", plugin_backpack::RESTART);
    fs::remove_file(r.own("code")).unwrap();

    // its program is ended by force
    r.starts();
    let pid = r.read("pid");
    let ended = Command::new("kill").args(["-9", pid.trim()]).status();
    assert!(ended.unwrap().success());
    r.0.fails("backpack", "Crashed");
    let (changed, settings) = (r.own("changed"), r.settings());
    r.0.until("cleared", |_| !changed.exists() && !settings.exists());
    assert!(r.read("calls").ends_with("down\n"));
    r.starts();
    r.0.off("backpack");
}

#[test]
fn what_could_not_be_given_back_is_said() {
    let mut r = Radio::new("bp-stuck");
    r.starts();
    fs::write(r.own("down"), "3").unwrap();
    let pid = r.read("pid");
    let ended = Command::new("kill").args(["-9", pid.trim()]).status();
    assert!(ended.unwrap().success());
    r.0.fails("backpack", plugin_backpack::RESTART);
    fs::remove_file(r.own("down")).unwrap();
    r.starts();
    r.0.off("backpack");
}
