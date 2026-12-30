mod bench;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use bench::Bench;
use tg_core::Phase;
use tg_plugin::{login, Tone};

const FILE: &str = "/f/100MEDIA/a.MP4";
const LIVE: &str = "/screen/live";
const WATCHED: &str = "Screen being viewed";
const FIRST: &str = "made up:1";
/// printf 'goggles:made up:1' | base64, and with a 2
const LOGINS: [&str; 2] = ["Z29nZ2xlczptYWRlIHVwOjE=", "Z29nZ2xlczptYWRlIHVwOjI="];

fn card(dir: &Path) {
    fs::create_dir_all(dir.join("DCIM/100MEDIA")).unwrap();
    fs::write(dir.join("DCIM/100MEDIA/a.MP4"), "0123456789").unwrap();
    // Home says that there is no aircraft
    for (file, text) in [
        ("proc/sys/kernel/random/boot_id", "this-start\n"),
        ("proc/5/stat", ""),
        ("proc/uptime", "100.00 1.00\n"),
        ("vendor/tinkerglass/current/mods/home/mod.json", ""),
    ] {
        fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        fs::write(dir.join(file), text).unwrap();
    }
    dji(dir, "linked=0\narmed=0\nlost=0");
    // a panel, whose picture is in the memory
    let folder = dir.join("proc/display");
    fs::create_dir_all(&folder).unwrap();
    let planes = include_str!("../../panel/testdata/plane.txt");
    fs::write(folder.join("plane"), planes).unwrap();
    let registers = include_str!("../../panel/testdata/regcfg.txt");
    fs::write(folder.join("regcfg"), registers).unwrap();
    fs::create_dir_all(dir.join("dev")).unwrap();
    let memory = fs::File::create(dir.join("dev/mem")).unwrap();
    memory.set_len(1 << 33).unwrap();
}

fn dji(dir: &Path, says: &str) {
    let folder = dir.join("data/tinkerglass/run/radio");
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("dji"),
        format!("boot=this-start\npid=5\n{says}\nat=100000\n"),
    )
    .unwrap();
}

fn on(name: &str) -> Bench {
    let mut b = Bench::new(name, &["net", "airdrop", "share"], card);
    b.core.set_login(login::PASSWORD, FIRST).unwrap();
    b.on("airdrop");
    b.until("served", served);
    // it follows: before that the screen is closed
    b.until("shared", |b| b.phase("share") == Phase::On);
    b
}

fn served(b: &Bench) -> bool {
    b.status("airdrop").tone == Tone::Good
}

/// What its page lists, the names first.
fn addresses(b: &Bench) -> Vec<String> {
    let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
    page.rows.iter().map(|r| r.value.clone()).collect()
}

/// The number and port, as the goggles show them.
fn address(b: &Bench) -> String {
    let shown = addresses(b).pop().unwrap();
    shown.strip_prefix("http://").unwrap().into()
}

fn ask(address: &str, path: &str, login: &str) -> Option<TcpStream> {
    let mut stream = TcpStream::connect(address).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let head = format!("GET {path} HTTP/1.1\r\nHost: {address}\r\nX-Goggles: 1\r\n");
    write!(stream, "{head}Authorization: Basic {login}\r\n\r\n").ok()?;
    Some(stream)
}

fn rest(mut stream: TcpStream) -> String {
    let mut all = vec![];
    stream.read_to_end(&mut all).unwrap();
    String::from_utf8_lossy(&all).into_owned()
}

/// `None`: nobody answers.
fn get(address: &str, path: &str) -> Option<String> {
    ask(address, path, LOGINS[0]).map(rest)
}

fn downloads(b: &Bench) -> bool {
    get(&address(b), FILE)
        .is_some_and(|got| got.starts_with("HTTP/1.1 200") && got.ends_with("0123456789"))
}

