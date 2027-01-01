//! The server as a browser sees it, on this computer only.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::{symlink, MetadataExt};
use std::os::unix::net::{UnixDatagram, UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tg_plugin::{login::Login, Trusted};

use crate::door::CABLE;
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
        address: Some(address),
        port: 0,
        cable: Some(all.path("usb.sock")),
        group: None,
        card: Sources {
            folder: all.path("DCIM"),
            processes: all.path("proc"),
            root: None,
        },
        usb: Arc::default(),
        app: all.path("app.zip"),
        login: Some(Login {
            user: "mia".into(),
            password: "made up:1".into(),
        }),
        trusted: None,
        share: all.shares(all.path(""), Arc::new(Studio::closed())),
        look: LOOK,
        idle: IDLE,
        whole: IDLE,
        video: false,
        most: usize::MAX,
    }
}

/// In the network of `config`, if it has one.
fn started(config: Config) -> std::io::Result<Server> {
    let mut server = Server::start(config.clone())?;
    server.moves(config)?;
    Ok(server)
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
            server: started(config).unwrap(),
            all,
        }
    }
    /// In the network.
    pub fn at(&self) -> SocketAddr {
        self.server.address.unwrap()
    }
    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(self.at()).unwrap();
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
        let host = self.at();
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
    let port = b.at().port();
    let named = format!("Host: attic.local:{port}\r\n");
    assert_eq!(ask(&named, ""), "200");
    // another name, while it is ours
    let mia = format!("Host: mia.local:{port}\r\n");
    assert_eq!(ask(&mia, ""), "403");
    b.server.named(&["mia".into(), "attic".into()]);
    assert_eq!(ask(&mia, ""), "200");
    b.server.named(&["mia-2".into(), "attic".into()]);
    assert_eq!(ask(&mia, ""), "403");
    // the cable's is never one in a network
    b.server.named(&["goggles".into(), "attic".into()]);
    for host in [format!("goggles.local:{port}"), "goggles.local".into()] {
        assert_eq!(ask(&format!("Host: {host}\r\n"), ""), "403", "{host}");
    }
    // its name has our address
    let evil = format!("Host: evil.example:{port}\r\n");
    assert_eq!((&*ask(&evil, ""), &*ask("", "")), ("403", "403"));
    assert_eq!(ask(&named, "Origin: http://evil.example\r\n"), "403");
    let live = "HEAD /screen/live";
    assert_eq!(b.ask(live, "").status(), "403", "a page of others asks so");
    assert_eq!(b.ask(live, "X-Goggles: 1\r\n").status(), "200");
}

/// Without the adapter the address on the cable needs a program on the computer, and the page says which. Both ways while it serves.
#[test]
fn the_address_on_the_cable_says_what_it_needs() {
    let usb = Arc::new(AtomicBool::new(false));
    let b = Bench::with("cable-line", |config| config.usb = usb.clone());
    let line = || {
        let page = b.get("/").body();
        let from = page.find("USB: goggles.local").unwrap();
        page[from..].split("</p>").next().unwrap().to_string()
    };
    let needs = "USB: goggles.local, Mac app or USB network required";
    assert_eq!(line(), needs);
    usb.store(true, Ordering::Release);
    assert_eq!(line(), "USB: goggles.local");
    usb.store(false, Ordering::Release);
    assert_eq!(line(), needs);
}

/// Where a browser is that `adb` brings, as [`CABLE`] leads it there.
const BY_ADB: &str = "127.0.0.1:7333";
/// With the port: when a port 80 of the computer is taken.
const CABLE_NAMES: [&str; 4] = [
    "127.0.0.1",
    "127.0.0.1:7333",
    "goggles.localhost",
    "goggles.localhost:7333",
];

/// As `adb` brings it from a browser on the cable.
fn over_cable(b: &Bench, line: &str, host: &str, headers: &str) -> Got {
    over_cable_with(b, line, host, headers, "")
}

fn over_cable_with(b: &Bench, line: &str, host: &str, headers: &str, body: &str) -> Got {
    let mut stream = UnixStream::connect(b.all.path("usb.sock")).unwrap();
    stream.set_read_timeout(Some(SOON)).unwrap();
    let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{headers}\r\n{body}");
    stream.write_all(head.as_bytes()).unwrap();
    rest(stream)
}

