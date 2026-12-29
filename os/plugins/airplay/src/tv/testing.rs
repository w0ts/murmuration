//! For the tests: DJI's video service, and an Apple TV that has its own time. Both are made up.

use std::io::{self, Read};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tg_sys::mdc::{Buffer, Channel, Media, Memory, Receive, Service, What};

use super::client::Response;
use crate::codes::Codes;
use crate::keyring::Keyring;
use crate::line::{Line, Sealer};
use crate::pairing::Pairing;
use crate::plist::{self, dict, int, text, Value};
use crate::rtsp::{Answer, Request, BYTES, LIST};
use crate::testing::sps;
use crate::video;

/// Parameters (PPS), a key picture, and one that needs it.
pub const PARTS: [&[u8]; 3] = [&[0x68, 1, 2], &[0x65, 1, 2], &[0x61, 3]];

/// With start codes.
pub fn marked(parts: &[&[u8]]) -> Vec<u8> {
    let marked = parts.iter().flat_map(|p| [&[0, 0, 0, 1], *p].concat());
    marked.collect()
}

/// An answer that tells the TV's time.
pub fn response(heads: &[(&str, &str)]) -> Response {
    let full = |n: &str| match n {
        "Timestamp" => "X-Apple-RequestReceivedTimestamp",
        _ => "X-Apple-ProcessingTime",
    };
    let heads = heads
        .iter()
        .map(|(n, v)| (full(n).to_string(), v.to_string()));
    Response::new(200, heads.collect())
}

pub struct Frame {
    memory: Vec<u8>,
    len: u32,
}

impl Frame {
    pub fn new(data: &[u8], parameters: &[u8]) -> Self {
        Frame {
            memory: [data, parameters].concat(),
            len: data.len() as u32,
        }
    }
}

impl Buffer for Frame {
    fn what(&self) -> What {
        What::Encoded {
            len: self.len,
            extra_at: self.len,
            extra_len: self.memory.len() as u32 - self.len,
        }
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(self);
        true
    }
}

impl Memory for Frame {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let part = self.memory.get(at..at + into.len());
        part.map(|p| into.copy_from_slice(p)).is_some()
    }
}

/// A key picture and nine others, again and again.
pub struct Video {
    pub silent: bool,
}

struct Playing {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Media for Video {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        let (over, silent) = (Arc::new(AtomicBool::new(false)), self.silent);
        let until = over.clone();
        let parameters = marked(&[&sps(1920, 1080), PARTS[0]]);
        let play = move || {
            for n in (0..10).cycle() {
                if until.load(Ordering::Relaxed) {
                    return;
                }
                if !silent && n == 0 {
                    to.came(&Frame::new(&marked(&[PARTS[1]]), &parameters));
                } else if !silent {
                    to.came(&Frame::new(&marked(&[PARTS[2]]), &[]));
                }
                thread::sleep(Duration::from_millis(5));
            }
        };
        Ok(Box::new(Playing {
            over,
            thread: Some(thread::spawn(play)),
        }))
    }
}

impl Service for Playing {
    fn receive(&mut self, _: &Channel) -> Result<(), String> {
        Ok(())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

pub const CLOCK: i64 = -6_144_091_866_766_770_166;
pub const NEW_CLOCK: i64 = 77;
/// Milliseconds since it was switched on.
const TIME: u64 = 86_400_000;

/// What the made-up Apple TV does otherwise.
#[derive(Clone, Copy, Default)]
pub struct Moods {
    /// It keeps the name of its clock for itself.
    pub hides_clock: bool,
    /// To the first wish of a session.
    pub refuses: Option<u16>,
    /// Nor does it know us.
    pub shows_no_code: bool,
}

/// Heads of the picture's packets, and what was inside.
type Packet = (Vec<u8>, Vec<u8>);

/// It lets everybody in, and takes one session at a time.
pub struct AppleTv {
    pub address: SocketAddrV4,
    /// Each request, and what the wishes had in them.
    pub asked: mpsc::Receiver<(String, Option<Value>)>,
    pub packets: mpsc::Receiver<Packet>,
}

struct Side {
    line: Line,
    shared: Option<Vec<u8>>,
    pictures: Option<TcpListener>,
    moods: Moods,
    packets: mpsc::Sender<Packet>,
}

impl AppleTv {
    pub fn start(ring: Arc<Keyring>, moods: Moods) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let SocketAddr::V4(address) = listener.local_addr().unwrap() else {
            panic!("not an address of version 4");
        };
        let (tell, asked) = mpsc::channel();
        let (sends, packets) = mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut side = Side {
                    line: Line::new(stream.unwrap()),
                    shared: None,
                    pictures: None,
                    moods,
                    packets: sends.clone(),
                };
                let mut pairing = Pairing::new(
                    ring.clone(),
                    Arc::new(Codes::new(false)),
                    (*address.ip()).into(),
                );
                while let Ok(Some(request)) = side.line.next() {
                    let what = format!("{} {}", request.method, request.path);
                    let told = tell.send((what, plist::read(&request.body)));
                    if told.is_err() || side.serve(&request, &mut pairing).is_err() {
                        break;
                    }
                }
            }
        });
        AppleTv {
            address,
            asked,
            packets,
        }
    }
}