#[test]
fn it_brings_the_network_up_and_serves_until_it_is_off() {
    let mut b = on("air-on");
    assert_eq!(b.phase("net"), Phase::On);
    assert!(downloads(&b));
    let at = address(&b);
    let port = at.split_once(':').unwrap().1;
    let named = format!("http://attic-goggles.local:{port}");
    let shown = |b: &Bench| (b.status("airdrop").text, b.status("airdrop").detail);
    assert_eq!(shown(&b), (named.clone(), at.clone()));
    // the name that all goggles have comes a little later. Who is there stays
    let watches = ask(&at, LIVE, LOGINS[0]).unwrap();
    b.until("watched", |b| b.status("airdrop").detail == WATCHED);
    b.core.press("net", "shared");
    let shared = format!("http://goggles.local:{port}");
    b.until("both names", |b| b.status("airdrop").text == shared);
    assert_eq!(
        addresses(&b),
        [shared.clone(), named, format!("http://{at}")]
    );
    assert_eq!(b.status("airdrop").detail, WATCHED);
    // somebody else may have them: then only the number counts, and still nobody has to go
    b.core.press("net", "doubted");
    b.until("no name", |b| {
        b.status("airdrop").text == format!("http://{at}")
    });
    assert_eq!(b.status("airdrop").detail, WATCHED);
    b.core.press("net", "shared");
    b.until("both again", |b| b.status("airdrop").text == shared);
    drop(watches);
    let both = format!("attic-goggles.local:{port}  ·  {at}");
    b.until("nobody watches", |b| {
        shown(b) == (shared.clone(), both.clone())
    });
    b.off("airdrop");
    assert_eq!(get(&at, FILE), None);
}

#[test]
fn a_port_that_is_taken_is_said() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = taken.local_addr().unwrap();
    let mut b = Bench::new("air-port", &["net", "airdrop", "share"], card);
    fs::write(b.dir.join("web"), address.port().to_string()).unwrap();
    b.core.set_login(login::PASSWORD, FIRST).unwrap();
    b.core.switch("airdrop", true);
    let why = TcpListener::bind(address).unwrap_err();
    let port = address.port();
    b.fails("airdrop", &format!("Port {port} not available: {why}"));
}

#[test]
fn nobody_gets_in_without_a_password() {
    let mut b = Bench::new("air-none", &["net", "airdrop", "share"], card);
    b.on("airdrop");
    let asks = |b: &Bench| b.status("airdrop").text == login::MISSING.0;
    b.until("asks for one", asks);
    b.core.set_login(login::PASSWORD, FIRST).unwrap();
    b.until("served", served);
    let at = address(&b);
    assert!(downloads(&b));
    b.core.set_login(login::PASSWORD, "").unwrap();
    b.until("asks again", asks);
    assert_eq!(get(&at, FILE), None);
}

#[test]
fn a_new_password_counts_at_once() {
    let mut b = on("air-new");
    let at = address(&b);
    let watches = ask(&at, LIVE, LOGINS[0]).unwrap();
    b.until("watched", |b| b.status("airdrop").detail == WATCHED);
    b.core.set_login(login::PASSWORD, "made up:2").unwrap();
    b.until("served", |b| served(b) && address(b) != at);
    rest(watches);
    assert!(get(&address(&b), FILE).unwrap().starts_with("HTTP/1.1 401"));
    let new = ask(&address(&b), FILE, LOGINS[1]).unwrap();
    assert!(rest(new).ends_with("0123456789"));
}

