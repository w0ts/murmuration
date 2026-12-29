//! A made-up phone against the whole server, all on this computer.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::codes::{Codes, NO_CODE};
use crate::keyring::Keyring;
use crate::line::{Line, Sealer};
use crate::pairing::phone::Phone;
use crate::plist::{self, dict, int, text, Value};
use crate::server::Server;
use crate::session::{Event, Ports, Shared};
use crate::testing::{damaged, dji, no_aircraft, nowhere, record, sps, Folder, Screen};
use crate::trace::Trace;
use crate::video::{self, phone as packets};
use tg_screen::Guard;

pub const HOME: Ipv4Addr = Ipv4Addr::LOCALHOST;
const ID: i64 = -12_345;
const SOON: Duration = Duration::from_secs(10);

pub struct Bench {
    pub folder: Folder,
    /// Of the closer look.
    pub look: Folder,
    pub screen: Screen,
    pub shared: Arc<Shared>,
    events: Receiver<Event>,
    server: Server,
}

pub fn bench(name: &str, ask: bool) -> Bench {
    let folder = Folder::new(name);
    no_aircraft(&folder);
    let look = Folder::in_memory(&format!("{name}-look"));
    let screen = Screen::default();
    let (tell, events) = mpsc::channel();
    let shared = Arc::new(Shared {
        ring: Arc::new(Keyring::open(&folder.0.join("kept")).unwrap()),
        codes: Arc::new(Codes::new(ask)),
        display: Arc::new(screen.clone()),
        guard: Guard::new(&folder.0),
        address: HOME,
        name: "Attic".into(),
        host: "attic".into(),
        ports: Ports::default(),
        busy: false.into(),
        trace: Trace::new(&look.0),
        tell,
    });
    let server = Server::start(shared.clone(), nowhere()).unwrap();
    Bench {
        folder,
        look,
        screen,
        shared,
        events,
        server,
    }
}

impl Bench {
    fn connect(&self) -> Wire {
        let stream = TcpStream::connect((HOME, self.server.port)).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        Wire {
            line: Line::new(stream.try_clone().unwrap()),
            stream,
        }
    }

    /// Paired without a code, and encrypted.
    pub fn trusted(&self) -> (Wire, [u8; 32]) {
        let mut phone = Phone::new();
        phone
            .pair(&mut self.connect().sender(), &|| NO_CODE.into())
            .unwrap();
        let mut wire = self.connect();
        let shared = phone.verify(&mut wire.sender()).unwrap();
        wire.line.encrypt_as_phone(&shared);
        (wire, shared)
    }

    /// The reason of the next end, past everything else.
    fn over(&self) -> Option<String> {
        loop {
            match self.events.recv_timeout(SOON).unwrap() {
                Event::Over(why) => return why,
                Event::Refused(why) => return Some(why),
                _ => {}
            }
        }
    }
}

pub struct Wire {
    line: Line,
    stream: TcpStream,
}

impl Wire {
    pub fn ask(&mut self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let long = body.len();
        let head = format!("{method} {path} RTSP/1.0\r\nCSeq: 1\r\nContent-Length: {long}\r\n\r\n");
        self.line.send(&[head.as_bytes(), body].concat()).unwrap();
        self.line.answer().unwrap()
    }

    fn sender(&mut self) -> impl FnMut(&str, Vec<u8>) -> Vec<u8> + '_ {
        |path, body| {
            let (code, answer) = self.ask("POST", path, &body);
            assert_eq!(code, 200, "{path}");
            answer
        }
    }

    fn setup(&mut self, wish: &Value) -> (u16, Option<Value>) {
        let (code, answer) = self.ask("SETUP", "rtsp://127.0.0.1/1", &plist::write(wish));
        (code, plist::read(&answer))
    }

    /// The whole beginning: the picture's connection.
    pub fn begin(&mut self, clock: u16) -> TcpStream {
        let (code, answer) = self.setup(&hello(clock));
        assert_eq!(code, 200);
        let events = port(&answer.unwrap(), "eventPort");
        TcpStream::connect((HOME, events)).unwrap();
        let screen = dict([("type", int(110)), ("streamConnectionID", int(ID))]);
        let sound = dict([("type", int(96)), ("streamConnections", dict([]))]);
        let wish = dict([("streams", Value::List(vec![sound, screen]))]);
        let (code, answer) = self.setup(&wish);
        assert_eq!(code, 200);
        let answer = answer.unwrap();
        let streams = answer.get("streams").unwrap().list().unwrap();
        assert!(port(&streams[0], "controlPort") > 0);
        assert_eq!(self.ask("RECORD", "/1", &[]).0, 200);
        TcpStream::connect((HOME, port(&streams[1], "dataPort"))).unwrap()
    }

    fn is_closed(&mut self) -> bool {
        matches!(self.stream.read(&mut [0; 1]), Ok(0) | Err(_))
    }
}