impl Side {
    fn serve(&mut self, request: &Request, pairing: &mut Pairing) -> io::Result<()> {
        let mut shared = None;
        let answer = match request.path.as_str() {
            "/pair-setup" => {
                let reply = pairing.setup(&request.body).unwrap();
                shared = reply.shared;
                Answer::with(BYTES, reply.body)
            }
            "/info" => {
                let info = dict([("statusFlags", int(4)), ("sourceVersion", text("960.13.1"))]);
                Answer::with(LIST, plist::write(&info))
            }
            "/pair-verify" | "/pair-pin-start" if self.moods.shows_no_code => Answer::empty(403),
            _ if request.method == "SETUP" => self.setup(&plist::read(&request.body).unwrap()),
            _ => Answer::empty(200),
        };
        let written = answer.write(request);
        let end = written.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let time =
            format!("\r\nX-Apple-RequestReceivedTimestamp: {TIME}\r\nX-Apple-ProcessingTime: 0");
        let all = [&written[..end], time.as_bytes(), &written[end..]].concat();
        self.line.send(&all)?;
        if let Some(shared) = shared {
            self.line.encrypt(&shared)?;
            self.shared = Some(shared);
        }
        if request.method == "RECORD" {
            self.watch();
        }
        Ok(())
    }

    fn setup(&mut self, wish: &Value) -> Answer {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = int(listener.local_addr().unwrap().port());
        let shared = self.shared.clone().unwrap();
        if let Some(streams) = wish.get("streams").and_then(Value::list) {
            let id = streams[0].get("streamConnectionID").unwrap().int().unwrap();
            self.shared = Some(video::key(&shared, id as u64).into());
            self.pictures = Some(listener);
            let stream = dict([("type", int(110)), ("dataPort", port)]);
            let answer = dict([("streams", Value::List(vec![stream]))]);
            return Answer::with(LIST, plist::write(&answer));
        }
        if let Some(code) = self.moods.refuses {
            return Answer::empty(code);
        }
        if wish.get("timingProtocol") == Some(&text("NTP")) {
            return Answer::with(LIST, plist::write(&dict([])));
        }
        thread::spawn(move || new_clock(&listener, &shared));
        let clock = if self.moods.hides_clock { 0 } else { CLOCK };
        let peer = dict([("ClockID", int(clock))]);
        let answer = dict([("eventPort", port), ("timingPeerInfo", peer)]);
        Answer::with(LIST, plist::write(&answer))
    }

    /// Reads the pictures until the other side closes.
    fn watch(&mut self) {
        let mut stream = self.pictures.take().unwrap().accept().unwrap().0;
        let key: [u8; 32] = self.shared.clone().unwrap().try_into().unwrap();
        let (mut opener, tell) = (Sealer::new(&key), self.packets.clone());
        thread::spawn(move || {
            let mut head = [0; 128];
            while stream.read_exact(&mut head).is_ok() {
                let long = u32::from_le_bytes(head[..4].try_into().unwrap());
                let mut body = vec![0; long as usize];
                stream.read_exact(&mut body).unwrap();
                if head[4] == 0 {
                    body = opener.open(&head, &mut body).unwrap().to_vec();
                }
                if tell.send((head.into(), body)).is_err() {
                    return;
                }
            }
        });
    }
}

/// Over the connection for events: its clock has a new name. The answer has to come.
fn new_clock(listener: &TcpListener, shared: &[u8]) {
    let mut line = Line::new(listener.accept().unwrap().0);
    let (from, to) = (
        b"Events-Read-Encryption-Key",
        b"Events-Write-Encryption-Key",
    );
    line.encrypt_with(shared, b"Events-Salt", from, to).unwrap();
    let value = dict([("ClockID", int(NEW_CLOCK))]);
    let event = dict([("type", text("updateTimingPeerInfo")), ("value", value)]);
    let body = plist::write(&event);
    let head = format!(
        "POST /command RTSP/1.0\r\nCSeq: 1\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    line.send(&[head.as_bytes(), &body].concat()).unwrap();
    assert_eq!(line.answer().unwrap().0, 200);
    // it stays open
    let _ = line.next();
}