/// The settings and the links of the feed are there only with the program that makes it.
#[test]
fn the_feed_is_a_word_only_where_there_is_one() {
    let mut b = on("air-feed");
    let rows = |b: &Bench| -> Vec<String> {
        let page = &b.core.view().find(|p| p.id == "share").unwrap().page;
        page.rows.iter().map(|r| r.id.clone()).collect()
    };
    let has = |b: &Bench, id: &str| rows(b).iter().any(|r| r == id);
    b.until("its link", |b| has(b, "link"));
    let is_set = b.core.set("share", "feed", "Off").is_ok();
    assert_eq!(is_set, cfg!(feature = "feed"));
    if !is_set {
        assert!(!has(&b, "link-feed"));
        return;
    }
    b.until("no link of the feed", |b| !has(b, "link-feed"));
    b.core.set("share", "feed", "With password").unwrap();
    b.until("both links", |b| has(b, "link-feed") && has(b, "link"));
    b.core.set("share", "view", "Off").unwrap();
    b.until("one link", |b| has(b, "link-feed") && !has(b, "link"));
    let refused = get(&address(&b), "/live.mp4").unwrap();
    assert!(refused.ends_with("Whole goggles view is off"), "{refused}");
}

/// The page for who has no login comes and goes with its switch, which is off at first: with the feed that is Sharing's setting.
#[test]
fn a_video_without_login_only_when_it_is_switched_on() {
    let mut b = on("airdrop-video");
    // `None`: it is just being started again
    let first = |b: &Bench| {
        let mut line = TcpStream::connect(address(b)).ok()?;
        let head = format!("GET / HTTP/1.1\r\nHost: {}\r\n\r\n", address(b));
        line.write_all(head.as_bytes()).ok()?;
        rest(line).split(' ').nth(1).map(String::from)
    };
    assert_eq!(first(&b).as_deref(), Some("401"));
    let (id, key, off) = if plugin_share::HAS_FEED {
        ("share", "feed", "With password")
    } else {
        ("airdrop", "video", "off")
    };
    let on = if off == "off" { "on" } else { "Open" };
    for (value, status) in [(on, "200"), (off, "401")] {
        b.core.set(id, key, value).unwrap();
        b.until("its first page", |b| {
            served(b) && first(b).as_deref() == Some(status)
        });
    }
}

/// One part of the live picture: its kind, and what it holds.
fn part(from: &mut TcpStream) -> (u8, Vec<u8>) {
    let mut long = [0; 4];
    from.read_exact(&mut long).unwrap();
    let mut part = vec![0; u32::from_le_bytes(long) as usize];
    from.read_exact(&mut part).unwrap();
    (part[0], part.split_off(1))
}

fn head(stream: &mut TcpStream) -> String {
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        let mut one = [0];
        stream.read_exact(&mut one).unwrap();
        head.extend(one);
    }
    String::from_utf8(head).unwrap()
}

#[test]
fn the_screen_is_shown_until_an_aircraft_is_there() {
    let mut b = on("air-screen");
    let at = address(&b);
    let mut watches = ask(&at, LIVE, LOGINS[0]).unwrap();
    assert!(head(&mut watches).starts_with("HTTP/1.1 200"));
    let mut top = 0;
    while top < 360 {
        let (kind, strip) = part(&mut watches);
        if kind != b'P' {
            continue;
        }
        let number = |i: usize| usize::from(u16::from_le_bytes([strip[i], strip[i + 1]]));
        assert_eq!((number(0), number(2), number(4)), (640, 360, top));
        assert!(strip[6..].starts_with(&[0xff, 0xd8]) && strip.ends_with(&[0xff, 0xd9]));
        top += 48;
    }
    // nothing changes: only the sign of life
    assert_eq!(part(&mut watches), (b'T', vec![]));
    b.until("said", |b| b.status("airdrop").detail == WATCHED);
    assert!(downloads(&b), "another one gets its recordings");
    dji(&b.dir, "linked=0\narmed=1\nlost=0");
    rest(watches);
    let refused = get(&at, LIVE).unwrap();
    assert!(refused.starts_with("HTTP/1.1 503") && refused.contains("Drone armed"));
    dji(&b.dir, "linked=0\narmed=0\nlost=0");
    b.until("nobody watches", |b| b.status("airdrop").detail == at);
}

