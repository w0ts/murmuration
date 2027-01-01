mod bench;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use bench::Bench;
use tg_core::channel::Channel;
use tg_core::Phase;
use tg_plugin::Tone;

const ID: &str = "screencast";
const PLUGINS: &str = env!("CARGO_BIN_EXE_tinkerglass_plugins");
const LONGEST: Duration = Duration::from_secs(10);
const H264: u32 = 1;
const NV12: u32 = 2;

/// A PC on the protocol. The values here are the protocol's own, not taken from the plugin.
struct Pc<S>(S);

fn record(tag: &str, numbers: &[u32]) -> Vec<u8> {
    let body: Vec<u8> = numbers.iter().flat_map(|n| n.to_be_bytes()).collect();
    let len = (4 + body.len() as u32).to_be_bytes();
    [&len[..], tag.as_bytes(), &body].concat()
}

impl<S: Read + Write> Pc<S> {
    fn hello(&mut self, nonce: u32, format: u32, scale: u32) {
        self.0
            .write_all(&record("HELO", &[5, nonce, format, scale, 0]))
            .unwrap();
    }
    fn next(&mut self) -> Option<(String, Vec<u8>)> {
        let mut head = [0; 8];
        self.0.read_exact(&mut head).ok()?;
        let len = u32::from_be_bytes(head[..4].try_into().unwrap());
        let mut body = vec![0; len as usize - 4];
        self.0.read_exact(&mut body).ok()?;
        Some((String::from_utf8(head[4..].to_vec()).unwrap(), body))
    }
    fn until(&mut self, tag: &str) -> Vec<u8> {
        loop {
            let (got, body) = self.next().expect("the stream ended");
            if got == tag {
                return body;
            }
        }
    }
    fn sees_frames(&mut self) {
        for _ in 0..3 {
            self.until("FRAM");
        }
    }
    fn why(&mut self) -> String {
        String::from_utf8(self.until("DONE")).unwrap()
    }
    fn quits(mut self) {
        self.0.write_all(&record("QUIT", &[])).unwrap();
        assert_eq!(self.why(), "Ended by PC");
    }
}

fn usb(b: &Bench) -> Option<Pc<UnixStream>> {
    let stream = UnixStream::connect(b.dir.join("run/screencast/stream.sock")).ok()?;
    stream.set_read_timeout(Some(LONGEST)).unwrap();
    Some(Pc(stream))
}

fn network(address: &str) -> Option<Pc<TcpStream>> {
    // a Mac waits long for an address that it does not have
    let stream = TcpStream::connect_timeout(&address.parse().unwrap(), LONGEST).ok()?;
    stream.set_read_timeout(Some(LONGEST)).unwrap();
    Some(Pc(stream))
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

struct Ports {
    stream: u16,
    discovery: u16,
}

impl Ports {
    fn at(&self) -> String {
        format!("127.0.0.1:{}", self.stream)
    }
}

/// Goggles that were in use before there was sharing: every PC gets the camera.
fn new(name: &str) -> (Bench, Ports) {
    let (mut b, ports) = as_delivered(name);
    b.core.set("share", "before", "on").unwrap();
    (b, ports)
}

/// Home says that there is no aircraft.
fn no_drone(dir: &Path) {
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
        fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
        fs::write(dir.join(file), text).unwrap();
    }
}

fn shares(b: &mut Bench) {
    b.until("sharing", |b| b.phase("share") == Phase::On);
}

fn as_delivered(name: &str) -> (Bench, Ports) {
    let ports = Ports {
        stream: free_port(),
        discovery: free_port(),
    };
    let written = format!("{} {}", ports.stream, ports.discovery);
    (
        Bench::new(name, &["net", ID, "share"], |dir| {
            fs::write(dir.join("ports"), &written).unwrap();
            no_drone(dir);
        }),
        ports,
    )
}

/// With a network.
fn on(name: &str) -> (Bench, Ports) {
    let (mut b, ports) = new(name);
    b.on("net");
    b.on(ID);
    shares(&mut b);
    waits_at(&mut b, &ports.at());
    (b, ports)
}

fn waits_at(b: &mut Bench, address: &str) {
    let detail = format!("For a PC on USB, or at {address}");
    b.until("waiting there", |b| b.status(ID).detail == detail);
}

fn waits_on_usb_alone(b: &mut Bench) {
    b.until("waiting on USB", |b| {
        b.status(ID).detail == "For a PC on USB"
    });
}

/// `None`: no answer.
fn find(port: u16, question: &[u8]) -> Option<String> {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    socket.send_to(question, ("127.0.0.1", port)).unwrap();
    let mut answer = [0; 64];
    let (n, _) = socket.recv_from(&mut answer).ok()?;
    Some(String::from_utf8(answer[..n].to_vec()).unwrap())
}

