mod bench;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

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

fn password(b: &mut Bench, password: &str) {
    b.core.set_login(login::PASSWORD, password).unwrap();
}

/// What the sharing service's page says instead of links. `None`: there are links.
fn no_link(b: &Bench) -> Option<String> {
    let page = &b.core.view().find(|p| p.id == "share").unwrap().page;
    let row = page.rows.iter().find(|r| r.id == "no-web")?;
    Some(row.value.clone())
}

/// What its page lists, the names first.
fn addresses(b: &Bench) -> Vec<String> {
    let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
    let is_one = |r: &&tg_plugin::Row| r.id.starts_with("address") || r.id == "usb";
    page.rows
        .iter()
        .filter(is_one)
        .map(|r| r.value.clone())
        .collect()
}

/// The number and port, as the goggles show them.
fn address(b: &Bench) -> String {
    let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
    let row = page.rows.iter().find(|r| r.label == "IP address").unwrap();
    row.value.strip_prefix("http://").unwrap().into()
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
    // the adapter on the cable is off as delivered, and the switch says that it does nothing yet
    let info = b.core.view().find(|p| p.id == "airdrop").unwrap().info;
    let usb = info.settings.iter().find(|s| s.key == "usb").unwrap();
    let said = (usb.default.as_str(), usb.help.as_str());
    assert_eq!(said, ("off", "Not available"));
    assert_eq!(shown(&b), (named.clone(), at.clone()));
    b.core.set("airdrop", "usb", "on").unwrap();
    let rows = |b: &Bench| {
        let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
        page.rows.clone()
    };
    let labels: Vec<_> = rows(&b).into_iter().map(|r| r.label).collect();
    assert_eq!(
        labels,
        [
            "Wi-Fi address",
            "IP address",
            "USB address",
            "Remote control"
        ]
    );
    assert_eq!(rows(&b)[0].help, "", "they have a name");
    let help = |b: &Bench| {
        let usb = rows(b).into_iter().find(|r| r.id == "usb");
        usb.unwrap().help
    };
    b.until("USB refuses", |b| help(b) == "Not available");
    assert_eq!(shown(&b), (named, at.clone()), "no address over USB");
    // somebody else has the name already. Who is there stays
    let watches = ask(&at, LIVE, LOGINS[0]).unwrap();
    b.until("watched", |b| b.status("airdrop").detail == WATCHED);
    b.core.press("net", "taken");
    let other = format!("http://attic-goggles-2.local:{port}");
    b.until("the other name", |b| b.status("airdrop").text == other);
    let (number, usb) = (format!("http://{at}"), "http://goggles.local");
    assert_eq!(addresses(&b), [&other, &number, usb]);
    assert_eq!(b.status("airdrop").detail, WATCHED);
    // somebody else may have them: then only the number counts, and still nobody has to go
    b.core.press("net", "doubted");
    b.until("no name", |b| {
        b.status("airdrop").text == format!("http://{at}")
    });
    assert_eq!(b.status("airdrop").detail, WATCHED);
    assert_eq!(addresses(&b), [&number, usb]);
    b.core.press("net", "taken");
    b.until("a name again", |b| b.status("airdrop").text == other);
    drop(watches);
    b.until("nobody watches", |b| {
        shown(b) == (other.clone(), at.clone())
    });
    // without a name of their own: how to get one. Who has one that no address can be made of is not told to choose one
    let device = "http://goggles-4a1f.local:";
    for (row, help) in [
        ("only the device", ""),
        ("unnamed", "Own name: General, Device"),
        ("not latin", ""),
    ] {
        b.core.press("net", row);
        b.until(row, |b| {
            b.status("airdrop").text.starts_with(device) && rows(b)[0].help == help
        });
    }
    // the adapter on the cable has a switch, and nobody has to go for it
    let watches = ask(&address(&b), LIVE, LOGINS[0]).unwrap();
    b.until("watched", |b| b.status("airdrop").detail == WATCHED);
    b.core.set("airdrop", "usb", "off").unwrap();
    b.until("USB is off", |b| help(b) == "USB network off");
    b.core.set("airdrop", "usb", "on").unwrap();
    b.until("refused again", |b| help(b) == "Not available");
    assert_eq!(b.status("airdrop").detail, WATCHED);
    drop(watches);
    b.off("airdrop");
    assert_eq!(get(&at, FILE), None);
}

