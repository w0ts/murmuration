//! The server as a browser sees it, on this computer only.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::{symlink, MetadataExt};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tg_plugin::{login::Login, Trusted};

use crate::door::{CABLE, CABLE_SHORT};
use crate::may::Sources;
use crate::serve::{Config, Event, Server, CABLE_PLACES, PLACES, REQUEST_MAX};
use crate::testing::{Folder, Frame, Studio};

const LOOK: Duration = Duration::from_millis(50);
const IDLE: Duration = Duration::from_millis(600);
const SOON: Duration = Duration::from_secs(10);
/// printf 'mia:made up:1' | base64
const LOGIN: &str = "Authorization: Basic bWlhOm1hZGUgdXA6MQ==\r\n";
const BIG: u64 = 64 * 1024 * 1024;

struct Bench {
    all: Folder,
    server: Server,
}

/// Status line and headers, and the body.
struct Got(String, Vec<u8>);

impl Got {
    fn status(&self) -> &str {
        self.0.split(' ').nth(1).unwrap_or("nothing")
    }
    fn has(&self, header: &str) -> bool {
        self.0.lines().any(|line| line == header)
    }
    fn header(&self, name: &str) -> &str {
        self.0
            .lines()
            .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
            .unwrap()
    }
    fn body(&self) -> String {
        String::from_utf8(self.1.clone()).unwrap()
    }
}

fn config(all: &Folder, address: Ipv4Addr) -> Config {
    Config {
        name: "Mia's <Goggles> é".into(),
        host: "attic".into(),
        device: "goggles-4a1f".into(),
        names: vec!["attic".into()],
        address,
        port: 0,
        cable: Some(all.path("usb.sock")),
        group: None,
        card: Sources {
            folder: all.path("DCIM"),
            processes: all.path("proc"),
            root: None,
        },
        login: Login {
            user: "mia".into(),
            password: "made up:1".into(),
        },
        trusted: None,
        share: all.shares(all.path(""), Arc::new(Studio::closed())),
        look: LOOK,
        idle: IDLE,
        whole: IDLE,
        remote: false,
        video: false,
        most: usize::MAX,
    }
}

impl Bench {
    fn new(name: &str) -> Self {
        Self::with(name, |_| {})
    }
    fn with(name: &str, change: impl FnOnce(&mut Config)) -> Self {
        let all = Folder::new(name);
        all.write("DCIM/100MEDIA/a.MP4", b"0123456789");
        all.file("DCIM/big.MP4", BIG, 1_000_000_000);
        fs::create_dir(all.path("proc")).unwrap();
        let mut config = config(&all, Ipv4Addr::LOCALHOST);
        change(&mut config);
        Bench {
            server: Server::start(config).unwrap(),
            all,
        }
    }
    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(self.server.address).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        stream
    }
    fn send(&self, request: &str) -> TcpStream {
        let mut stream = self.connect();
        stream.write_all(request.as_bytes()).unwrap();
        stream
    }
    fn ask(&self, line: &str, headers: &str) -> Got {
        self.as_guest(line, &format!("{LOGIN}{headers}"))
    }
    fn as_guest(&self, line: &str, headers: &str) -> Got {
        rest(self.begin(line, headers))
    }
    fn begin(&self, line: &str, headers: &str) -> TcpStream {
        let host = self.server.address;
        self.send(&format!("{line} HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n"))
    }
    fn get(&self, target: &str) -> Got {
        self.ask(&format!("GET {target}"), "")
    }
    /// Another process begins to write to a recording.
    fn record(&self) {
        let fd = self.all.path("proc/200/fd");
        self.all
            .write("proc/200/fdinfo/7", b"pos:\t0\nflags:\t0100001\n");
        fs::create_dir_all(&fd).unwrap();
        symlink(self.all.path("DCIM/big.MP4"), fd.join("7")).unwrap();
    }
    fn end_recording(&self) {
        fs::remove_dir_all(self.all.path("proc/200")).unwrap();
    }
    fn hears(&self, wanted: Event) {
        let end = Instant::now() + SOON;
        while let Ok(event) = self
            .server
            .events
            .recv_timeout(end.saturating_duration_since(Instant::now()))
        {
            if event == wanted {
                return;
            }
        }
        panic!("no {wanted:?}");
    }
}

/// All that comes until the other side ends it, also when it breaks off.
fn rest(mut stream: impl Read) -> Got {
    let mut all = vec![];
    let mut piece = [0; 65536];
    while let Ok(n @ 1..) = stream.read(&mut piece) {
        all.extend_from_slice(&piece[..n]);
    }
    let end = all
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(all.len(), |at| at + 4);
    let body = all.split_off(end);
    Got(String::from_utf8(all).unwrap(), body)
}