#[test]
fn over_usb_it_needs_no_network_and_serves_one_pc_after_the_other() {
    let (mut b, _) = new("cast-usb");
    b.on(ID);
    shares(&mut b);
    waits_on_usb_alone(&mut b);
    assert_eq!(b.phase("net"), Phase::Off);
    assert!(fs::read_to_string(b.dir.join("run/screencast/ready"))
        .unwrap()
        .trim()
        .parse::<u32>()
        .is_ok());
    for nonce in [1, 2] {
        let mut pc = usb(&b).unwrap();
        pc.hello(nonce, H264, 0);
        assert_eq!(
            pc.until("INFO"),
            record("INFO", &[5, nonce, 1920, 1080, 60, 1])[8..]
        );
        pc.sees_frames();
        b.until("shown", |b| {
            b.status(ID).tone == Tone::Good && b.status(ID).detail == "PC on USB"
        });
        pc.quits();
        waits_on_usb_alone(&mut b);
    }
    let mut pc = usb(&b).unwrap();
    pc.hello(3, NV12, 2);
    assert_eq!(pc.until("INFO"), record("INFO", &[5, 3, 8, 8, 30, 2])[8..]);
    pc.sees_frames();
    b.off(ID);
    assert_eq!(pc.why(), "Screen mirroring to PC is off");
    assert!(usb(&b).is_none());
    assert_eq!(
        fs::read_dir(b.dir.join("run/screencast")).unwrap().count(),
        0,
        "nothing stays"
    );
}

/// The sharing service works for it, and says who may watch.
#[test]
fn a_pc_on_the_network_watches_only_when_it_is_open() {
    let (mut b, ports) = as_delivered("cast-may");
    b.on("net");
    assert_eq!(b.phase("share"), Phase::Off);
    b.on(ID);
    shares(&mut b);
    let ask = |format, scale| {
        let mut pc = network(&ports.at()).unwrap();
        pc.hello(1, format, scale);
        pc
    };
    let closed = "Password required. Use USB, trusted Wi-Fi or the web page";
    assert_eq!(ask(NV12, 4).why(), closed);
    let has_feed = cfg!(feature = "feed");
    // it has no login: the drone view is all that it can get
    let menus = "Goggles view: USB or web page with login";
    let why = if has_feed { closed } else { menus };
    assert_eq!(ask(H264, 0).why(), why);
    if has_feed {
        b.core.set("share", "feed", "Off").unwrap();
    }
    let mut near = usb(&b).unwrap();
    near.hello(2, H264, 0);
    near.sees_frames();
    near.quits();
    assert!(b.core.set("share", "view", "Open").is_err());
    waits_at(&mut b, &ports.at());
    assert_eq!(ask(H264, 0).why(), menus);
    b.core.set("share", "view", "Off").unwrap();
    b.until("off", |b| b.status("share").text == "Off");
    b.off(ID);
    b.until("over", |b| b.phase("share") == Phase::Off);
}

#[test]
fn over_the_network_it_is_found_and_watched_by_one_pc() {
    let (mut b, ports) = on("cast-net");
    assert_eq!(
        find(ports.discovery, b"TGD?").unwrap(),
        format!("TGD! 127.0.0.1 {}\n", ports.stream)
    );
    assert_eq!(find(ports.discovery, b"TGD"), None);
    assert!(
        network(&format!("127.0.0.2:{}", ports.stream)).is_none(),
        "on its address alone"
    );
    let mut pc = network(&ports.at()).unwrap();
    pc.hello(1, NV12, 2);
    assert_eq!(pc.why(), "NV12 over the network needs scale 4");
    let mut pc = network(&ports.at()).unwrap();
    pc.hello(2, NV12, 4);
    pc.sees_frames();
    b.until("shown", |b| b.status(ID).detail == "PC 127.0.0.1");
    let mut second = network(&ports.at()).unwrap();
    second.hello(3, NV12, 4);
    assert_eq!(second.why(), "In use by another PC");
    pc.sees_frames();
    pc.quits();
}

#[test]
fn a_pc_on_usb_closes_the_network_until_it_is_gone() {
    let (mut b, ports) = on("cast-first");
    let mut far = network(&ports.at()).unwrap();
    far.hello(1, NV12, 4);
    far.sees_frames();
    // a cable alone, and a request that cannot be, change nothing
    let _silent = usb(&b).unwrap();
    let mut wrong = usb(&b).unwrap();
    wrong.hello(2, NV12, 3);
    wrong.why();
    b.core.step();
    far.sees_frames();
    let mut near = usb(&b).unwrap();
    near.hello(3, H264, 0);
    b.until("over USB", |b| b.status(ID).detail == "PC on USB");
    near.sees_frames();
    assert_eq!(far.why(), "In use over USB");
    assert!(network(&ports.at()).is_none());
    assert_eq!(find(ports.discovery, b"TGD?"), None);
    let mut second = usb(&b).unwrap();
    second.hello(4, H264, 0);
    assert!(second.why().starts_with("In use by another PC"));
    near.sees_frames();
    near.quits();
    waits_at(&mut b, &ports.at());
    let mut far = network(&ports.at()).unwrap();
    far.hello(5, NV12, 4);
    far.sees_frames();
    far.quits();
}

