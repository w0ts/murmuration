mod bench;

use std::fs;
use std::io::{ErrorKind::WouldBlock, Read};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

use bench::Bench;
use tg_core::Phase;
use tg_plugin::{login, Tone};

const DJI: &str = "data/tinkerglass/run/radio/dji";

fn put(dir: &Path, file: &str, text: &str) {
    let file = dir.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn says(dir: &Path, rest: &str) {
    put(
        dir,
        DJI,
        &format!("boot=this-start\npid=5\n{rest}\nat=100000\n"),
    );
}

/// A card, and goggles where Home says that there is no aircraft.
fn goggles(dir: &Path) {
    put(dir, "DCIM/100MEDIA/a.MP4", "0123456789");
    put(dir, "proc/sys/kernel/random/boot_id", "this-start\n");
    put(dir, "proc/5/stat", "");
    put(dir, "proc/uptime", "100.00 1.00\n");
    put(dir, "vendor/tinkerglass/current/mods/home/mod.json", "");
    says(dir, "linked=0\narmed=0\nlost=0");
}

fn password(b: &mut Bench, new: &str) {
    b.core.set_login(login::PASSWORD, new).unwrap();
}

fn on(name: &str) -> Bench {
    let mut b = Bench::new(name, &["net", "smbshare"], goggles);
    password(&mut b, "Tiny whoop-26");
    b.on("smbshare");
    b.until("served", |b| b.status("smbshare").tone == Tone::Good);
    b
}

fn answers(b: &Bench) -> bool {
    let detail = b.status("smbshare").detail;
    detail
        .strip_prefix("smb://")
        .is_some_and(|at| TcpStream::connect(at).is_ok())
}

#[test]
fn it_serves_until_it_is_off() {
    let mut b = on("smb-on");
    assert_eq!(b.phase("net"), Phase::On);
    assert!(answers(&b));
    let at = b.status("smbshare").detail;
    b.off("smbshare");
    assert!(TcpStream::connect(at.strip_prefix("smb://").unwrap()).is_err());
}

/// Somebody in the network wants the goggles' names: a copy goes on. A name that the User gives counts at once.
#[test]
fn a_quarrel_about_names_ends_no_copy() {
    let mut b = on("smb-names");
    let at = b.status("smbshare").detail;
    let mut open = TcpStream::connect(at.strip_prefix("smb://").unwrap()).unwrap();
    open.set_nonblocking(true).unwrap();
    let mut is_open = move || matches!(open.read(&mut [0]), Err(e) if e.kind() == WouldBlock);
    for row in ["taken", "doubted", "taken"] {
        b.core.press("net", row);
        let begun = Instant::now();
        b.until("told", |_| begun.elapsed() > Duration::from_millis(500));
        assert!(is_open(), "{row}");
    }
    b.core.press("net", "renamed");
    let begun = Instant::now();
    b.until("told", |_| begun.elapsed() > Duration::from_millis(1500));
    assert!(!is_open());
}

#[test]
fn without_a_network_it_says_so() {
    let mut b = Bench::new("smb-no-net", &["smbshare"], goggles);
    b.core.switch("smbshare", true);
    b.fails("smbshare", "No network");
}

#[test]
fn an_aircraft_pauses_it() {
    let mut b = on("smb-air");
    for (rest, why) in [
        ("linked=1\narmed=0\nlost=0\nlosses=1", "drone connected"),
        ("linked=0\narmed=1\nlost=0", "rone armed"),
        ("linked=0\narmed=0\nlost=2\naloft=2", "lost while armed"),
        ("linked=-1", "Starting"),
    ] {
        says(&b.dir, rest);
        b.until(why, |b| b.status("smbshare").detail.contains(why));
        assert_eq!(b.status("smbshare").text, "Paused");
        assert_eq!(
            b.status("smbshare").tone,
            Tone::Quiet,
            "Home would announce it"
        );
        says(&b.dir, "linked=0\narmed=0\nlost=0");
        b.until("on again", |b| b.status("smbshare").tone == Tone::Good);
        assert!(answers(&b));
    }
}

#[test]
fn a_recording_pauses_it() {
    let mut b = on("smb-recording");
    let process = b.dir.join("proc/200");
    fs::create_dir_all(process.join("fd")).unwrap();
    // without its flags it counts as written
    std::os::unix::fs::symlink(b.dir.join("DCIM/100MEDIA/a.MP4"), process.join("fd/7")).unwrap();
    b.until("paused", |b| b.status("smbshare").text == "Paused");
    let status = b.status("smbshare");
    assert_eq!(status.tone, Tone::Quiet, "Home would announce it");
    assert!(status.detail.contains("recording"), "{}", status.detail);
    fs::remove_dir_all(process).unwrap();
    b.until("on again", |b| b.status("smbshare").tone == Tone::Good);
    assert!(answers(&b));
}

#[test]
fn without_a_card_it_waits() {
    let mut b = on("smb-card");
    fs::rename(b.dir.join("DCIM"), b.dir.join("gone")).unwrap();
    b.until("waiting", |b| {
        b.status("smbshare").text == "No recordings yet"
    });
    fs::rename(b.dir.join("gone"), b.dir.join("DCIM")).unwrap();
    b.until("on again", |b| b.status("smbshare").tone == Tone::Good);
}

fn note(b: &Bench) -> String {
    let mut all = b.core.view();
    all.find(|p| p.id == "smbshare").unwrap().page.note.clone()
}

#[test]
fn without_a_password_there_is_nothing() {
    let mut b = Bench::new("smb-none", &["net", "smbshare"], goggles);
    b.on("smbshare");
    let asks = |b: &Bench| b.status("smbshare").text == login::MISSING.0;
    b.until("asks for one", asks);
    password(&mut b, "sign!n#ne");
    b.until("served", answers);
    let at = b.status("smbshare").detail;
    password(&mut b, "");
    b.until("asks again", asks);
    assert!(TcpStream::connect(at.strip_prefix("smb://").unwrap()).is_err());
}

#[test]
fn a_new_login_counts_at_once() {
    let mut b = on("smb-login");
    b.core.set_login(login::USER, "w0ts_1").unwrap();
    let name = |b: &Bench| {
        let page = b.core.view().find(|p| p.id == "smbshare").unwrap().page;
        let row = page.rows.iter().find(|r| r.id == "name");
        row.map(|r| r.value.clone())
    };
    b.until("the new name", |b| {
        answers(b) && name(b).as_deref() == Some("w0ts_1")
    });
}

#[test]
fn changes_only_when_allowed() {
    let mut b = on("smb-changes");
    assert!(note(&b).starts_with("Read only."));
    b.core.set("smbshare", "changes", "on").unwrap();
    b.until("changes", |b| {
        answers(b) && note(b).starts_with("Write access")
    });
    b.core.set("smbshare", "changes", "off").unwrap();
    b.until("reading", |b| {
        answers(b) && note(b).starts_with("Read only.")
    });
}

#[test]
fn a_new_name_counts_at_once() {
    let mut b = on("smb-name");
    let is_new = |b: &Bench| b.status("smbshare").detail.clone();
    let first = is_new(&b);
    b.core.press("net", "renamed");
    b.until("again", |b| {
        b.status("smbshare").tone == Tone::Good && is_new(b) != first
    });
    assert!(answers(&b));
}

/// With an aircraft connected the open files are not gone through. As soon as it is gone they count.
#[test]
fn a_recording_beside_an_aircraft_never_lets_it_begin() {
    let mut b = on("smb-both");
    says(&b.dir, "linked=1\narmed=0\nlost=0\nlosses=1");
    let paused = |b: &Bench, why: &str| b.status("smbshare").detail.contains(why);
    b.until("the drone", |b| paused(b, "drone connected"));
    let fd = b.dir.join("proc/200/fd");
    fs::create_dir_all(&fd).unwrap();
    std::os::unix::fs::symlink(b.dir.join("DCIM/100MEDIA/a.MP4"), fd.join("7")).unwrap();
    says(&b.dir, "linked=0\narmed=0\nlost=0");
    b.until("the recording", |b| {
        assert_ne!(b.status("smbshare").tone, Tone::Good, "it records");
        paused(b, "recording")
    });
    fs::remove_dir_all(b.dir.join("proc/200")).unwrap();
    b.until("on again", |b| b.status("smbshare").tone == Tone::Good);
}
