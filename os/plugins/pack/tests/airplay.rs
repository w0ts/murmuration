//! AirPlay below the core. What a whole phone does is tested in the plugin itself.

mod bench;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::time::Duration;

use bench::Bench;
use tg_core::Phase;
use tg_plugin::Tone;

fn goggles(dir: &Path) {
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    fs::write(dir.join("port"), port.to_string()).unwrap();
    let free = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    fs::write(dir.join("group"), port.to_string()).unwrap();
    for (file, text) in [
        ("vendor/tinkerglass/current/mods/home/mod.json", ""),
        ("proc/sys/kernel/random/boot_id", "this-start\n"),
        ("proc/5/stat", ""),
        ("proc/uptime", "100.00 1.00\n"),
    ] {
        put(dir, file, text);
    }
    dji(dir, "linked=0\nlost=0");
}

fn put(dir: &Path, file: &str, text: &str) {
    let file = dir.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// What Home says of DJI's link.
fn dji(dir: &Path, link: &str) {
    let text = format!("boot=this-start\npid=5\n{link}\nat=100000\n");
    put(dir, "data/tinkerglass/run/radio/dji", &text);
}

/// How it answers. `None`: nobody is there.
fn ask(b: &Bench, method: &str, path: &str) -> Option<String> {
    let port = fs::read_to_string(b.dir.join("port")).unwrap();
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(stream, "{method} {path} RTSP/1.0\r\nCSeq: 1\r\n\r\n").ok()?;
    let mut start = [0; 12];
    stream.read_exact(&mut start).ok()?;
    String::from_utf8(start.into()).ok()
}

/// Asks the network for a kind of service. How long the answer is; 0: nobody has it.
fn looks_for(b: &Bench, kind: &str) -> usize {
    let port = fs::read_to_string(b.dir.join("group")).unwrap();
    let mut question = vec![0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    for part in [kind, "_tcp", "local"] {
        question.push(part.len() as u8);
        question.extend(part.as_bytes());
    }
    question.extend([0, 0, 12, 0, 1]);
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let second = Some(Duration::from_secs(1));
    socket.set_read_timeout(second).unwrap();
    let to = format!("127.0.0.1:{port}");
    socket.send_to(&question, to).unwrap();
    socket.recv(&mut [0; 9000]).unwrap_or(0)
}

/// Our program on the Mac looks for this name. With Apple's, a Mac would offer what cannot work.
#[test]
fn the_network_knows_it_by_our_name_only() {
    let mut b = Bench::new("play-name", &["net", "airplay"], goggles);
    b.on("airplay");
    b.until("found", |b| looks_for(b, "_tg-screen") > 0);
    assert_eq!(looks_for(&b, "_airplay"), 0);
    assert_eq!(looks_for(&b, "_raop"), 0);
}

#[test]
fn it_waits_shows_a_code_and_is_gone_when_off() {
    let mut b = Bench::new("play-on", &["net", "airplay"], goggles);
    b.on("airplay");
    assert_eq!(b.phase("net"), Phase::On);
    b.until("waiting", |b| b.status("airplay").text == "Waiting");
    assert_eq!(ask(&b, "GET", "/info").unwrap(), "RTSP/1.0 200");
    assert_eq!(ask(&b, "SETUP", "/1").unwrap(), "RTSP/1.0 470");

    assert_eq!(ask(&b, "POST", "/pair-pin-start").unwrap(), "RTSP/1.0 200");
    b.until("a code", |b| b.status("airplay").text.starts_with("Code "));

    b.core.set("airplay", "code", "off").unwrap();
    b.until("no code", |b| b.status("airplay").text == "Waiting");
    assert_eq!(b.phase("airplay"), Phase::On);
    b.off("airplay");
    assert_eq!(ask(&b, "GET", "/info"), None);
}

/// Somebody in the network wants the goggles' names: a phone that is about to connect does not have to begin anew.
#[test]
fn a_quarrel_about_names_ends_nothing() {
    let mut b = Bench::new("play-names", &["net", "airplay"], goggles);
    b.on("airplay");
    b.until("waiting", |b| b.status("airplay").text == "Waiting");
    assert_eq!(ask(&b, "POST", "/pair-pin-start").unwrap(), "RTSP/1.0 200");
    b.until("a code", |b| b.status("airplay").text.starts_with("Code "));
    let code = b.status("airplay").text;
    for row in ["taken", "doubted", "taken"] {
        b.core.press("net", row);
        let begun = std::time::Instant::now();
        b.until("told", |_| begun.elapsed().as_millis() > 500);
        assert_eq!(b.status("airplay").text, code, "{row}");
    }
    // the User gives them another one
    b.core.press("net", "renamed");
    b.until("anew", |b| b.status("airplay").text == "Waiting");
}

#[test]
fn with_an_aircraft_the_page_says_why_not() {
    let mut b = Bench::new("play-dji", &["net", "airplay"], goggles);
    b.on("airplay");
    b.until("waiting", |b| b.status("airplay").text == "Waiting");
    let blocked = |b: &Bench, why: &str| {
        let status = b.status("airplay");
        status.text == "Not available" && status.detail.contains(why)
    };
    dji(&b.dir, "linked=1\nlost=0");
    b.until("blocked", |b| blocked(b, "drone connected"));
    assert_eq!(
        b.status("airplay").tone,
        Tone::Quiet,
        "Home would announce it"
    );
    assert_eq!(ask(&b, "POST", "/pair-pin-start").unwrap(), "RTSP/1.0 403");
    // before it is asked: this does not count, also not when the question comes at the same moment
    b.core.press("airplay", "vouch");
    dji(&b.dir, "linked=-1\nlost=0");
    b.until("asked", |b| blocked(b, "status unknown"));
    let rows = |b: &Bench| {
        let page = b.core.view().find(|p| p.id == "airplay").unwrap().page;
        page.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>()
    };
    b.until("a row for it", |b| rows(b) == ["vouch", "forget"]);
    b.core.press("airplay", "vouch");
    b.until("waiting", |b| b.status("airplay").text == "Waiting");
    b.until("no row", |b| rows(b) == ["forget"]);

    dji(&b.dir, "linked=0\narmed=1\nlost=1\naloft=1");
    b.until("armed", |b| blocked(b, "rone armed"));
    b.until("nothing to answer", |b| rows(b) == ["forget"]);
    // one that was lost: another question, and the answer ends when AirPlay is off
    dji(&b.dir, "linked=0\narmed=-1\nlost=1\naloft=1");
    for _ in 0..2 {
        b.until("asked", |b| blocked(b, "lost while armed"));
        b.until("a row for it", |b| rows(b) == ["landed", "forget"]);
        let page = b.core.view().find(|p| p.id == "airplay").unwrap().page;
        assert!(page.note.ends_with("Drone on the ground?"), "{}", page.note);
        b.core.press("airplay", "landed");
        b.until("waiting", |b| b.status("airplay").text == "Waiting");
        b.off("airplay");
        b.on("airplay");
    }
    b.off("airplay");
}

#[test]
fn a_taken_port_is_told() {
    let mut b = Bench::new("play-taken", &["net", "airplay"], goggles);
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    fs::write(b.dir.join("port"), port.to_string()).unwrap();
    b.core.switch("airplay", true);
    b.fails("airplay", "Port in use by another program");
}