#[test]
fn many_questions_do_not_make_as_many_answers() {
    let (_b, ports) = on("cast-flood");
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(300)))
        .unwrap();
    for _ in 0..100 {
        socket
            .send_to(b"TGD?", ("127.0.0.1", ports.discovery))
            .unwrap();
    }
    let answers = std::iter::from_fn(|| socket.recv_from(&mut [0; 64]).ok()).count();
    assert!((1..=32).contains(&answers), "{answers}");
    std::thread::sleep(Duration::from_secs(1));
    assert!(find(ports.discovery, b"TGD?").is_some());
}

#[test]
fn it_goes_on_over_usb_without_the_network() {
    let (mut b, ports) = on("cast-gone");
    let mut pc = network(&ports.at()).unwrap();
    pc.hello(1, NV12, 4);
    pc.sees_frames();
    b.core.press("net", "gone");
    waits_on_usb_alone(&mut b);
    assert_eq!(pc.why(), "Network changed or disconnected");
    assert!(network(&ports.at()).is_none());
    let mut pc = usb(&b).unwrap();
    pc.hello(2, H264, 0);
    pc.sees_frames();
    pc.quits();
    // a Mac has only the first address of its own network
    let new = if cfg!(target_os = "macos") {
        "127.0.0.1"
    } else {
        "127.0.0.2"
    };
    b.core.press("net", new);
    waits_at(&mut b, &format!("{new}:{}", ports.stream));
    let old = network(&ports.at());
    assert_eq!(old.is_some(), new == "127.0.0.1");
}

#[test]
fn a_taken_port_is_told() {
    let (mut b, ports) = new("cast-taken");
    let port = ports.stream;
    let taken = TcpListener::bind(ports.at()).unwrap();
    b.on("net");
    b.on(ID);
    shares(&mut b);
    b.until("told", |b| b.status(ID).tone == Tone::Warning);
    assert!(b
        .status(ID)
        .detail
        .starts_with(&format!("Port {port} not available")));
    assert!(usb(&b).is_some());
    drop(taken);
    waits_at(&mut b, &format!("127.0.0.1:{port}"));
}

#[test]
fn killed_while_a_pc_watches_it_can_start_again() {
    let (mut b, _) = new("cast-killed");
    b.on(ID);
    shares(&mut b);
    let mut pc = usb(&b).unwrap();
    pc.hello(1, H264, 0);
    pc.sees_frames();
    let pid = fs::read_to_string(b.dir.join("run/screencast/ready")).unwrap();
    assert!(Command::new("kill")
        .args(["-9", pid.trim()])
        .status()
        .unwrap()
        .success());
    b.fails(ID, "Crashed");
    while pc.next().is_some() {}
    b.core.switch(ID, true);
    b.until("on again", |b| b.phase(ID) == Phase::On);
    shares(&mut b);
    assert_ne!(
        fs::read_to_string(b.dir.join("run/screencast/ready")).unwrap(),
        pid
    );
    let mut pc = usb(&b).unwrap();
    pc.hello(2, H264, 0);
    pc.sees_frames();
    pc.quits();
}

#[test]
fn connections_that_say_nothing_keep_nobody_out() {
    let (_b, ports) = on("cast-silent");
    let _silent: Vec<_> = (0..3).map(|_| network(&ports.at()).unwrap()).collect();
    let mut pc = network(&ports.at()).unwrap();
    pc.hello(1, NV12, 4);
    pc.sees_frames();
    assert!(network(&ports.at()).unwrap().next().is_none(), "no fifth");
    pc.quits();
}

/// What a PC's request starts. How it ends, while the core goes on.
fn ask(b: &mut Bench, channel: &mut Channel, id: &str) -> bool {
    let mut asking: Child = Command::new(PLUGINS)
        .args([id, "--ask", "--fps", "60"])
        .env("TG_RUN_ROOT", b.dir.join("run"))
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = asking.try_wait().unwrap() {
            return status.success();
        }
        assert!(Instant::now() < end, "it never ends");
        let changed = b.core.step();
        channel.step(&mut b.core, changed);
        sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_pc_gets_it_in_a_new_process() {
    let (mut b, _) = new("ask");
    let mut channel = Channel::open(&b.dir.join("run/core/core.sock")).unwrap();
    let ready = b.dir.join("run/screencast/ready");
    let mut last = String::new();
    for _ in 0..2 {
        assert!(ask(&mut b, &mut channel, "screencast"));
        assert_eq!(b.phase("screencast"), Phase::On);
        let now = fs::read_to_string(&ready).unwrap();
        assert_ne!(now, last);
        last = now;
    }
    assert!(!ask(&mut b, &mut channel, "nobody"));
}

#[test]
fn without_a_core_a_pc_gets_nothing_at_once() {
    let dir = env!("CARGO_TARGET_TMPDIR");
    let asked = Command::new(PLUGINS)
        .args(["screencast", "--ask"])
        .env("TG_RUN_ROOT", dir)
        .status();
    assert!(!asked.unwrap().success());
}