#[test]
fn the_same_over_the_cable() {
    let b = Bench::new("cable");
    let get =
        |path: &str, host: &str, login: &str| over_cable(&b, &format!("GET {path}"), host, login);
    assert_eq!(get("/", BY_ADB, "").status(), "200");
    let page = get("/", BY_ADB, LOGIN);
    assert!(page.status() == "200" && page.body().contains("home.js"));
    assert_eq!(get("/f/100MEDIA/a.MP4", BY_ADB, LOGIN).body(), "0123456789");
    assert_eq!(get("/f/big.MP4", BY_ADB, LOGIN).1.len() as u64, BIG);
    assert_eq!(get("/f/100MEDIA/a.MP4", BY_ADB, "").body(), "0123456789");
    let live = |name: &str, more: &str| {
        let got = over_cable(&b, "HEAD /screen/live", name, more);
        got.status().to_string()
    };
    for name in CABLE_NAMES {
        let own = format!("Origin: http://{name}\r\n");
        assert_eq!(get("/", name, "").status(), "200", "{name}");
        assert_eq!(get("/", name, &own).status(), "200", "{name}");
        assert_eq!(live(name, ""), "403", "a page of others asks so");
        assert_eq!(live(name, &format!("{own}X-Goggles: 1\r\n")), "200");
        let evil = "Origin: http://evil.example\r\nX-Goggles: 1\r\n";
        assert_eq!(live(name, evil), "403");
    }
    let foreign = "Origin: http://evil.example\r\n";
    assert_eq!(get("/", BY_ADB, foreign).status(), "403");
    // each name only on its own way
    let number = b.at().to_string();
    assert_eq!(get("/", &number, LOGIN).status(), "403");
    assert_eq!(get("/", "evil.example:7333", LOGIN).status(), "403");
    for name in CABLE_NAMES {
        let head = format!("GET / HTTP/1.1\r\nHost: {name}\r\n{LOGIN}\r\n");
        assert_eq!(rest(b.send(&head)).status(), "403");
    }
    let mode = fs::metadata(b.all.path("usb.sock")).unwrap().mode();
    assert_eq!(mode & 0o777, 0o600);
}

/// wpa_supplicant or hostapd, made up: it says what is in the file "wifi", and nothing when that is not there.
fn wifi(all: &Folder) -> PathBuf {
    wifi_in(&all.path(""))
}