fn hello(clock: u16) -> Value {
    dict([
        ("name", text("Zo\u{eb}'s\n phone")),
        ("timingPort", int(clock)),
        ("timingProtocol", text("NTP")),
        ("isScreenMirroringSession", Value::Bool(true)),
    ])
}

pub fn port(answer: &Value, name: &str) -> u16 {
    answer.get(name).unwrap().int().unwrap().try_into().unwrap()
}

pub fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < end, "not {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

pub fn sealer(shared: &[u8]) -> Sealer {
    Sealer::new(&video::key(shared, ID as u64))
}

#[test]
fn a_phone_types_the_code_and_shows_its_screen() {
    let b = bench("se-whole", true);
    let mut phone = Phone::new();
    let mut wire = b.connect();
    assert_eq!(wire.ask("GET", "/info", &[]).0, 200);
    assert_eq!(wire.ask("POST", "/pair-pin-start", &[]).0, 200);
    let code = || b.shared.codes.shown().unwrap();
    phone.pair(&mut wire.sender(), &code).unwrap();
    let shared = phone.verify(&mut wire.sender()).unwrap();
    wire.line.encrypt_as_phone(&shared);

    let clock = UdpSocket::bind((HOME, 0)).unwrap();
    clock.set_read_timeout(Some(SOON)).unwrap();
    let mut picture = wire.begin(clock.local_addr().unwrap().port());
    let mut question = [0; 64];
    assert_eq!(clock.recv_from(&mut question).unwrap().0, 32);

    let mut sealer = sealer(&shared);
    let start = packets::parameters(&record(&sps(498, 1080)));
    picture.write_all(&start).unwrap();
    for n in 0..100 {
        let kind = if n == 0 { 0x65 } else { 0x61 };
        let packet = packets::picture(&mut sealer, &[kind, n]);
        picture.write_all(&packet).unwrap();
    }
    until("shown", || b.screen.pictures().len() == 100);
    let pictures = b.screen.pictures();
    assert!(pictures[0].1 && pictures[0].0.ends_with(&[0, 0, 0, 1, 0x65, 0]));
    assert_eq!(pictures[99], (vec![0, 0, 0, 1, 0x61, 99], false));
    assert_eq!(b.screen.sizes(), [(498, 1080)]);
    assert_eq!(wire.ask("POST", "/feedback", &[]).0, 200);

    assert_eq!(wire.ask("TEARDOWN", "/1", &[]).0, 200);
    assert_eq!(b.over(), None);
    assert_eq!(b.screen.open(), 0);
}

/// A Mac does it when it does not want us. Our side is closed at once, not with the server's next turn.
#[test]
fn one_that_goes_is_let_go() {
    let b = bench("se-goes", true);
    let mut wire = b.connect();
    assert_eq!(wire.ask("OPTIONS", "*", &[]).0, 200);
    wire.stream.shutdown(std::net::Shutdown::Write).unwrap();
    assert!(wire.is_closed());
}

#[test]
fn a_stranger_gets_nowhere() {
    let b = bench("se-stranger", true);
    let mut wire = b.connect();
    for (method, path) in [
        ("SETUP", "/1"),
        ("RECORD", "/1"),
        ("POST", "/fp-setup"),
        ("POST", "/feedback"),
    ] {
        assert_eq!(
            wire.ask(method, path, &plist::write(&hello(1))).0,
            470,
            "{path}"
        );
    }
    assert!(b.screen.sizes().is_empty());
}

#[test]
fn back_ends_the_mirroring() {
    let b = bench("se-back", false);
    let (mut wire, shared) = b.trusted();
    let mut picture = wire.begin(0);
    let start = packets::parameters(&record(&sps(1920, 1080)));
    picture.write_all(&start).unwrap();
    until("open", || b.screen.open() == 1);
    b.screen.back();
    let packet = packets::picture(&mut sealer(&shared), &[0x65]);
    picture.write_all(&packet).unwrap();
    assert_eq!(b.over(), None);
    assert!(wire.is_closed());
    assert_eq!(b.screen.open(), 0);
}

#[test]
fn never_with_an_armed_aircraft() {
    let b = bench("se-armed", false);
    let armed = "data/tinkerglass/run/radio/flying";
    let (mut wire, _) = b.trusted();
    let file = b.folder.put(armed, "1");
    assert_eq!(wire.setup(&hello(0)).0, 403);
    assert_eq!(b.over().unwrap(), "Drone armed");
    std::fs::remove_file(file).unwrap();

    let mut picture = wire.begin(0);
    let start = packets::parameters(&record(&sps(1920, 1080)));
    picture.write_all(&start).unwrap();
    until("open", || b.screen.open() == 1);
    b.folder.put(armed, "1");
    assert_eq!(b.over().unwrap(), "Drone armed");
    assert_eq!(b.screen.open(), 0);
    assert!(wire.is_closed());
}

