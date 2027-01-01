//! PC display below the core, with a script as PC Display's program.

mod bench;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use bench::Bench;
use tg_core::channel::Channel;
use tg_core::Phase;
use tg_plugin::Tone;
use tg_screen::testing::put;

const PLUGINS: &str = env!("CARGO_BIN_EXE_tinkerglass_plugins");
/// Says who started it, holds the display until `back` is there, and ends at once when told so.
const BRIDGE: &str = r#"#!/bin/sh
echo "$TG_OWNER: $*" >> "$TG_RUN_DIR/calls"
[ ! -e "$TG_RUN_DIR/broken" ] || exit 1
trap 'rm -f "$TG_RUN_DIR/ready"; exit 0' TERM
echo 'value=Ready, no PC connected' > "$TG_RUN_DIR/status"
echo $$ > "$TG_RUN_DIR/ready.new" && mv "$TG_RUN_DIR/ready.new" "$TG_RUN_DIR/ready"
while [ ! -e "$TG_RUN_DIR/back" ]; do sleep 0.05; done
rm -f "$TG_RUN_DIR/ready" "$TG_RUN_DIR/back"
"#;

fn goggles(dir: &Path) {
    let program = put(dir, "bridge", BRIDGE);
    fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    put(dir, tg_screen::testing::MOD, "");
    put(dir, "proc/sys/kernel/random/boot_id", "this-start\n");
    put(dir, "proc/5/stat", "");
    put(dir, "proc/uptime", "100.00 1.00\n");
    dji(dir, "linked=0\nlost=0");
}

fn dji(dir: &Path, link: &str) {
    let text = format!("boot=this-start\npid=5\n{link}\nat=100000\n");
    put(dir, "data/tinkerglass/run/radio/dji", &text);
}

fn new(name: &str) -> Bench {
    Bench::new(name, &["net", "pcdisplay"], goggles)
}

fn says(b: &Bench, text: &str) -> bool {
    b.status("pcdisplay").text == text
}

fn calls(b: &Bench) -> Vec<String> {
    let all = fs::read_to_string(b.dir.join("run/pcdisplay/calls")).unwrap_or_default();
    all.lines().map(String::from).collect()
}

fn ready(b: &Bench) -> String {
    fs::read_to_string(b.dir.join("run/pcdisplay/ready")).unwrap_or_default()
}

fn rows(b: &Bench) -> Vec<String> {
    let page = b.core.view().find(|p| p.id == "pcdisplay").unwrap().page;
    page.rows.iter().map(|r| r.id.clone()).collect()
}

/// What a PC's request starts, while the core goes on.
fn ask(b: &mut Bench, channel: &mut Channel, args: &[&str]) -> Output {
    let mut asking: Child = Command::new(PLUGINS)
        .args(["pcdisplay", "--ask"])
        .args(args)
        .env("TG_RUN_ROOT", b.dir.join("run"))
        .env("TG_PAIR", plugin_pcdisplay::PAIR)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while asking.try_wait().unwrap().is_none() {
        assert!(Instant::now() < end, "it never ends");
        let changed = b.core.step();
        channel.step(&mut b.core, changed);
        sleep(Duration::from_millis(5));
    }
    asking.wait_with_output().unwrap()
}

fn channel(b: &Bench) -> Channel {
    Channel::open(&b.dir.join("run/core/core.sock")).unwrap()
}

#[test]
fn the_user_shows_it_and_back_ends_it() {
    let mut b = new("pc-user");
    b.on("pcdisplay");
    assert_eq!(b.phase("net"), Phase::Off, "it needs no network");
    b.until("ready", |b| says(b, "Ready"));
    assert!(calls(&b).is_empty(), "nothing covers the screen by itself");
    b.until("its row", |b| rows(b) == ["start -b"]);
    b.core.press("pcdisplay", "start -b");
    b.until("shown", |b| says(b, "Waiting for PC"));
    assert_eq!(calls(&b), ["PC display: -b"]);
    b.until("no row", |b| rows(b).is_empty());
    put(&b.dir, "run/pcdisplay/status", "value=Serving a PC\n");
    b.until("a PC", |b| says(b, "PC connected"));
    put(&b.dir, "run/pcdisplay/back", "");
    b.until("ready again", |b| says(b, "Ready"));
    assert_eq!(b.status("pcdisplay").detail, "Connect on the PC, over USB");

    b.core.press("pcdisplay", "start -b");
    b.until("shown", |b| says(b, "Waiting for PC"));
    b.off("pcdisplay");
    assert_eq!(ready(&b), "", "it ends with the plugin");
}

#[test]
fn a_pc_asks_also_when_it_is_off() {
    let mut b = new("pc-ask");
    let mut channel = channel(&b);
    let mut last = String::new();
    // the second one takes the place of the first
    for _ in 0..2 {
        let asked = ask(&mut b, &mut channel, &["-b", "-1"]);
        assert!(asked.status.success(), "{asked:?}");
        assert_eq!(b.phase("pcdisplay"), Phase::On);
        let now = ready(&b);
        assert!(!now.is_empty() && now != last);
        last = now;
    }
    assert_eq!(calls(&b), ["PC display: -b -1"; 2]);
    let refused = ask(&mut b, &mut channel, &["-p", "5000"]);
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(ready(&b), last, "the picture stays");
    b.off("pcdisplay");
}