fn wifi_in(folder: &std::path::Path) -> PathBuf {
    let [socket, file, busy] = ["w", "wifi", "busy"].map(|name| folder.join(name));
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

fn as_guest(b: &Bench, key: &str, words: &str) -> Got {
    let head = format!(
        "Host: {}\r\nX-Goggles: {key}\r\nContent-Length: {}",
        b.at(),
        words.len()
    );
    rest(b.send(&format!("{ASK} HTTP/1.1\r\n{head}\r\n\r\n{words}")))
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
        server: started(config).unwrap(),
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

/// The tabs lead a guest to the login, and nobody else; and it says how long to wait after wrong ones.
#[test]
fn a_guest_finds_the_login() {
    let b = trusting("tabs", |_| {});
    let link = "<a href=\"/login\" title=\"Log in\">";
    for path in [
        "/",
        "/screen",
        "/settings",
        "/streaming",
        "/watch",
        "/logs",
        "/about",
    ] {
        let line = format!("GET {path}");
        let page = b.as_guest(&line, "").body();
        let tabs = page.split("</header>").next().unwrap();
        assert_eq!(tabs.matches(link).count(), 1, "{path}");
        assert!(!b.get(path).body().contains(link), "{path}");
    }
    let wrong = "Authorization: Basic d3Jvbmc6d3Jvbmc=\r\n";
    let waits = (0..12)
        .map(|_| b.as_guest("GET /login", wrong))
        .find(|a| a.status() == "429")
        .expect("it never has to wait");
    assert!(waits.has("Retry-After: ") || waits.body().contains("Retry in "));
    assert_eq!(
        b.as_guest("GET /", wrong).status(),
        "200",
        "it is trusted as before"
    );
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
    let port = b.at().port();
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
fn a_screen_with_the_login_on_it_is_no_reason_to_refuse() {
    let b = trusting("s", |_| {});
    let live =
        |headers: &str| b.as_guest("HEAD /screen/live", &format!("X-Goggles: 1\r\n{headers}"));
    assert_eq!(live(LOGIN).status(), "200");
    b.all.write("data/tinkerglass/run/home/secret", b"");
    assert_eq!(live(LOGIN).status(), "200");
    let over = over_cable(&b, "HEAD /screen/live", BY_ADB, "X-Goggles: 1\r\n");
    assert_eq!(over.status(), "200");
}

#[test]
fn a_file_that_a_killed_run_left_is_no_trouble() {
    let left = |c: &mut Config| {
        let file = c.cable.clone().unwrap();
        drop(UnixListener::bind(&file).unwrap());
        assert!(file.exists());
    };
    let b = Bench::with("left", left);
    assert_eq!(over_cable(&b, "GET /", BY_ADB, LOGIN).status(), "200");
    // without a place for it the Wi-Fi still works
    let b = Bench::with("no-cable", |c| c.cable = Some("/nowhere/usb.sock".into()));
    assert_eq!(b.get("/").status(), "200");
}

#[test]
fn without_a_network_only_over_the_cable() {
    let b = Bench::with("alone", |c| c.address = None);
    assert_eq!(b.server.address, None);
    assert_eq!(over_cable(&b, "GET /", BY_ADB, "").status(), "200");
    assert_eq!(
        over_cable(&b, "GET /f/100MEDIA/a.MP4", BY_ADB, "").body(),
        "0123456789"
    );
    // no other name because of that
    for host in ["attic.local", "0.0.0.0", "0.0.0.0:0", "", ":0", ".local"] {
        assert_eq!(over_cable(&b, "GET /", host, LOGIN).status(), "403");
    }
    assert_eq!(b.server.no_cable, None);
    // and with neither it says so, and a network may still come
    let mut b = Bench::with("neither", |c| {
        (c.address, c.cable) = (None, Some("/nowhere/usb.sock".into()));
    });
    assert!(b.server.no_cable.is_some());
    let network = config(&b.all, Ipv4Addr::LOCALHOST);
    b.server.moves(network).unwrap();
    assert_eq!(b.get("/").status(), "200");
}

/// As `tg_usbnet` brings a browser: a connection it took itself.
fn enters(b: &Bench) -> TcpStream {
    let there = TcpListener::bind("127.0.0.1:0").unwrap();
    let browser = TcpStream::connect(there.local_addr().unwrap()).unwrap();
    browser.set_read_timeout(Some(SOON)).unwrap();
    b.server.entrance().enter(there.accept().unwrap().0);
    browser
}

fn asks(mut browser: TcpStream, host: &str, more: &str) -> String {
    let head = format!("GET / HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n{more}\r\n");
    browser.write_all(head.as_bytes()).unwrap();
    let mut said = vec![];
    browser.read_to_end(&mut said).unwrap();
    String::from_utf8_lossy(&said).into_owned()
}

#[test]
fn who_comes_by_the_cables_network_needs_no_login_and_the_right_name() {
    let b = Bench::with("entrance", |c| c.address = None);
    assert!(asks(enters(&b), NUMBER, "").starts_with("HTTP/1.1 200"));
    // a page of somebody else that leads its own name to the goggles
    for host in [
        "evil.example",
        "attic.local",
        "10.200.7.1",
        "",
        "goggles.localhost",
        "goggles.local:7333",
        "goggles.local.",
        "127.0.0.1:7333",
        "127.0.0.1.evil.example",
    ] {
        assert!(
            asks(enters(&b), host, "").starts_with("HTTP/1.1 403"),
            "{host}"
        );
    }
    // more than there is room for: they wait for their turn
    let all: Vec<_> = (0..12).map(|_| enters(&b)).collect();
    for browser in all {
        assert!(asks(browser, NUMBER, "").starts_with("HTTP/1.1 200"));
    }
}

/// Where the test's browser has come to, see [`enters`].
const NUMBER: &str = "127.0.0.1";

/// Somebody in a Wi-Fi of the computer can say that it is `goggles.local`, show a page, and then let the name lead to the goggles.
#[test]
fn on_the_cables_network_the_name_only_leads_to_the_number() {
    let b = Bench::with("rebound", |c| c.address = None);
    let _home = home(&b.all, "{\"off\":\"\"}");
    let sends = |line: &str, host: &str, more: &str| {
        let mut browser = enters(&b);
        let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{more}\r\n");
        browser.write_all(head.as_bytes()).unwrap();
        String::from_utf8_lossy(&rest_of(browser)).into_owned()
    };
    let page = sends("GET /settings", NUMBER, "");
    assert!(page.starts_with("HTTP/1.1 200") && page.contains(" data-cable "));
    let token = page.split("data-token=\"").nth(1).unwrap();
    let token = token.split('"').next().unwrap();
    let own = format!("Origin: http://{CABLE}\r\n");
    let ours = format!("X-Goggles: {token}\r\n");
    for path in [
        "/",
        "/settings",
        "/screen/live",
        "/home.js",
        "/live/secret.mp4",
        "/f/big.MP4",
    ] {
        for host in [CABLE, "GOGGLES.local"] {
            for more in ["", LOGIN, &own, &ours] {
                let said = sends(&format!("GET {path}"), host, more);
                assert!(said.starts_with("HTTP/1.1 302"), "{path} {more} {said}");
                assert!(said.contains(&format!("\r\nLocation: http://{NUMBER}/\r\n")));
                assert!(said.contains("Cache-Control: no-store"));
                assert!(said.ends_with("\r\n\r\n"), "no data: {said}");
                assert!(!said.contains(token) && !said.contains("secret"));
                assert!(!said.contains("Access-Control"));
            }
        }
    }
    let evil = "Origin: http://evil.example\r\n";
    assert!(sends("GET /", CABLE, evil).starts_with("HTTP/1.1 403"));
    // that page asks for something, by the name and by the number
    let asks = |host: &str, origin: &str| {
        let more = format!("{ours}Origin: http://{origin}\r\nContent-Length: 0\r\n");
        sends("POST /settings/ask", host, &more)[..12].to_string()
    };
    for (host, origin) in [
        (CABLE, CABLE),
        (CABLE, NUMBER),
        (NUMBER, CABLE),
        (NUMBER, "evil.example"),
        (NUMBER, "goggles.localhost"),
    ] {
        assert_eq!(asks(host, origin), "HTTP/1.1 403", "{host} {origin}");
    }
    assert_ne!(asks(NUMBER, NUMBER), "HTTP/1.1 403");
    // the player's links of the cable, too
    let player = sends("GET /live/secret.mp4", NUMBER, "");
    let other = sends("GET /live/secret.mp4", "evil.example", "");
    assert!(
        player.contains("link") && other.contains("Wrong address"),
        "{player} {other}"
    );
}

/// The same at `adb`'s socket: the name could lead to this computer's own port as well.
#[test]
fn by_adb_the_name_only_leads_to_this_computers_number() {
    let b = Bench::with("rebound-adb", |c| c.address = None);
    let _home = home(&b.all, "{\"off\":\"\"}");
    let page = over_cable(&b, "GET /settings", BY_ADB, "").body();
    assert!(page.contains(" data-cable "));
    let token = page.split("data-token=\"").nth(1).unwrap();
    let token = token.split('"').next().unwrap();
    let ours = format!("X-Goggles: {token}\r\n");
    let whole = |line: &str, host: &str, more: &str| {
        let mut stream = UnixStream::connect(b.all.path("usb.sock")).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        let head = format!("{line} HTTP/1.1\r\nHost: {host}\r\n{more}\r\n");
        stream.write_all(head.as_bytes()).unwrap();
        String::from_utf8_lossy(&rest_of(stream)).into_owned()
    };
    for (host, to) in [
        ("goggles.local", "127.0.0.1"),
        ("GOGGLES.local", "127.0.0.1"),
        ("goggles.local:7333", "127.0.0.1:7333"),
    ] {
        let own = format!("Origin: http://{}\r\n", host.to_lowercase());
        for path in [
            "/",
            "/settings",
            "/live/secret.mp4",
            "/f/big.MP4",
            "//evil.example",
        ] {
            for more in ["", LOGIN, &own, &ours] {
                let said = whole(&format!("GET {path}"), host, more);
                assert!(said.starts_with("HTTP/1.1 302"), "{host} {path} {said}");
                assert!(said.contains(&format!("\r\nLocation: http://{to}/\r\n")));
                assert!(said.ends_with("\r\n\r\n"), "no data: {said}");
                assert!(!said.contains(token) && !said.contains("secret"));
            }
        }
    }
    let press = |host: &str, origin: &str| {
        let more = format!("{ours}Origin: {origin}\r\nContent-Length: 0\r\n");
        whole("POST /settings/ask", host, &more)[9..12].to_string()
    };
    for name in CABLE_NAMES {
        assert_ne!(press(name, &format!("http://{name}")), "403", "{name}");
        // the name itself, each other one, and another program on the same computer
        let others = CABLE_NAMES.iter().filter(|n| **n != name).copied();
        for other in others.chain([
            "goggles.local",
            "goggles.local:7333",
            "localhost",
            "localhost:3000",
            "127.0.0.1:3000",
            "[::1]:7333",
            "evil.example",
        ]) {
            assert_eq!(
                press(name, &format!("http://{other}")),
                "403",
                "{name} {other}"
            );
        }
        assert_eq!(press(name, "null"), "403");
        let far = format!("https://{name}");
        assert_eq!(press(name, &far), "403");
        // before it may send our header, a browser asks
        let asks = "Origin: http://localhost:3000\r\nAccess-Control-Request-Method: POST\r\n";
        let said = whole("OPTIONS /settings/ask", name, asks);
        assert!(said.starts_with("HTTP/1.1 405") && !said.contains("Access-Control"));
    }
    for host in ["goggles.local", "goggles.local:7333"] {
        assert_eq!(press(host, &format!("http://{host}")), "403", "{host}");
    }
    for host in [
        "localhost",
        "localhost:7333",
        "[::1]",
        "[::1]:7333",
        "127.0.0.1:3000",
        "127.0.0.2",
        "goggles.local:80",
        "goggles.local.",
    ] {
        let said = whole("GET /", host, "");
        assert!(said.starts_with("HTTP/1.1 403"), "{host} {said}");
    }
}

#[test]
fn the_network_comes_and_goes_and_the_cable_stays() {
    let mut b = Bench::with("moves", |c| c.address = None);
    let mut cable = UnixStream::connect(b.all.path("usb.sock")).unwrap();
    cable.set_read_timeout(Some(SOON)).unwrap();
    let head = format!("GET /f/big.MP4 HTTP/1.1\r\nHost: {BY_ADB}\r\n\r\n");
    cable.write_all(head.as_bytes()).unwrap();
    let mut got = vec![0; 1000];
    cable.read_exact(&mut got).unwrap();
    let home = || config(&b.all, Ipv4Addr::LOCALHOST);
    let (home, nowhere) = (
        home(),
        Config {
            address: None,
            ..home()
        },
    );

    b.server.moves(home.clone()).unwrap();
    let first = b.at();
    assert_eq!(b.get("/").status(), "200");
    assert_eq!(b.as_guest("GET /", "").status(), "401");
    let mut watches = b.begin("GET /f/big.MP4", LOGIN);
    watches.read_exact(&mut [0; 100]).unwrap();
    // it goes: nothing listens, and who was there is out
    b.server.moves(nowhere).unwrap();
    assert_eq!(b.server.address, None);
    assert!(TcpStream::connect(first).is_err());
    assert!((rest(watches).1.len() as u64) < BIG);
    // the same again, at the same place at once
    let again = Config {
        port: first.port(),
        ..home
    };
    b.server.moves(again.clone()).unwrap();
    b.server.moves(again).unwrap();
    assert_eq!(b.at(), first);
    assert_eq!(b.get("/").status(), "200");
    // all of it came over the cable meanwhile
    got.extend(rest_of(cable));
    let body = got.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
    assert_eq!((got.len() - body) as u64, BIG);
}

fn rest_of(mut stream: impl Read) -> Vec<u8> {
    let mut all = vec![];
    stream.read_to_end(&mut all).unwrap();
    all
}

/// A taken port ends only the door in the network.
#[test]
fn a_door_that_does_not_open_leaves_the_cable() {
    let mut b = Bench::new("shut");
    let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = other.local_addr().unwrap().port();
    let taken = Config {
        port,
        ..config(&b.all, Ipv4Addr::LOCALHOST)
    };
    assert!(b.server.moves(taken.clone()).is_err());
    assert_eq!(b.server.address, None);
    assert_eq!(over_cable(&b, "GET /", BY_ADB, "").status(), "200");
    drop(other);
    b.server.moves(taken).unwrap();
    assert_eq!(b.get("/").status(), "200");
}

/// Nobody has to log in over USB. That opens nothing in a network, not even for the same address, before and after the network came.
#[test]
fn what_usb_may_does_not_reach_the_network() {
    let mut b = Bench::with("usb-trust", |c| c.address = None);
    let over_usb = |b: &Bench, login: &str| {
        let got = over_cable(b, "GET /settings", BY_ADB, login);
        assert_eq!(got.status(), "200");
        let page = got.body();
        let from = page.split("data-token=\"").nth(1).unwrap();
        from.split('"').next().unwrap().to_string()
    };
    over_usb(&b, "");
    over_usb(&b, LOGIN);
    let network = config(&b.all, Ipv4Addr::LOCALHOST);
    b.server.moves(network).unwrap();
    for _ in 0..2 {
        for path in [
            "/",
            "/f/100MEDIA/a.MP4",
            "/settings",
            "/screen",
            "/live.mp4",
        ] {
            let got = b.as_guest(&format!("GET {path}"), "");
            assert_eq!(got.status(), "401", "{path}");
        }
        // what is in the pages over USB is no login
        let key = over_usb(&b, LOGIN);
        let sent = format!("X-Goggles: {key}\r\nContent-Length: 0\r\n");
        assert_eq!(b.as_guest(ASK, &sent).status(), "401");
        // nor is its name one there
        let head = format!("GET / HTTP/1.1\r\nHost: {BY_ADB}\r\n{LOGIN}\r\n");
        assert_eq!(rest(b.send(&head)).status(), "403");
    }
    let wrong = "Authorization: Basic bWlhOm1hZGUgdXA6Mg==\r\n";
    for _ in 0..3 {
        assert_eq!(b.as_guest("GET /", wrong).status(), "401");
    }
    assert_eq!(b.get("/").status(), "429");
}

/// The user trusts one network, not the next one, and mistakes at the door count in each.
#[test]
fn trust_does_not_move_along() {
    let mut b = trusting("along", |_| {});
    assert_eq!(b.as_guest("GET /", "").status(), "200");
    let next = |trusted: Option<Trusted>| Config {
        trusted,
        card: Sources {
            root: Some(b.all.path("")),
            ..config(&b.all, Ipv4Addr::LOCALHOST).card
        },
        ..config(&b.all, Ipv4Addr::LOCALHOST)
    };
    let (strange, home) = (
        next(None),
        next(Some(Trusted {
            socket: b.all.path("w"),
            network: Some(1),
        })),
    );
    for _ in 0..5 {
        b.server.moves(strange.clone()).unwrap();
        assert_eq!(b.as_guest("GET /", "").status(), "401");
        b.server.moves(home.clone()).unwrap();
        assert_eq!(b.as_guest("GET /", "").status(), "200");
    }
    b.server.moves(strange).unwrap();
    let wrong = "Authorization: Basic bWlhOm1hZGUgdXA6Mg==\r\n";
    for _ in 0..3 {
        assert_eq!(b.as_guest("GET /", wrong).status(), "401");
    }
    assert_eq!(b.get("/").status(), "429");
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
        "<a href=\"/\" title=\"Recordings\">",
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
        assert_eq!(over_cable(&b, "GET /", BY_ADB, "").status(), "200");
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
    assert!(started(config(&b.all, Ipv4Addr::UNSPECIFIED)).is_err());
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
        let host = self.at();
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
        server: started(config).unwrap(),
        all,
    };
    let key = token(&b);
    assert_eq!(b.post(&key, "\npage\nsystem\n0").status(), "409", "no Home");
    let asked = home(&b.all, "{\"rows\":[]}");
    let got = b.post(&key, "made up:1\npage\nsystem\n0");
    // nobody says here whether a drone is about: who has logged in changes it all the same
    assert_eq!(
        got.body(),
        "{\"why\":\"Starting\",\"beside\":true,\"home\":{\"rows\":[]}}"
    );
    assert!(got.status() == "200" && got.has("Content-Type: application/json"));
    assert_eq!(asked.join().unwrap(), "beside proven\npage\nsystem\n0");
}

#[test]
fn the_recordings_are_homes() {
    let all = Folder::new("c");
    all.write("DCIM/big.MP4", b"0");
    all.write("OpenOFDM/OFDM_0001.cells", b"cells");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    let b = Bench {
        server: started(config).unwrap(),
        all,
    };
    let key = token(&b);
    b.record();
    let asked = home(&b.all, "{\"days\":[]}");
    let got = b.post(&key, "\nclips");
    assert_eq!(
        got.body(),
        "{\"why\":\"Paused while recording\",\"beside\":true,\"home\":{\"days\":[]}}"
    );
    assert_eq!(asked.join().unwrap(), "beside sure\nclips");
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
fn a_guest_has_no_buttons() {
    let b = trusting("buttons-off", |_| {});
    let page = b.as_guest("GET /screen", "").body();
    assert!(page.contains("</header><button id=\"arrow\""));
    assert!(page.contains("<button hidden id=\"keys\"") && page.contains("id=\"off\""));
    let words = "\nkeys\n7\n1\nok";
    let (host, key) = (b.at(), token(&b));
    let head = format!(
        "Host: {host}\r\nX-Goggles: {key}\r\nContent-Length: {}",
        words.len()
    );
    let got = rest(b.send(&format!("{ASK} HTTP/1.1\r\n{head}\r\n\r\n{words}")));
    assert_eq!(
        (got.status(), &*got.body()),
        ("409", "Remote control: Password needed")
    );
    // who has logged in has them always
    let page = b.get("/screen").body();
    assert!(page.contains("<button id=\"keys\""));
    let asked = home(&b.all, "{\"off\":\"\"}");
    assert_eq!(b.post(&key, words).status(), "200");
    assert_eq!(asked.join().unwrap(), "sure\nkeys\n7\n1\nok");
}

/// Who is logged in presses and changes everything, always. A guest without the password only looks then.
#[test]
fn a_drone_locks_the_pages_for_guests_only() {
    let b = trusting("always", |c| c.look = Duration::from_millis(100));
    let key = token(&b);
    let socket = b.all.path("data/tinkerglass/run/home/web.sock");
    let host = b.at();
    let ask = |is_known: bool, words: &str| {
        let asked = home(&b.all, "{\"rows\":[]}");
        let said = if is_known {
            b.post(&key, words).body()
        } else {
            let head = format!(
                "Host: {host}\r\nX-Goggles: {key}\r\nContent-Length: {}",
                words.len()
            );
            rest(b.send(&format!("{ASK} HTTP/1.1\r\n{head}\r\n\r\n{words}"))).body()
        };
        fs::remove_file(&socket).unwrap();
        (
            asked.join().unwrap().lines().next().unwrap().to_owned(),
            said,
        )
    };
    let dji = |linked: i32, armed: i32, lost: i32| {
        let text = format!(
            "boot=this-start\npid=5\nlinked={linked}\narmed={armed}\nlost={lost}\naloft={lost}\nat=100000\n"
        );
        b.all
            .write("data/tinkerglass/run/radio/dji", text.as_bytes());
    };
    let press = "\nok\n25\n0\n1\nRestart\n";
    for (linked, armed, lost) in [(1, 0, 0), (1, 1, 0), (0, 0, 1), (-1, -1, 0)] {
        dji(linked, armed, lost);
        std::thread::sleep(Duration::from_millis(400));
        let how = format!("{linked} {armed} {lost}");
        assert_eq!(ask(false, press).0, "read", "{how}");
        let (word, said) = ask(true, press);
        assert!(
            word == "beside sure" && said.contains("\"beside\":true"),
            "{how}: {word} {said}"
        );
        let (word, said) = ask(true, "\nkeys\n7\n1\nok");
        assert!(
            word == "sure" && said.contains("\"why\":\"\""),
            "{how}: {word} {said}"
        );
        assert_eq!(
            ask(true, &format!("made up:1{press}")).0,
            "beside proven",
            "{how}"
        );
    }
}

#[test]
fn the_buttons_go_to_home() {
    let all = Folder::new("k");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    let b = Bench {
        server: started(config).unwrap(),
        all,
    };
    let key = token(&b);
    let page = b.get("/screen").body();
    assert!(page.contains("id=\"pad\"") && page.contains(&format!("data-token=\"{key}\"")));
    let asked = home(&b.all, "{\"off\":\"\"}");
    let got = b.post(&key, "\nkeys\n7\n1\nok");
    // nobody says here whether a drone is about
    assert_eq!(asked.join().unwrap(), "sure\nkeys\n7\n1\nok");
    assert!(got.body().contains("\"why\":\"\""));
    // another browser of the same login need not wait
    fs::remove_file(b.all.path("data/tinkerglass/run/home/web.sock")).unwrap();
    let asked = home(&b.all, "{\"off\":\"\"}");
    assert_eq!(b.post(&key, "\nkeys\n8\n1\nok").status(), "200");
    assert_eq!(asked.join().unwrap(), "sure\nkeys\n8\n1\nok");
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

/// The button that is held when the login ends is let go at once, and the same page presses no more.
#[test]
fn a_logout_lets_go_of_the_button() {
    let b = trusting("let-go", |_| {});
    let key = token(&b);
    let socket = b.all.path("data/tinkerglass/run/home/web.sock");
    let asked = home(&b.all, "{\"off\":\"\"}");
    assert_eq!(b.post(&key, "\nkeys\n7\n1\nok").status(), "200");
    assert_eq!(asked.join().unwrap(), "sure\nkeys\n7\n1\nok");
    fs::remove_file(&socket).unwrap();
    let asked = home(&b.all, "{\"off\":\"\"}");
    assert_eq!(b.ask("GET /logout", "X-Goggles: 1\r\n").status(), "200");
    assert_eq!(asked.join().unwrap(), "read\nkeys\n7\n0\n");
    fs::remove_file(&socket).unwrap();
    let got = as_guest(&b, &key, "\nkeys\n7\n2\nok");
    assert_eq!(got.body(), "Remote control: Password needed");
}

/// With the password in the request a guest is let in for a change in Settings, not for a button.
#[test]
fn a_guest_presses_by_no_way() {
    let b = trusting("g", |_| {});
    let key = token(&b);
    let _home = home(&b.all, "{\"off\":\"\"}");
    for words in [
        "\nkeys\n7\n1\nok",
        "made up:1\nkeys\n7\n1\nok",
        "\nkeys\n7\n1\nup@9,9,3",
    ] {
        let got = as_guest(&b, &key, words);
        assert_eq!(
            (got.status(), &*got.body()),
            ("409", "Remote control: Password needed")
        );
    }
    // nothing that the browser says makes it the cable
    let head = format!(
        "Host: {BY_ADB}\r\nX-Goggles: {key}\r\nX-Forwarded-For: 127.0.0.1\r\nContent-Length: 14"
    );
    let got = rest(b.send(&format!("{ASK} HTTP/1.1\r\n{head}\r\n\r\n\nkeys\n7\n1\nok")));
    assert_ne!(got.status(), "200");
    // there is a way to the login where nobody has to
    assert_eq!(b.as_guest("GET /login", "").status(), "401");
    assert_eq!(b.get("/login").status(), "303");
}

/// Only the server says "guest" to Home. A press behind that word is no way around the login.
#[test]
fn a_guest_hides_no_press_behind_a_word() {
    let b = trusting("hidden", |_| {});
    let key = token(&b);
    let _home = home(&b.all, "{\"off\":\"\"}");
    for words in [
        "\nguest\nkeys\n7\n1\nok",
        "\nguest\nguest\nkeys\n7\n1\nok",
        "made up:1\nguest\nkeys\n7\n1\nok",
    ] {
        assert_eq!(as_guest(&b, &key, words).status(), "400", "{words:?}");
    }
}

/// Over the cable there is no password: as before.
#[test]
fn the_cable_presses_without_a_password() {
    let b = trusting("cable-keys", |c| c.login = None);
    let page = over_cable(&b, "GET /screen", BY_ADB, "").body();
    assert!(page.contains("<button id=\"keys\""));
    let key = page
        .split("data-token=\"")
        .nth(1)
        .unwrap()
        .split('"')
        .next()
        .unwrap()
        .to_owned();
    let words = "\nkeys\n7\n1\nok";
    let asked = home(&b.all, "{\"off\":\"\"}");
    let head = format!("X-Goggles: {key}\r\nContent-Length: {}\r\n", words.len());
    let got = over_cable_with(&b, ASK, BY_ADB, &head, words);
    assert_eq!(got.status(), "200");
    assert_eq!(asked.join().unwrap(), "sure\nkeys\n7\n1\nok");
}

/// Who has logged in is not asked for the password again; Home wants it with a change of the password itself.
#[test]
fn home_hears_who_asks_for_a_change() {
    let b = trusting("who", |_| {});
    let key = token(&b);
    let socket = b.all.path("data/tinkerglass/run/home/web.sock");
    let heard = |post: &dyn Fn(&str), words: &str| {
        let asked = home(&b.all, "{\"rows\":[]}");
        post(words);
        fs::remove_file(&socket).unwrap();
        asked.join().unwrap().lines().next().unwrap().to_owned()
    };
    let host = b.at();
    let guest = |words: &str| {
        let head = format!(
            "Host: {host}\r\nX-Goggles: {key}\r\nContent-Length: {}",
            words.len()
        );
        rest(b.send(&format!("{ASK} HTTP/1.1\r\n{head}\r\n\r\n{words}")));
    };
    let known = |words: &str| drop(b.post(&key, words));
    let press = "ok\n25\n0\n1\nRestart\n";
    assert_eq!(heard(&guest, &format!("\n{press}")), "change");
    assert_eq!(heard(&known, &format!("\n{press}")), "sure");
    for with in [&guest as &dyn Fn(&str), &known] {
        assert_eq!(heard(with, &format!("made up:1\n{press}")), "proven");
    }
}

/// The look at the goggles takes half a second here: the last one counts for a press.
#[test]
fn a_press_does_not_wait_for_another_look() {
    let all = Folder::new("q");
    let silent = all.path("s");
    fs::create_dir_all(silent.join(plugin_share::ID)).unwrap();
    let socket = silent.join(plugin_share::ID).join(plugin_share::SOCKET);
    let _never_answers = UnixListener::bind(socket).unwrap();
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.root = Some(all.path(""));
    config.share = plugin_share::client::Share::beside(&silent.join("airdrop"));
    config.look = Duration::from_secs(2);
    let b = Bench {
        server: started(config).unwrap(),
        all,
    };
    let key = token(&b);
    let ask = |what: &str| {
        let asked = home(&b.all, "{\"off\":\"\"}");
        let begun = Instant::now();
        assert_eq!(b.post(&key, what).status(), "200");
        let took = begun.elapsed();
        asked.join().unwrap();
        fs::remove_file(b.all.path("data/tinkerglass/run/home/web.sock")).unwrap();
        took
    };
    let half = Duration::from_millis(250);
    assert!(ask("\npage\nsystem\n0") > half, "anything else waits");
    assert!(ask("\nkeys\n7\n1\nok") < half);
    assert!(ask("\nkeys\n7\n2\n\n1 ok") < half);
    assert_eq!(b.post("0", "\nkeys\n7\n3\nok").status(), "409");
}

/// While nobody is there it looks seldom: a drone may have come since.
#[test]
fn a_press_after_a_rest_waits_for_a_new_look() {
    let b = trusting("q2", |c| c.look = Duration::from_millis(500));
    let key = token(&b);
    let press = |n: u32| {
        let asked = home(&b.all, "{\"off\":\"\"}");
        b.post(&key, &format!("\nkeys\n7\n{n}\nok"));
        fs::remove_file(b.all.path("data/tinkerglass/run/home/web.sock")).unwrap();
        asked.join().unwrap()
    };
    assert_eq!(press(1), "sure\nkeys\n7\n1\nok");
    std::thread::sleep(Duration::from_millis(2200));
    let linked = b"boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nat=100000\n";
    b.all.write("data/tinkerglass/run/radio/dji", linked);
    assert_eq!(press(2), "sure\nkeys\n7\n2\nok");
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
    let port = b.at().port();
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
        server: started(config).unwrap(),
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

#[path = "app_tests.rs"]
mod app;
#[path = "guest_tests.rs"]
mod guest;
#[path = "link_tests.rs"]
mod link;
#[path = "password_tests.rs"]
mod password;
#[path = "photo_tests.rs"]
mod photo;
#[path = "private_tests.rs"]
mod private;
#[path = "public_tests.rs"]
mod public;
#[path = "visit_tests.rs"]
mod visit;