#[test]
fn never_over_a_connected_aircraft_and_no_pairing_meanwhile() {
    let b = bench("se-dji", false);
    let (mut wire, _) = b.trusted();
    let mut picture = wire.begin(0);
    let start = packets::parameters(&record(&sps(1920, 1080)));
    picture.write_all(&start).unwrap();
    until("open", || b.screen.open() == 1);
    dji(&b.folder, "linked=1\narmed=0\nlost=0");
    assert_eq!(b.over().unwrap(), "DJI drone connected");
    assert_eq!(b.screen.open(), 0);
    assert!(wire.is_closed());

    let mut stranger = b.connect();
    for path in ["/pair-pin-start", "/pair-setup", "/pair-verify"] {
        assert_eq!(stranger.ask("POST", path, &[6, 1, 1, 0, 1, 0]).0, 403);
    }
    assert_eq!(stranger.ask("GET", "/info", &[]).0, 200);
    dji(&b.folder, "linked=0\narmed=0\nlost=0");
    b.trusted();
}

#[test]
fn events_opened_again_and_again_take_no_room() {
    let b = bench("se-events", false);
    let (mut wire, _) = b.trusted();
    let (_, answer) = wire.setup(&hello(0));
    let events = port(&answer.unwrap(), "eventPort");
    let open = || std::fs::read_dir("/dev/fd").unwrap().count();
    let before = open();
    for _ in 0..200 {
        let mut old = TcpStream::connect((HOME, events)).unwrap();
        // first: a Mac refuses it once both sides are closed
        old.set_read_timeout(Some(SOON)).unwrap();
        old.shutdown(std::net::Shutdown::Write).unwrap();
        // closed on the other side too
        assert!(matches!(old.read(&mut [0; 1]), Ok(0) | Err(_)));
    }
    // other tests open some at the same time
    assert!(open() < before + 100, "{before}, now {}", open());
}

#[test]
fn only_one_at_a_time() {
    let b = bench("se-two", false);
    let (mut first, _) = b.trusted();
    let (mut second, _) = b.trusted();
    assert_eq!(first.setup(&hello(0)).0, 200);
    assert_eq!(second.setup(&hello(0)).0, 453);
    drop(first);
    until("free", || !b.shared.busy.load(Ordering::Acquire));
    assert_eq!(second.setup(&hello(0)).0, 200);
}

#[test]
fn what_needs_fairplay_is_refused_with_the_reason() {
    let b = bench("se-fair", false);
    let (mut wire, _) = b.trusted();
    assert_eq!(wire.ask("POST", "/fp-setup", b"FPLY").0, 404);
    assert!(b.over().unwrap().contains("FairPlay"));
    let locked = dict([("ekey", Value::Data(vec![0; 72]))]);
    assert_eq!(wire.setup(&locked).0, 403);
    assert!(b.over().unwrap().contains("FairPlay"));
    assert!(b.screen.sizes().is_empty());
}

#[test]
fn a_picture_with_another_key_ends_it() {
    let b = bench("se-key", false);
    let (mut wire, _) = b.trusted();
    let mut picture = wire.begin(0);
    let start = packets::parameters(&record(&sps(1920, 1080)));
    picture.write_all(&start).unwrap();
    let packet = packets::picture(&mut sealer(&[0; 32]), &[0x65]);
    picture.write_all(&packet).unwrap();
    assert!(b.over().unwrap().contains("Encrypted video"));
}

#[test]
fn broken_input_and_many_connections_do_no_harm() {
    let b = bench("se-broken", false);
    let good = b"POST /pair-setup RTSP/1.0\r\nContent-Length: 6\r\n\r\n\x06\x01\x01\x00\x01\x00";
    let address = SocketAddr::from((HOME, b.server.port));
    for bad in damaged(good, 200) {
        let mut stream = TcpStream::connect(address).unwrap();
        // it may be closed while we still write
        let _ = stream.write_all(&bad);
    }
    let idle: Vec<TcpStream> = (0..40)
        .map(|_| TcpStream::connect(address).unwrap())
        .collect();
    drop(idle);
    let answers = || {
        let mut stream = TcpStream::connect(address).unwrap();
        stream.set_read_timeout(Some(SOON)).unwrap();
        let mut start = [0; 12];
        stream.write_all(b"GET /info RTSP/1.0\r\n\r\n").is_ok()
            && stream.read_exact(&mut start).is_ok()
            && start == *b"RTSP/1.0 200"
    };
    until("answered again", answers);
}

#[test]
fn it_ends_while_a_phone_is_connected() {
    let mut b = bench("se-end", false);
    let (mut wire, _) = b.trusted();
    let mut picture = wire.begin(0);
    let start = packets::parameters(&record(&sps(1920, 1080)));
    picture.write_all(&start).unwrap();
    until("open", || b.screen.open() == 1);
    let begun = Instant::now();
    b.server.end();
    assert!(begun.elapsed() < Duration::from_secs(3));
    assert_eq!(b.screen.open(), 0);
    assert!(wire.is_closed());
}