/// Everybody there gets the recordings: Home says it at the switch, by this row.
#[test]
fn a_network_without_a_login_is_told() {
    let mut b = on("air-open");
    let said = |b: &Bench| {
        let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
        let row = page.rows.iter().find(|r| r.id == "no-password");
        row.map(|r| r.state.clone())
    };
    assert_eq!(said(&b), None);
    b.core.press("net", "trusted");
    b.until("it is said", |b| said(b).is_some());
    let words = "No password: open to this Wi-Fi";
    assert_eq!(said(&b).as_deref(), Some(words));
    b.core.press("net", "taken");
    b.until("not any more", |b| said(b).is_none());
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
    let why = format!("Port {port} not available: {why}");
    b.until("said", |b| b.status("airdrop").detail == why);
    assert_eq!(b.status("airdrop").tone, Tone::Warning);
    assert!(over_usb(&b, "/").unwrap().starts_with("HTTP/1.1 200"));
    // it tries again by itself
    drop(taken);
    b.until("served", served);
    assert!(downloads(&b));
}

#[test]
fn nobody_gets_in_without_a_password() {
    let mut b = Bench::new("air-none", &["net", "airdrop", "share"], card);
    b.on("airdrop");
    let asks = |b: &Bench| b.status("airdrop").text == login::MISSING.0;
    b.until("asks for one", asks);
    assert!(over_usb(&b, "/").unwrap().starts_with("HTTP/1.1 200"));
    assert_eq!(listening(&b), 0, "in no network");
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
    assert!(refused.ends_with("Goggles view is off"), "{refused}");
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
fn the_screen_is_shown_also_with_an_aircraft_to_who_is_logged_in() {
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
    b.until("armed", |b| {
        b.status("airdrop").detail.contains("Drone armed")
    });
    // it goes on, longer than anything that was on its way
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(2) {
        part(&mut watches);
    }
    let mut another = ask(&at, LIVE, LOGINS[0]).unwrap();
    assert!(head(&mut another).starts_with("HTTP/1.1 200"));
    let refused = get(&at, FILE).unwrap();
    assert!(refused.starts_with("HTTP/1.1 503") && refused.contains("Drone armed"));
    drop((watches, another));
    dji(&b.dir, "linked=0\narmed=0\nlost=0");
    b.until("nobody watches", |b| {
        b.status("airdrop").detail.starts_with(&at)
    });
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
        ("linked=0\narmed=0\nlost=2\naloft=2", "lost while armed"),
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
fn the_network_goes_and_comes_back_and_usb_goes_on() {
    let mut b = on("air-network");
    let at = address(&b);
    let big = fs::File::create(b.dir.join("DCIM/big.MP4")).unwrap();
    big.set_len(BIG).unwrap();
    let mut usb = ask_usb(&b, "/f/big.MP4").unwrap();
    // slower than the network changes
    let loads = std::thread::spawn(move || {
        let (mut all, mut piece) = (0, vec![0; 64 * 1024]);
        while let Ok(n @ 1..) = usb.read(&mut piece) {
            all += n as u64;
            std::thread::sleep(Duration::from_millis(3));
        }
        all
    });
    for _ in 0..2 {
        b.core.press("net", "gone");
        b.until("USB only", |b| b.status("airdrop").text == "USB only");
        assert_eq!(b.phase("airdrop"), Phase::On);
        assert_eq!(get(&at, FILE), None);
        assert_eq!(listening(&b), 0);
        assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
        b.core.press("net", "127.0.0.1");
        b.until("back", served);
        assert!(downloads(&b));
    }
    assert!(
        !loads.is_finished(),
        "the test changes the network too late"
    );
    assert!(loads.join().unwrap() > BIG);
}

const BIG: u64 = 64 * 1024 * 1024;

/// As `adb` brings it.
fn ask_usb(b: &Bench, path: &str) -> Option<UnixStream> {
    let mut stream = UnixStream::connect(b.dir.join("run/airdrop/usb.sock")).ok()?;
    let soon = Some(Duration::from_secs(10));
    stream.set_read_timeout(soon).unwrap();
    let host = "goggles.localhost:7333";
    write!(stream, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").ok()?;
    Some(stream)
}

/// `None`: nobody answers.
fn over_usb(b: &Bench, path: &str) -> Option<String> {
    let mut all = vec![];
    ask_usb(b, path)?.read_to_end(&mut all).unwrap();
    Some(String::from_utf8_lossy(&all).into_owned())
}

/// Ports in any network that the web page's program listens at, as the system says it.
#[cfg(not(target_os = "linux"))]
fn listening(b: &Bench) -> usize {
    let socket = b.dir.join("run/airdrop/usb.sock");
    let ask = |args: &[&str]| {
        let out = std::process::Command::new("lsof")
            .args(args)
            .output()
            .expect("lsof");
        String::from_utf8(out.stdout).unwrap()
    };
    let who = ask(&["-t", socket.to_str().unwrap()]);
    let who = who.lines().next().expect("nobody has the USB socket");
    let all = ask(&["-nP", "-a", "-p", who, "-iTCP", "-sTCP:LISTEN", "-Fn"]);
    all.lines().filter(|l| l.starts_with('n')).count()
}

#[cfg(target_os = "linux")]
fn listening(b: &Bench) -> usize {
    let folder = format!("{}/run/airdrop", b.dir.display());
    let is_it = |p: &std::path::PathBuf| {
        let read = |file| fs::read(p.join(file)).unwrap_or_default();
        let (args, given) = (read("cmdline"), read("environ"));
        args.ends_with(b"\0airdrop\0") && String::from_utf8_lossy(&given).contains(&folder)
    };
    let all = fs::read_dir("/proc").unwrap().flatten().map(|p| p.path());
    let who = all.into_iter().find(is_it).expect("the web page's program");
    let own = fs::read_dir(who.join("fd")).unwrap().flatten();
    let own: Vec<_> = own.filter_map(|f| fs::read_link(f.path()).ok()).collect();
    let tables = ["net/tcp", "net/tcp6"].map(|t| fs::read_to_string(who.join(t)).unwrap());
    let lines = tables.iter().flat_map(|t| t.lines().skip(1));
    let words = lines.map(|l| l.split_whitespace().collect::<Vec<_>>());
    // 0A: it listens
    let listens = words.filter(|w| w[3] == "0A");
    let sockets = listens.map(|w| format!("socket:[{}]", w[9]));
    sockets
        .filter(|s| own.iter().any(|o| o.to_str() == Some(s)))
        .count()
}

#[test]
fn over_usb_where_there_never_was_a_network() {
    let mut b = Bench::new("air-usb", &["airdrop", "share"], card);
    b.on("airdrop");
    b.until("asks", |b| b.status("airdrop").text == login::MISSING.0);
    assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
    b.core.set_login(login::PASSWORD, FIRST).unwrap();
    b.until("USB only", |b| b.status("airdrop").text == "USB only");
    b.until("shared", |b| b.phase("share") == Phase::On);
    assert_eq!(b.status("airdrop").detail, "No network connection");
    assert_eq!(addresses(&b), ["http://goggles.local"]);
    assert!(over_usb(&b, "/").unwrap().starts_with("HTTP/1.1 200"));
    assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
    assert_eq!(listening(&b), 0);
    b.off("airdrop");
    assert_eq!(over_usb(&b, "/"), None);
}

/// A folder is where this socket has to be. Why that does not open.
fn blocked(dir: &Path, socket: &str) -> String {
    let socket = dir.join("run").join(socket);
    fs::create_dir_all(&socket).unwrap();
    fs::remove_file(&socket).unwrap_err().to_string()
}

#[test]
fn over_usb_also_when_sharing_does_not_start() {
    let mut b = Bench::new("air-alone", &["airdrop", "share"], card);
    let why = blocked(&b.dir, "share/share.sock");
    password(&mut b, FIRST);
    b.on("airdrop");
    b.fails("share", &why);
    assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
}

/// It says that nobody can reach it, not that USB works, and the Wi-Fi goes on by itself.
#[test]
fn without_usb_and_without_a_network_it_says_so() {
    let mut b = Bench::new("air-neither", &["net", "airdrop", "share"], card);
    let why = blocked(&b.dir, "airdrop/usb.sock");
    let why = format!("USB not available: {why}");
    password(&mut b, FIRST);
    b.on("airdrop");
    b.until("served", served);
    assert!(downloads(&b));
    b.core.press("net", "gone");
    b.until("said", |b| b.status("airdrop").detail == why);
    let status = b.status("airdrop");
    assert_eq!(
        (status.text.as_str(), status.tone),
        ("Not available", Tone::Warning)
    );
    assert_eq!(addresses(&b), [""; 0]);
    // also when it begins so
    b.off("airdrop");
    b.on("airdrop");
    b.until("said again", |b| b.status("airdrop").detail == why);
    b.core.press("net", "127.0.0.1");
    b.until("back", served);
    assert!(downloads(&b));
}

/// An address that the goggles do not have any more, while the network says it is up: at the start, and with a new password.
#[test]
fn a_door_that_does_not_open_at_the_start_leaves_usb() {
    let mut b = Bench::new("air-stale", &["net", "airdrop", "share"], card);
    password(&mut b, FIRST);
    b.on("net");
    b.core.press("net", STALE);
    b.until("stale", |b| {
        b.core.network().is_some_and(|n| n.address == STALE)
    });
    b.core.switch("airdrop", true);
    let shut = |b: &Bench| {
        let status = b.status("airdrop");
        status.text == "USB only" && status.detail.starts_with("Port ")
    };
    let usb_only = |b: &mut Bench| {
        b.until("only over USB", |b| {
            b.phase("airdrop") == Phase::On && shut(b)
        });
        assert_eq!(b.status("airdrop").tone, Tone::Warning);
        assert!(over_usb(b, FILE).unwrap().ends_with("0123456789"));
        assert_eq!(listening(b), 0);
        b.until("shared", |b| b.phase("share") == Phase::On);
        let says = Some("Web page over USB only".to_string());
        b.until("no link", |b| no_link(b) == says);
    };
    usb_only(&mut b);
    // a setting opens it again, and nothing ends with that
    password(&mut b, "made up:2");
    let heard = std::time::Instant::now() + Duration::from_secs(1);
    b.until("heard", |_| std::time::Instant::now() > heard);
    usb_only(&mut b);
    b.core.press("net", "127.0.0.1");
    b.until("served", served);
    b.until("links", |b| no_link(b).is_none());
    b.core.press("net", STALE);
    usb_only(&mut b);
    // nor does one that is none at all leave the door before open
    b.core.press("net", "127.0.0.1");
    b.until("served", served);
    let at = address(&b);
    b.core.press("net", "nonsense");
    b.until("USB only", |b| b.status("airdrop").text == "USB only");
    assert!(b
        .status("airdrop")
        .detail
        .starts_with("Network address not valid: "));
    assert_eq!((get(&at, FILE), listening(&b)), (None, 0));
    assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
}

/// Nobody has it: it is only for writing about networks (RFC 5737).
const STALE: &str = "192.0.2.1";

/// It tries every 5 seconds, and the log is small. The core writes it to the errors of its program, so that is another run of this one.
#[test]
fn a_port_that_stays_taken_is_in_the_log_once() {
    const NAME: &str = "a_port_that_stays_taken_is_in_the_log_once";
    if std::env::var_os("AIRDROP_LOGS").is_none() {
        let own = std::env::current_exe().unwrap();
        let out = std::process::Command::new(own)
            .args(["--exact", NAME, "--nocapture"])
            .env("AIRDROP_LOGS", "1")
            .output()
            .unwrap();
        let log = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{log}");
        let count = |what: &str| log.lines().filter(|l| l.contains(what)).count();
        assert_eq!(count("not available: "), 1, "{log}");
        assert_eq!(count("serving "), 1, "only once it serves again: {log}");
        return;
    }
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut b = Bench::new("air-log", &["net", "airdrop"], card);
    fs::write(b.dir.join("web"), port.to_string()).unwrap();
    password(&mut b, FIRST);
    b.on("net");
    b.on("airdrop");
    let tries = std::time::Instant::now() + Duration::from_secs(12);
    b.until("tried again twice", |_| std::time::Instant::now() > tries);
    assert_eq!(b.status("airdrop").text, "USB only");
    drop(taken);
    b.until("served", served);
}

/// The User has switched the Wi-Fi off, and at power-on it stays off, too: the web page does not bring it back.
#[test]
fn with_the_wifi_switched_off_there_is_usb_only() {
    let mut b = on("air-wifi-off");
    b.core.keep_at_power_on("airdrop", true).unwrap();
    let is_so = |b: &mut Bench| {
        b.until("USB only", |b| {
            let status = b.status("airdrop");
            (&*status.text, &*status.detail) == ("USB only", "Wi-Fi is off")
        });
        b.until("off", |b| b.phase("net") == Phase::Off);
        b.until("shared", |b| b.phase("share") == Phase::On);
        assert_eq!(b.status("airdrop").tone, Tone::Quiet);
        assert_eq!((b.phase("airdrop"), listening(b)), (Phase::On, 0));
        assert!(over_usb(b, FILE).unwrap().ends_with("0123456789"));
    };
    // who loads over USB sees nothing of it
    let mut loads = ask_usb(&b, FILE).unwrap();
    b.core.switch("net", false);
    is_so(&mut b);
    let mut got = String::new();
    loads.read_to_string(&mut got).unwrap();
    assert!(got.ends_with("0123456789"));

    b.off("airdrop");
    b.on("airdrop");
    is_so(&mut b);
    b.core = Bench::open(&b.dir);
    b.core.power_on();
    is_so(&mut b);
    b.on("net");
    b.until("served", served);
    assert!(downloads(&b));
    // out of reach is something else
    b.core.press("net", "gone");
    b.until("said", |b| {
        b.status("airdrop").detail == "No network connection"
    });
}

/// Faster than anybody looks: the last word of the network counts, and who loads over USB sees nothing of it.
#[test]
fn a_network_that_flaps_ends_as_it_is_last() {
    let mut b = on("air-flaps");
    let big = fs::File::create(b.dir.join("DCIM/big.MP4")).unwrap();
    big.set_len(BIG).unwrap();
    let mut usb = ask_usb(&b, "/f/big.MP4").unwrap();
    let loads = std::thread::spawn(move || {
        let mut all = vec![];
        usb.read_to_end(&mut all).unwrap();
        all.len() as u64
    });
    for last in ["gone", "127.0.0.1", "gone", "127.0.0.1"] {
        for _ in 0..40 {
            b.core.press("net", "gone");
            b.core.press("net", "127.0.0.1");
            b.core.step();
        }
        b.core.press("net", last);
        let is_up = last != "gone";
        b.until(last, |b| {
            let is_so = b.core.network().is_some() == is_up && served(b) == is_up;
            is_so && listening(b) == usize::from(is_up) && (!is_up || downloads(b))
        });
        assert_eq!(b.phase("airdrop"), Phase::On);
        assert!(over_usb(&b, FILE).unwrap().ends_with("0123456789"));
    }
    assert!(loads.join().unwrap() > BIG);
}

#[test]
fn off_shuts_both() {
    let mut b = on("air-off");
    let at = address(&b);
    assert_eq!(listening(&b), 1);
    assert!(over_usb(&b, "/").is_some() && get(&at, "/").is_some());
    b.off("airdrop");
    assert_eq!((over_usb(&b, "/"), get(&at, "/")), (None, None));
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

/// Goggles that had the goggles view open to everybody: that choice is gone, and it asks for the login. Nothing else of theirs is lost.
#[test]
fn a_view_that_was_open_asks_for_the_login() {
    let mut b = Bench::new("air-was-open", &["airdrop", "share"], |dir| {
        card(dir);
        let old = r#"{"at_power_on":["airdrop"],"settings":{"airdrop":{"access":"-"},"share":{"view":"Open","link":"Lasting"}}}"#;
        fs::write(dir.join("choices.json"), old).unwrap();
    });
    let is = |core: &tg_core::Supervisor| {
        let share = core.settings("share");
        (share["view"].clone(), share["link"].clone())
    };
    let strict = ("With password".to_owned(), "Lasting".to_owned());
    assert_eq!(is(&b.core), strict);
    // nor does it come back with another choice, or after the goggles were off
    assert!(b.core.set("share", "view", "Open").is_err());
    b.core.set("share", "link", "Until restart").unwrap();
    b.core.set("share", "link", "Lasting").unwrap();
    b.core = Bench::open(&b.dir);
    assert_eq!(is(&b.core), strict);
    assert_eq!(b.core.chosen("airdrop", "access"), Some("-"));
}

/// Switched off with a drone on, or in DJI's mode: the adapter is still there, and the row goes on saying so.
#[test]
fn an_adapter_that_is_still_in_usb_is_said_also_when_it_is_off() {
    let ours = "sys/kernel/config/usb_gadget/g1/configs/c.1/f11";
    let mut b = Bench::new("air-still", &["airdrop", "share"], |dir| {
        card(dir);
        fs::create_dir_all(dir.join(ours).parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("x", dir.join(ours)).unwrap();
    });
    let help = |b: &Bench| {
        let page = &b.core.view().find(|p| p.id == "airdrop").unwrap().page;
        let usb = page.rows.iter().find(|r| r.id == "usb");
        usb.map_or(String::new(), |r| r.help.clone())
    };
    b.on("airdrop");
    b.until("still in", |b| help(b) == "Adapter still in USB");
    fs::remove_file(b.dir.join(ours)).unwrap();
    b.until("out", |b| help(b) == "USB network off");
}