#[test]
fn nothing_without_the_login() {
    let b = Bench::new("login");
    for path in ["/", "/f/100MEDIA/a.MP4", "/screen", "/screen.js", "/x"] {
        let got = b.as_guest(&format!("GET {path}"), "");
        assert_eq!(got.status(), "401", "{path}");
        assert!(got.has("WWW-Authenticate: Basic realm=\"Goggles\", charset=\"UTF-8\""));
        assert!(!got.body().contains("MP4") && !got.body().contains("Mia"));
    }
    let wrong = "Authorization: Basic bWlhOm1hZGUgdXA6Mg==\r\n";
    for _ in 0..3 {
        assert_eq!(b.as_guest("GET /", wrong).status(), "401");
    }
    b.hears(Event::Log("a wrong login from 127.0.0.1".into()));
    // also with the right one
    let waits = b.get("/");
    assert!(waits.status() == "429" && waits.has("Retry-After: 2"));
}

#[test]
fn nothing_for_the_pages_of_others() {
    let b = Bench::new("foreign");
    let ask = |host: &str, more: &str| {
        let head = format!("GET / HTTP/1.1\r\n{host}{LOGIN}{more}\r\n");
        rest(b.send(&head)).status().to_string()
    };
    let port = b.server.address.port();
    let named = format!("Host: attic.local:{port}\r\n");
    assert_eq!(ask(&named, ""), "200");
    // the name that all goggles have, while it is ours
    let shared = format!("Host: goggles.local:{port}\r\n");
    assert_eq!(ask(&shared, ""), "403");
    b.server.named(&["goggles".into(), "attic".into()]);
    assert_eq!(ask(&shared, ""), "200");
    b.server.named(&["goggles-2".into(), "attic".into()]);
    assert_eq!(ask(&shared, ""), "403");
    // its name has our address
    let evil = format!("Host: evil.example:{port}\r\n");
    assert_eq!((&*ask(&evil, ""), &*ask("", "")), ("403", "403"));
    assert_eq!(ask(&named, "Origin: http://evil.example\r\n"), "403");
    let live = "HEAD /screen/live";
    assert_eq!(b.ask(live, "").status(), "403", "a page of others asks so");
    assert_eq!(b.ask(live, "X-Goggles: 1\r\n").status(), "200");
}

/// As `adb` brings it from a browser on the cable.
fn over_cable(b: &Bench, line: &str, host: &str, headers: &str) -> Got {
    let mut stream = UnixStream::connect(b.all.path("usb.sock")).unwrap();
    stream.set_read_timeout(Some(SOON)).unwrap();
    let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    rest(stream)
}