#[test]
fn only_a_few_watch_at_once() {
    let b = on("air-few");
    let at = address(&b);
    let _watch: Vec<_> = (0..3)
        .map(|_| {
            let mut one = ask(&at, LIVE, LOGINS[0]).unwrap();
            head(&mut one);
            one
        })
        .collect();
    assert!(get(&at, LIVE).unwrap().starts_with("HTTP/1.1 503"));
    assert!(downloads(&b));
}

#[test]
fn a_recording_pauses_it() {
    let mut b = on("air-recording");
    let at = address(&b);
    let process = b.dir.join("proc/200");
    fs::create_dir_all(process.join("fd")).unwrap();
    // without its flags it counts as written
    std::os::unix::fs::symlink(b.dir.join("DCIM/100MEDIA/a.MP4"), process.join("fd/7")).unwrap();
    b.until("paused", |b| {
        b.status("airdrop").detail.contains("recording")
    });
    assert_eq!(
        b.status("airdrop").tone,
        Tone::Quiet,
        "Home would announce it"
    );
    assert!(get(&at, FILE).unwrap().starts_with("HTTP/1.1 503"));
    fs::remove_dir_all(process).unwrap();
    b.until("on again", served);
}

#[test]
fn an_aircraft_pauses_it() {
    let mut b = on("air-aircraft");
    let at = address(&b);
    for (rest, why) in [
        ("linked=1\narmed=0\nlost=0\nlosses=1", "drone connected"),
        ("linked=0\narmed=1\nlost=0", "Drone armed"),
        ("linked=0\narmed=0\nlost=2", "connection lost"),
        ("linked=-1", "Starting"),
    ] {
        dji(&b.dir, rest);
        b.until(why, |b| b.status("airdrop").detail.contains(why));
        assert_eq!(
            b.status("airdrop").tone,
            Tone::Quiet,
            "Home would announce it"
        );
        let refused = get(&at, FILE).unwrap();
        assert!(refused.starts_with("HTTP/1.1 503") && refused.contains(why));
        dji(&b.dir, "linked=0\narmed=0\nlost=0");
        b.until("on again", |b| b.status("airdrop").tone == Tone::Good);
        assert!(downloads(&b));
    }
}

#[test]
fn a_card_can_come_and_go() {
    let mut b = on("air-card");
    let (card, gone) = (b.dir.join("DCIM"), b.dir.join("gone"));
    let at = address(&b);
    fs::rename(&card, &gone).unwrap();
    assert!(get(&at, FILE).unwrap().starts_with("HTTP/1.1 404"));
    fs::rename(&gone, &card).unwrap();
    assert!(downloads(&b));
    // switched on without one
    b.off("airdrop");
    fs::rename(&card, &gone).unwrap();
    b.on("airdrop");
    b.until("served", served);
    fs::rename(&gone, &card).unwrap();
    assert!(downloads(&b));
}

#[test]
fn it_ends_with_the_network_and_comes_back_with_it() {
    let mut b = on("air-network");
    let at = address(&b);
    b.core.press("net", "gone");
    b.until("waiting", |b| b.phase("airdrop") == Phase::Waiting);
    assert_eq!(get(&at, FILE), None);
    b.core.press("net", "127.0.0.1");
    b.until("back", |b| b.status("airdrop").tone == Tone::Good);
}

/// Only Linux has more than one such address without asking.
#[test]
#[cfg(target_os = "linux")]
fn it_moves_with_the_network() {
    let mut b = on("air-moves");
    let at = address(&b);
    b.core.press("net", "127.0.0.2");
    b.until("moved", |b| address(b).starts_with("127.0.0.2:"));
    assert_eq!(get(&at, FILE), None);
    assert!(downloads(&b));
}

#[test]
fn the_page_has_the_goggles_name() {
    let mut b = on("air-name");
    let at = address(&b);
    assert!(get(&at, "/").unwrap().contains(">Attic Goggles</small>"));
    b.core.press("net", "renamed");
    b.until("again", |b| served(b) && address(b) != at);
    let page = get(&address(&b), "/").unwrap();
    assert!(page.contains(">Mia&#39;s &lt;3</small>"));
}