#[test]
fn an_aircraft_ends_it_and_the_pc_is_told_why() {
    let mut b = new("pc-dji");
    let mut channel = channel(&b);
    assert!(ask(&mut b, &mut channel, &["-1"]).status.success());
    dji(&b.dir, "linked=1\nlost=0");
    b.until("blocked", |b| says(b, "Not available"));
    assert_eq!(
        b.status("pcdisplay").tone,
        Tone::Quiet,
        "Home would announce it"
    );
    b.until("ended", |b| ready(b).is_empty());
    let refused = ask(&mut b, &mut channel, &["-1"]);
    assert_eq!(refused.status.code(), Some(1));
    let why = String::from_utf8(refused.stderr).unwrap();
    assert!(why.contains("DJI drone connected"), "{why}");

    // the same question as AirPlay's
    dji(&b.dir, "linked=-1\nlost=0");
    b.until("asked", |b| rows(b) == ["vouch"]);
    b.until("a question", |b| {
        b.status("pcdisplay").tone == Tone::Warning
    });
    b.core.press("pcdisplay", "vouch");
    b.until("ready", |b| says(b, "Ready"));
    assert_eq!(calls(&b).len(), 1, "it does not come back by itself");
    b.off("pcdisplay");
}

/// The numbers of its processes: ours are all below the core's folder.
#[cfg(target_os = "linux")]
fn processes(b: &Bench) -> usize {
    let mark = b.dir.join("run/pcdisplay").display().to_string();
    let all = fs::read_dir("/proc").unwrap().filter_map(Result::ok);
    let has = |p: &Path| {
        let line = fs::read(p.join("cmdline")).unwrap_or_default();
        let environment = fs::read(p.join("environ")).unwrap_or_default();
        String::from_utf8_lossy(&line).contains("pcdisplay")
            && String::from_utf8_lossy(&environment).contains(&mark)
    };
    all.filter(|p| has(&p.path())).count()
}

#[cfg(target_os = "linux")]
#[test]
fn it_has_no_process_while_nothing_is_shown_and_nothing_is_in_the_way() {
    let mut b = new("pc-rest");
    b.on("pcdisplay");
    b.until("at rest", |b| processes(b) == 0);
    assert!(says(&b, "Ready") && rows(&b) == ["start -b"] && b.phase("pcdisplay") == Phase::On);

    // an aircraft came meanwhile: the press finds it, and nothing is shown
    dji(&b.dir, "linked=1\nlost=0");
    b.core.press("pcdisplay", "start -b");
    b.until("refused", |b| {
        says(b, "Not available") && rows(b).is_empty()
    });
    sleep(Duration::from_secs(4));
    b.until("it looks on", |b| processes(b) == 1);
    assert!(calls(&b).is_empty());

    // the user's answer is not forgotten
    dji(&b.dir, "linked=0\nlost=7\naloft=7");
    b.until("asked", |b| rows(b) == ["landed"]);
    b.core.press("pcdisplay", "landed");
    b.until("ready", |b| says(b, "Ready"));
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        b.core.step();
        sleep(Duration::from_millis(5));
    }
    assert_eq!(processes(&b), 1);
    b.core.press("pcdisplay", "start -b");
    b.until("shown", |b| says(b, "Waiting for PC"));
    b.off("pcdisplay");
    assert_eq!(processes(&b), 0);
}

#[test]
fn a_program_that_does_not_start_is_told() {
    let mut b = new("pc-broken");
    let mut channel = channel(&b);
    b.on("pcdisplay");
    put(&b.dir, "run/pcdisplay/broken", "");
    b.core.press("pcdisplay", "start -b");
    b.until("told", |b| b.status("pcdisplay").detail == "Display error");
    fs::remove_file(b.dir.join("run/pcdisplay/broken")).unwrap();
    assert!(ask(&mut b, &mut channel, &[]).status.success());
    b.off("pcdisplay");
}

#[test]
fn without_the_program_it_does_not_start() {
    let mut b = new("pc-gone");
    fs::remove_file(b.dir.join("bridge")).unwrap();
    b.core.switch("pcdisplay", true);
    b.fails("pcdisplay", "PC Display not installed");
}

#[test]
fn a_bridge_of_another_version_is_refused() {
    let b = new("pc-pair");
    let mut asking = Command::new(PLUGINS);
    asking
        .args(["pcdisplay", "--ask"])
        .env("TG_RUN_ROOT", b.dir.join("run"));
    assert_eq!(asking.status().unwrap().code(), Some(1), "it says nothing");
    asking.env("TG_PAIR", "tg-pcdisplay-pair=0");
    assert_eq!(asking.status().unwrap().code(), Some(1));
    assert!(calls(&b).is_empty());
}

#[test]
fn with_nobody_to_ask_the_program_is_told_so() {
    let mut b = Bench::new("pc-none", &["net"], goggles);
    let mut channel = channel(&b);
    assert_eq!(ask(&mut b, &mut channel, &[]).status.code(), Some(3));
    drop(channel);
    assert_eq!(
        Command::new(PLUGINS)
            .args(["pcdisplay", "--ask"])
            .env("TG_RUN_ROOT", b.dir.join("nowhere"))
            .env("TG_PAIR", plugin_pcdisplay::PAIR)
            .status()
            .unwrap()
            .code(),
        Some(3)
    );
}