#[test]
fn the_same_over_the_cable() {
    let b = Bench::new("cable");
    let get =
        |path: &str, host: &str, login: &str| over_cable(&b, &format!("GET {path}"), host, login);
    assert_eq!(get("/", CABLE, "").status(), "200");
    let page = get("/", CABLE, LOGIN);
    assert!(page.status() == "200" && page.body().contains("home.js"));
    assert_eq!(get("/f/100MEDIA/a.MP4", CABLE, LOGIN).body(), "0123456789");
    assert_eq!(get("/f/big.MP4", CABLE, LOGIN).1.len() as u64, BIG);
    assert_eq!(get("/f/100MEDIA/a.MP4", CABLE, "").body(), "0123456789");
    assert_eq!(get("/", CABLE_SHORT, "").status(), "200");
    let foreign = "Origin: http://evil.example\r\n";
    assert_eq!(get("/", CABLE, foreign).status(), "403");
    assert_eq!(get("/", CABLE_SHORT, LOGIN).status(), "200");
    // each name only on its own way
    let number = b.server.address.to_string();
    assert_eq!(get("/", &number, LOGIN).status(), "403");
    assert_eq!(get("/", "evil.example:7333", LOGIN).status(), "403");
    for name in [CABLE, CABLE_SHORT] {
        let head = format!("GET / HTTP/1.1\r\nHost: {name}\r\n{LOGIN}\r\n");
        assert_eq!(rest(b.send(&head)).status(), "403");
    }
    let mode = fs::metadata(b.all.path("usb.sock")).unwrap().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// wpa_supplicant or hostapd, made up: it says what is in the file "wifi", and nothing when that is not there.
fn wifi(all: &Folder) -> PathBuf {
    let (socket, file, busy) = (all.path("w"), all.path("wifi"), all.path("busy"));
    let door = UnixDatagram::bind(&socket).unwrap();
    std::thread::spawn(move || {
        let mut question = [0; 16];
        // until the test has removed its folder
        while let Ok((n, from)) = door.recv_from(&mut question) {
            assert_eq!(&question[..n], b"STATUS");
            // too busy for this one question
            if fs::remove_file(&busy).is_ok() {
                continue;
            }
            if let Ok(says) = fs::read(&file) {
                let _ = door.send_to_addr(&says, &from);
            }
        }
    });
    socket
}

const HOME: &str = "ssid=Attic\nid=1\nkey_mgmt=WPA2-PSK\nwpa_state=COMPLETED\n";

/// Goggles that say themselves that no drone is about
fn quiet(all: &Folder) {
    for (file, text) in [
        ("proc/sys/kernel/random/boot_id", "this-start\n"),
        ("proc/5/stat", ""),
        ("proc/uptime", "100.00 1.00\n"),
        ("vendor/tinkerglass/current/mods/home/mod.json", ""),
        (
            "data/tinkerglass/run/radio/dji",
            "boot=this-start\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n",
        ),
    ] {
        all.write(file, text.as_bytes());
    }
}

/// In the network number 1, which the user trusts.
fn trusting(name: &str, change: impl FnOnce(&mut Config)) -> Bench {
    let all = Folder::new(name);
    let trusted = Trusted {
        socket: wifi(&all),
        network: Some(1),
    };
    all.write("wifi", HOME.as_bytes());
    all.write("DCIM/100MEDIA/a.MP4", b"0123456789");
    all.file("DCIM/big.MP4", BIG, 1_000_000_000);
    // Home says that there is no aircraft
    quiet(&all);
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.trusted = Some(trusted);
    config.card.root = Some(all.path(""));
    change(&mut config);
    Bench {
        server: Server::start(config).unwrap(),
        all,
    }
}

#[test]
fn no_login_in_a_trusted_network_and_each_request_asks_again() {
    let b = trusting("t", |_| {});
    let status = || b.as_guest("GET /", "").status().to_string();
    assert_eq!(status(), "200");
    for other in [
        "ssid=Attic\nid=2\nkey_mgmt=WPA2-PSK\nwpa_state=COMPLETED\n",
        // its name, without the password
        "ssid=Attic\nid=1\nkey_mgmt=NONE\nwpa_state=COMPLETED\n",
        "id=1\nwpa_state=SCANNING\n",
        "",
    ] {
        b.all.write("wifi", other.as_bytes());
        assert_eq!(status(), "401", "{other}");
        b.all.write("wifi", HOME.as_bytes());
        assert_eq!(status(), "200");
    }
    // no answer at all
    fs::remove_file(b.all.path("wifi")).unwrap();
    assert_eq!(status(), "401");
    assert_eq!(b.get("/").status(), "200", "with the login it goes on");
    b.all.write("wifi", HOME.as_bytes());
    assert_eq!(status(), "200");
    // the user trusts it no more
    let trusted = Trusted {
        socket: b.all.path("w"),
        network: Some(1),
    };
    b.server.trusts(None);
    assert_eq!(status(), "401");
    b.server.trusts(Some(trusted));
    assert_eq!(status(), "200");
}

#[test]
fn the_hotspot_only_when_it_is_trusted() {
    let b = trusting("h", |c| c.trusted.as_mut().unwrap().network = None);
    b.all.write("wifi", b"state=ENABLED\nchannel=6\n");
    assert_eq!(b.as_guest("GET /", "").status(), "200");
    b.all.write("wifi", b"state=DISABLED\n");
    assert_eq!(b.as_guest("GET /", "").status(), "401");
    let b = Bench::new("h2");
    assert_eq!(b.as_guest("GET /", "").status(), "401");
}

#[test]
fn without_a_login_only_our_own_pages_ask_and_change() {
    let b = trusting("o", |_| {});
    let port = b.server.address.port();
    let ask = |line: &str, host: &str, more: &str| {
        let host = format!("{host}:{port}");
        let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{more}\r\n");
        rest(b.send(&head)).status().to_string()
    };
    assert_eq!(ask("GET /", "attic.local", ""), "200");
    // another site gave its own name our address
    assert_eq!(ask("GET /", "evil.example", ""), "403");
    assert_eq!(
        ask("GET /", "attic.local", "Origin: http://evil.example\r\n"),
        "403"
    );
    let page = b.as_guest("GET /settings", "");
    assert!(
        page.has("Cross-Origin-Resource-Policy: same-origin") && page.has("X-Frame-Options: DENY")
    );
    assert!(!page.0.contains("Access-Control"));
    assert!(!page.body().contains("mia") && !page.body().contains("made up"));
    let page = page.body();
    let key = page
        .split("data-token=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let change = |more: &str| ask(ASK, "attic.local", more);
    let good = format!("X-Goggles: {key}\r\nContent-Length: 0\r\n");
    assert_eq!(change(&good), "400", "it came in, and said nothing");
    assert_eq!(change("X-Goggles: 1\r\nContent-Length: 0\r\n"), "409");
    assert_eq!(change("Content-Length: 0\r\n"), "409");
    assert_eq!(
        change(&format!("Origin: http://evil.example\r\n{good}")),
        "403"
    );
    assert_eq!(ask("GET /settings/ask", "attic.local", &good), "405");
    assert_eq!(ask("HEAD /screen/live", "attic.local", ""), "403");
}

#[test]
fn who_is_there_without_a_login_goes_when_the_network_changes() {
    let b = trusting("m", |_| {});
    let mut piece = vec![0; 1 << 16];
    for silent in [false, true] {
        b.all.write("wifi", HOME.as_bytes());
        let mut guest = b.begin("GET /f/big.MP4", "");
        guest.read_exact(&mut piece).unwrap();
        // one question without an answer is not another network
        b.all.write("busy", b"");
        while b.all.path("busy").exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(4 * LOOK + Duration::from_millis(200));
        // more than was on its way
        for _ in 0..200 {
            guest.read_exact(&mut piece).unwrap();
        }
        let mut owner = b.begin("GET /f/big.MP4", LOGIN);
        owner.read_exact(&mut piece).unwrap();
        if silent {
            fs::remove_file(b.all.path("wifi")).unwrap();
        } else {
            let other = "ssid=Den\nid=0\nkey_mgmt=WPA2-PSK\nwpa_state=COMPLETED\n";
            b.all.write("wifi", other.as_bytes());
        }
        let end = Instant::now() + SOON;
        while matches!(guest.read(&mut piece), Ok(1..)) {
            assert!(Instant::now() < end, "it goes on");
        }
        for _ in 0..100 {
            owner.read_exact(&mut piece).unwrap();
        }
    }
}

#[test]
fn a_screen_with_the_login_on_it_only_for_who_has_it() {
    let b = trusting("s", |_| {});
    let live =
        |headers: &str| b.as_guest("HEAD /screen/live", &format!("X-Goggles: 1\r\n{headers}"));
    assert_eq!(live("").status(), "200");
    b.all.write("data/tinkerglass/run/home/secret", b"");
    assert_eq!(live("").status(), "503");
    assert_eq!(live(LOGIN).status(), "200");
    let over = over_cable(&b, "HEAD /screen/live", CABLE, "X-Goggles: 1\r\n");
    assert_eq!(over.status(), "503");
    fs::remove_file(b.all.path("data/tinkerglass/run/home/secret")).unwrap();
    assert_eq!(live("").status(), "200");
}

#[test]
fn a_file_that_a_killed_run_left_is_no_trouble() {
    let left = |c: &mut Config| {
        let file = c.cable.clone().unwrap();
        drop(UnixListener::bind(&file).unwrap());
        assert!(file.exists());
    };
    let b = Bench::with("left", left);
    assert_eq!(over_cable(&b, "GET /", CABLE, LOGIN).status(), "200");
    // without a place for it the Wi-Fi still works
    let b = Bench::with("no-cable", |c| c.cable = Some("/nowhere/usb.sock".into()));
    assert_eq!(b.get("/").status(), "200");
}

#[test]
fn the_screens_page() {
    let b = Bench::new("screen");
    let page = b.get("/screen");
    assert_eq!(page.status(), "200");
    let page = page.body();
    for part in [
        "<canvas",
        "<script src=\"/icons.js\"></script>\n<script src=\"/film.js\"></script>\n<script src=\"/screen.js\"></script>",
        "href=\"/screen\" aria-current=\"page\"",
        "<a href=\"/\">",
    ] {
        assert!(page.contains(part), "{part}");
    }
    let program = b.get("/screen.js");
    assert!(program.has("Content-Type: text/javascript; charset=utf-8"));
    assert!(program.body().contains("\"/screen/live\""));
}

#[test]
fn the_page_of_the_recordings() {
    let b = Bench::new("page");
    let got = b.get("/");
    assert_eq!(got.status(), "200");
    assert!(got.body().contains("data-token=") && !got.body().contains("MP4"));
    for header in ["Connection: close", "Cache-Control: no-store", "X-Content-Type-Options: nosniff",
        "Referrer-Policy: no-referrer", "Content-Type: text/html; charset=utf-8",
        "X-Frame-Options: DENY", "Cross-Origin-Resource-Policy: same-origin",
        "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; font-src 'self'; \
         img-src 'self'; media-src 'self' blob:; connect-src 'self'; \
         base-uri 'none'; form-action 'none'; frame-ancestors 'none'"] {
        assert!(got.has(header), "{header}");
    }
    assert_eq!(got.header("Content-Length"), got.1.len().to_string());
}

#[test]
fn a_download_whole_and_in_part() {
    let b = Bench::new("download");
    let file = "GET /f/100MEDIA/a.MP4";
    let whole = b.ask(file, "");
    assert_eq!(
        (whole.status(), whole.body().as_str()),
        ("200", "0123456789")
    );
    assert!(
        whole.has("Accept-Ranges: bytes")
            && whole.has("Content-Disposition: attachment; filename=\"a.MP4\"")
    );
    let part = b.ask(file, "Range: bytes=4-\r\n");
    assert_eq!((part.status(), part.body().as_str()), ("206", "456789"));
    assert!(part.has("Content-Range: bytes 4-9/10"));
    let outside = b.ask(file, "Range: bytes=10-\r\n");
    assert!(outside.status() == "416" && outside.has("Content-Range: bytes */10"));
    let date = whole.header("Last-Modified");
    assert_eq!(
        b.ask(file, &format!("Range: bytes=4-\r\nIf-Range: {date}\r\n"))
            .status(),
        "206"
    );
    let other = b.ask(
        file,
        "Range: bytes=4-\r\nIf-Range: Thu, 01 Jan 1970 00:00:00 GMT\r\n",
    );
    assert_eq!(
        (other.status(), other.body().as_str()),
        ("200", "0123456789"),
        "the file is another one now"
    );
    b.hears(Event::Log("GET 100MEDIA/a.MP4 4+6/10 127.0.0.1".into()));
}

#[test]
fn a_big_download_is_complete() {
    let b = Bench::new("big");
    let got = b.get("/f/big.MP4");
    assert_eq!((got.status(), got.1.len() as u64), ("200", BIG));
}

#[test]
fn head_has_no_body() {
    let b = Bench::new("head");
    let got = b.ask("HEAD /f/100MEDIA/a.MP4", "");
    assert!(got.status() == "200" && got.has("Content-Length: 10") && got.1.is_empty());
    assert!(b.ask("HEAD /", "").1.is_empty());
}

#[test]
fn what_is_refused() {
    let b = Bench::new("refused");
    b.all.write("secret", b"s");
    symlink(b.all.path("secret"), b.all.path("DCIM/link")).unwrap();
    for path in [
        "/x",
        "/f/",
        "/f/none.MP4",
        "/f/../secret",
        "/f/%2e%2e/secret",
        "/f/link",
        "/f/100MEDIA",
    ] {
        assert_eq!(b.get(path).status(), "404", "{path}");
    }
    let post = b.ask("POST /", "");
    assert!(post.status() == "405" && post.has("Allow: GET, HEAD"));
    assert_eq!(b.get("x").status(), "400");
    assert_eq!(rest(b.send(&"a".repeat(REQUEST_MAX))).status(), "431");
}

#[test]
fn a_recording_stops_downloads_until_it_ends() {
    let b = Bench::new("recording");
    let running = b.begin("GET /f/big.MP4", LOGIN);
    b.hears(Event::Log(format!("GET big.MP4 0+{BIG}/{BIG} 127.0.0.1")));
    b.record();
    b.hears(Event::Paused(Some("Paused while recording".into())));
    assert!((rest(running).1.len() as u64) < BIG, "it was cut");
    let refused = b.get("/f/100MEDIA/a.MP4");
    assert!(refused.status() == "503" && refused.has("Retry-After: 5"));
    b.end_recording();
    b.hears(Event::Paused(None));
    assert_eq!(b.get("/f/100MEDIA/a.MP4").status(), "200");
}

#[test]
fn silent_ones_do_not_keep_others_out() {
    let b = Bench::new("places");
    let _full: Vec<_> = (0..PLACES).map(|_| b.connect()).collect();
    let begin = Instant::now();
    assert_eq!(b.get("/").status(), "200");
    assert!(begin.elapsed() < IDLE / 2);
}

/// They have asked and got the login page, and do not go.
fn strangers(b: &Bench, how_many: usize) -> Vec<TcpStream> {
    let ask = |_| {
        let mut stream = b.begin("GET /", "");
        assert_ne!(stream.read(&mut [0; 16]).unwrap(), 0);
        stream
    };
    (0..how_many).map(ask).collect()
}

/// As long as nothing but another one's place helps.
fn patient(name: &str) -> Bench {
    Bench::with(name, |c| (c.idle, c.whole) = (SOON * 6, SOON * 6))
}

#[test]
fn who_has_no_login_keeps_nobody_out() {
    let b = patient("strangers");
    let mut inside = watch(&b, "/screen/live");
    let _full = strangers(&b, PLACES);
    for _ in 0..3 {
        assert_eq!(b.get("/").status(), "200");
    }
    // also somebody who is not in yet
    assert_eq!(b.as_guest("GET /", "").status(), "401");
    let _more = strangers(&b, 3 * PLACES);
    let _silent: Vec<_> = (0..PLACES).map(|_| b.connect()).collect();
    assert_eq!(b.get("/").status(), "200");
    // who is in was not cut off: signs of life go on
    let mut later = vec![0; 4096];
    inside.set_nonblocking(true).unwrap();
    while matches!(inside.read(&mut later), Ok(1..)) {}
    inside.set_nonblocking(false).unwrap();
    assert_ne!(inside.read(&mut later).unwrap(), 0);
}

#[test]
fn the_cable_has_places_of_its_own() {
    let b = patient("cable-places");
    let all: Vec<_> = (0..PLACES)
        .map(|_| {
            let mut stream = b.begin("GET /f/big.MP4", LOGIN);
            stream.read_exact(&mut [0; 1024]).unwrap();
            stream
        })
        .collect();
    let _waits = b.connect();
    for _ in 0..2 * CABLE_PLACES {
        assert_eq!(over_cable(&b, "GET /", CABLE, "").status(), "200");
    }
    // who is in stays, and the next one waits for them
    for mut stream in all {
        stream.read_exact(&mut [0; 1024]).unwrap();
    }
    assert_eq!(b.get("/").status(), "200");
}

#[test]
fn a_slow_request_is_dropped() {
    let b = Bench::with("slow", |c| c.idle = SOON * 6);
    let mut slow = b.send("GET / HTTP/1.1\r\n");
    let begin = Instant::now();
    // every letter comes in time, the whole request does not
    while slow.write_all(b"a").is_ok() && begin.elapsed() < SOON {
        std::thread::sleep(LOOK);
    }
    assert!(begin.elapsed() < SOON);
}

#[test]
fn without_the_card_there_is_still_the_screen() {
    let b = Bench::new("nocard");
    let running = b.begin("GET /f/big.MP4", LOGIN);
    b.hears(Event::Log(format!("GET big.MP4 0+{BIG}/{BIG} 127.0.0.1")));
    fs::rename(b.all.path("DCIM"), b.all.path("gone")).unwrap();
    // else it would keep the card
    b.hears(Event::Log("downloads stopped: 1. no card".into()));
    assert!((rest(running).1.len() as u64) < BIG);
    assert_eq!(b.get("/").status(), "200");
    assert_eq!(b.get("/f/100MEDIA/a.MP4").status(), "404");
    assert_eq!(b.get("/screen").status(), "200");
    fs::rename(b.all.path("gone"), b.all.path("DCIM")).unwrap();
    assert_eq!(b.get("/f/100MEDIA/a.MP4").status(), "200");
}

#[test]
fn it_ends_when_told() {
    let mut b = Bench::new("end");
    let mut open = b.connect();
    assert_eq!(b.get("/").status(), "200");
    b.server.end();
    // the listener goes with the connections; its port may be another test's by now
    assert!(matches!(open.read(&mut [0]), Ok(0) | Err(_)));
}

#[test]
fn it_never_listens_on_every_network() {
    let b = Bench::new("every");
    assert!(Server::start(config(&b.all, Ipv4Addr::UNSPECIFIED)).is_err());
}

const ASK: &str = "POST /settings/ask";

fn token(b: &Bench) -> String {
    let page = b.get("/settings").body();
    let from = page.split("data-token=\"").nth(1).unwrap();
    from.split('"').next().unwrap().into()
}

impl Bench {
    fn post(&self, token: &str, body: &str) -> Got {
        let long = body.len();
        let more = format!("{LOGIN}X-Goggles: {token}\r\nContent-Length: {long}\r\n");
        let host = self.server.address;
        rest(self.send(&format!(
            "{ASK} HTTP/1.1\r\nHost: {host}\r\n{more}\r\n{body}"
        )))
    }
}

/// Home for one question: what it was asked.
fn home(root: &Folder, says: &'static str) -> std::thread::JoinHandle<String> {
    let path = root.path("data/tinkerglass/run/home");
    fs::create_dir_all(&path).unwrap();
    let door = std::os::unix::net::UnixListener::bind(path.join("web.sock")).unwrap();
    std::thread::spawn(move || {
        let (mut line, _) = door.accept().unwrap();
        let mut asked = String::new();
        line.read_to_string(&mut asked).unwrap();
        line.write_all(says.as_bytes()).unwrap();
        asked
    })
}

#[test]
fn settings_are_home_s() {
    let all = Folder::new("h");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    let b = Bench {
        server: Server::start(config).unwrap(),
        all,
    };
    let key = token(&b);
    assert_eq!(b.post(&key, "\npage\nsystem\n0").status(), "409", "no Home");
    let asked = home(&b.all, "{\"rows\":[]}");
    let got = b.post(&key, "made up:1\npage\nsystem\n0");
    // nobody says here whether a drone is about: only to be read, whatever the browser wants
    assert_eq!(got.body(), "{\"why\":\"Starting\",\"home\":{\"rows\":[]}}");
    assert!(got.status() == "200" && got.has("Content-Type: application/json"));
    assert_eq!(asked.join().unwrap(), "read\npage\nsystem\n0");
}

#[test]
fn the_recordings_are_homes() {
    let all = Folder::new("c");
    all.write("DCIM/big.MP4", b"0");
    all.write("OpenOFDM/OFDM_0001.cells", b"cells");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    let b = Bench {
        server: Server::start(config).unwrap(),
        all,
    };
    let key = token(&b);
    b.record();
    let asked = home(&b.all, "{\"days\":[]}");
    let got = b.post(&key, "\nclips");
    assert_eq!(
        got.body(),
        "{\"why\":\"Paused while recording\",\"home\":{\"days\":[]}}"
    );
    assert_eq!(asked.join().unwrap(), "read\nclips");
}

#[test]
fn the_lossless_ones_are_beside_the_others() {
    let b = Bench::new("beside");
    b.all.write("OpenOFDM/OFDM_0001.cells", b"cells");
    b.all.write("other/x", b"x");
    assert_eq!(b.get("/f/OpenOFDM/OFDM_0001.cells").body(), "cells");
    for other in [
        "OpenOFDM/../other/x",
        "OpenOFDM/%2e%2e/other/x",
        "other/x",
        "OpenOFDM/",
    ] {
        assert_ne!(b.get(&format!("/f/{other}")).status(), "200", "{other}");
    }
}

#[test]
fn only_our_page_asks_home() {
    let b = Bench::new("token");
    let key = token(&b);
    assert_eq!(key.len(), 32);
    for wrong in ["1", "", &key[1..]] {
        assert_eq!(
            b.post(wrong, "\npage\nsystem\n0").body(),
            "Page expired. Reload"
        );
    }
    assert_eq!(
        b.post(&key, "made up:2\npage\nsystem\n0").body(),
        "Wrong password"
    );
    assert_eq!(b.post(&key, "page").status(), "400");
    let size = format!("X-Goggles: {key}\r\nContent-Length: 0\r\n");
    assert_eq!(b.as_guest(ASK, &size).status(), "401");
    let foreign = format!("{size}Origin: http://elsewhere\r\n");
    assert_eq!(b.ask(ASK, &foreign).status(), "403");
    assert_eq!(b.get("/settings/ask").status(), "405");
    assert!(!b.get("/home.js").body().contains(&key));
    // the filter for saved logs, as a program that a page may load
    let filter = b.get("/private.js");
    assert_eq!(filter.status(), "200");
    assert!(filter
        .body()
        .contains("export function withoutPrivateLines"));
}

#[test]
fn the_buttons_are_off_until_they_are_switched_on() {
    let b = Bench::new("buttons-off");
    // it says so, and asks whether it is still so
    let page = b.get("/screen").body();
    assert!(page.contains("</header><button id=\"arrow\""));
    assert!(page.contains("<button hidden id=\"keys\"") && page.contains("id=\"off\""));
    let got = b.post(&token(&b), "\nkeys\n7\n1\nok");
    assert_eq!((got.status(), &*got.body()), ("409", "Remote control off"));
}

#[test]
fn the_buttons_go_to_home() {
    let all = Folder::new("k");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    config.remote = true;
    let b = Bench {
        server: Server::start(config).unwrap(),
        all,
    };
    let key = token(&b);
    let page = b.get("/screen").body();
    assert!(page.contains("id=\"pad\"") && page.contains(&format!("data-token=\"{key}\"")));
    let asked = home(&b.all, "{\"off\":\"\"}");
    let got = b.post(&key, "\nkeys\n7\n1\nok");
    // nobody says here whether a drone is about
    assert_eq!(asked.join().unwrap(), "read\nkeys\n7\n1\nok");
    assert!(got.body().contains("\"why\":\"Starting\""));
    let other = b.post(&key, "\nkeys\n8\n1\nok");
    assert_eq!(
        (other.status(), &*other.body()),
        ("409", "Remote control in use")
    );
    let none = b.post("0", "\nkeys\n7\n2\nok");
    assert_eq!(&*none.body(), "Page expired. Reload");
    assert_eq!(b.post(&key, "\nkeys\nno").status(), "400");
    // without the login, and from another site's page
    let line = "POST /settings/ask";
    let words = format!("X-Goggles: {key}\r\nContent-Length: 0\r\n");
    assert_eq!(b.as_guest(line, &words).status(), "401");
    let foreign = format!("Origin: http://other.example\r\n{words}");
    assert_eq!(b.ask(line, &foreign).status(), "403");
}

#[test]
fn a_recording_is_played() {
    let b = Bench::new("play");
    for (name, kind) in [
        ("a b.MP4", "video/mp4"),
        ("a.mov", "video/quicktime"),
        ("a.WAV", "audio/wav"),
    ] {
        b.all.write(&format!("DCIM/{name}"), b"0123456789");
        let path = format!("/play/{}", name.replace(' ', "%20"));
        let got = b.ask(&format!("GET {path}"), "Range: bytes=2-5\r\n");
        assert_eq!((got.status(), got.body()), ("206", "2345".into()), "{name}");
        assert!(got.has(&format!("Content-Type: {kind}")) && got.has("Accept-Ranges: bytes"));
    }
    b.all.write("DCIM/a.html", b"x");
    b.all.write("OpenOFDM/OFDM_0001.cells", b"cells");
    for path in [
        "a.html",
        "none.mp4",
        "../secret",
        "OpenOFDM/OFDM_0001.cells",
    ] {
        assert_eq!(b.get(&format!("/play/{path}")).status(), "404", "{path}");
    }
    assert_eq!(b.as_guest("GET /play/a.mov", "").status(), "401");
    b.record();
    assert_eq!(b.get("/play/a.mov").status(), "503");
}

/// The first record of the live answer that is not empty text: its letter and what it holds.
fn record(stream: &mut TcpStream) -> (u8, Vec<u8>) {
    loop {
        let mut long = [0; 4];
        stream.read_exact(&mut long).unwrap();
        let mut all = vec![0; u32::from_le_bytes(long) as usize];
        stream.read_exact(&mut all).unwrap();
        if all != b"T" {
            return (all[0], all.split_off(1));
        }
    }
}

/// What comes behind the headers of `path`.
fn watch(b: &Bench, path: &str) -> TcpStream {
    let port = b.server.address.port();
    let mut stream = b.send(&format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n{LOGIN}X-Goggles: 1\r\n\r\n"
    ));
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    assert!(head.starts_with(b"HTTP/1.1 200"));
    stream
}

#[test]
fn the_video_goes_to_who_can_play_it() {
    let studio = Arc::new(Studio::default());
    let all = Folder::new("film");
    quiet(&all);
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.share = all.shares(all.path(""), studio.clone());
    config.card.root = Some(all.path(""));
    let b = Bench {
        server: Server::start(config).unwrap(),
        all,
    };
    let mut plays = watch(&b, "/screen/film");
    studio.send(&Frame::key(b"one"));
    // before it, the pictures' trouble may come: there is no panel here
    let video = |stream: &mut TcpStream| loop {
        let (kind, data) = record(stream);
        if kind == b'V' {
            // the time is not looked at
            return (data[0], data[5..].to_vec());
        }
        assert_eq!(kind, b'T');
    };
    assert_eq!(video(&mut plays), (1, b"\0\0\0\x01\x67one".to_vec()));
    studio.send(&Frame::next(b"two"));
    assert_eq!(video(&mut plays), (0, b"two".to_vec()));
    // the regular sign of life does not say again what was wrong before the video
    let mut beat = [0; 5];
    plays.read_exact(&mut beat).unwrap();
    assert_eq!(&beat, b"\x01\0\0\0T");
    // the other one still gets pictures: here, why there are none
    let mut other = watch(&b, "/screen/live");
    assert_eq!(record(&mut other).0, b'T');
    // Home says which page it is: that comes once the video has it
    let shown = "data/tinkerglass/run/home/shown";
    b.all.write(shown, b"4711");
    let begun = Instant::now();
    // a key picture now and then, as DJI's video has them: without one, all is dropped once the reel is full
    let mut frames = (1..).map(|n| match n % 50 {
        0 => Frame::key(b"six"),
        _ => Frame::next(b"six"),
    });
    let mut page = || loop {
        assert!(begun.elapsed() < SOON);
        studio.send(&frames.next().unwrap());
        let (kind, data) = record(&mut plays);
        if kind == b'N' {
            break data;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(page(), b"4711");
    assert!(begun.elapsed() >= Duration::from_millis(980));
    // from the next one on, the old one does not count any more
    b.all.write(shown, b"4712");
    assert_eq!(page(), b"");
    assert_eq!(page(), b"4712");
    // it stops: the first one gets pictures, too
    let (kind, why) = loop {
        let last = record(&mut plays);
        if last.0 != b'V' {
            break last;
        }
    };
    assert!(kind == b'T' && !why.is_empty());
    // and it comes back
    studio.send(&Frame::key(b"new"));
    assert_eq!(video(&mut plays), (1, b"\0\0\0\x01\x67new".to_vec()));
}

#[path = "link_tests.rs"]
mod link;
#[path = "visit_tests.rs"]
mod visit;
