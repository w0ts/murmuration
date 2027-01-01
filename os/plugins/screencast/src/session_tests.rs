//! A PC that speaks the protocol, on the other end of a socket.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{sleep, JoinHandle};
use std::time::{Duration, Instant};

use plugin_share::client::Share;
use plugin_share::rules::{Mode, Rules, NEEDS_LOGIN, NEEDS_PASSWORD, OFF};
use plugin_share::source::{self, Source};
use plugin_share::testing::Goggles;
use plugin_share::{Config, Server, Set};
use tg_sys::mdc::{Channel, Kind, Media, Receive, Service};

use crate::room::Stop;
use crate::session::{serve, Host, Peer, SWITCHED_OFF};
use crate::testing::{picture, unit};
use crate::wire::{numbers, record, u32_at, Format};

/// A frame every few milliseconds, every one a key frame, while a channel is received.
#[derive(Default)]
struct Video {
    running: Arc<Mutex<Option<Kind>>>,
    dies: bool,
    /// Bytes of each frame more than usual.
    more: usize,
}

struct Playing(Arc<Mutex<Option<Kind>>>, Option<JoinHandle<()>>);

impl Media for Video {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        let (running, dies) = (self.running.clone(), self.dies);
        let frame = [&b"frame"[..], &vec![7; self.more]].concat();
        let play = move || {
            sleep(Duration::from_millis(5));
            while Arc::strong_count(&running) > 2 {
                match *running.lock().unwrap() {
                    Some(Kind::Encoded) => to.came(&unit(&frame, true)),
                    Some(Kind::Picture) => to.came(&picture(16, 8)),
                    None => {}
                }
                if dies {
                    to.died();
                }
                sleep(Duration::from_millis(5));
            }
        };
        Ok(Box::new(Playing(
            self.running.clone(),
            Some(std::thread::spawn(play)),
        )))
    }
}

impl Service for Playing {
    fn receive(&mut self, channel: &Channel) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(channel.kind);
        Ok(())
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        *self.0.lock().unwrap() = None;
        self.0 = Default::default();
        self.1.take().unwrap().join().unwrap();
    }
}

struct Pc {
    stream: UnixStream,
    host: Here,
    stop: Arc<Stop>,
    session: Option<JoinHandle<()>>,
}

const USB: Peer = Peer::Usb;

/// The host, and the sharing service beside it.
#[derive(Clone)]
struct Here(Arc<(Host, Mutex<Server>, Goggles)>);

impl std::ops::Deref for Here {
    type Target = Host;
    fn deref(&self) -> &Host {
        &self.0 .0
    }
}

impl Here {
    fn set(&self, mode: Mode, as_before: bool) {
        self.0 .1.lock().unwrap().set(set(mode, as_before));
    }
}

fn set(mode: Mode, as_before: bool) -> Set {
    Set {
        rules: Rules {
            view: mode,
            as_before,
            ..Rules::default()
        },
        ..Set::default()
    }
}

fn connect_to(host: &Here, peer: Peer) -> Pc {
    let (stream, theirs) = UnixStream::pair().unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    let stop = Arc::new(Stop::default());
    let (h, s) = (host.clone(), stop.clone());
    let session = Some(std::thread::spawn(move || {
        serve(&h, theirs.into(), &peer, &s)
    }));
    Pc {
        stream,
        host: host.clone(),
        stop,
        session,
    }
}

/// As it was before there were settings: everybody may watch.
fn host(video: Video) -> Here {
    let (g, video) = (Goggles::new("pc"), Arc::new(video));
    std::fs::create_dir_all(g.root().join("run/share")).unwrap();
    let config = Config {
        lingers: Duration::ZERO,
        ..Config::usual(
            g.root().join("run/share").join(plugin_share::SOCKET),
            g.root().into(),
            video.clone(),
            Duration::from_millis(30),
        )
    };
    let share = Share::beside(&g.root().join("run/screencast"));
    let server = Server::start(config, set(Mode::Password, true)).unwrap();
    Here(Arc::new((
        Host::new(video, share, mpsc::channel().0),
        Mutex::new(server),
        g,
    )))
}

fn connect() -> Pc {
    connect_to(&host(Video::default()), USB)
}

fn hello(nonce: u32, format: u32, scale: u32, fps: u32) -> Vec<u8> {
    record(b"HELO", &numbers(&[5, nonce, format, scale, fps]), 0)
}

impl Pc {
    fn say(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }
    fn next(&mut self) -> (String, Vec<u8>) {
        let mut head = [0; 8];
        self.stream.read_exact(&mut head).unwrap();
        let mut body = vec![0; u32_at(&head, 0) as usize - 4];
        self.stream.read_exact(&mut body).unwrap();
        (String::from_utf8(head[4..].to_vec()).unwrap(), body)
    }
    /// The next one with this tag.
    fn until(&mut self, tag: &str) -> Vec<u8> {
        loop {
            match self.next() {
                (got, body) if got == tag => return body,
                (got, body) => assert!(got != "DONE", "{:?}", String::from_utf8(body)),
            }
        }
    }
    fn info(&mut self, nonce: u32) -> Vec<u8> {
        loop {
            let info = self.until("INFO");
            if u32_at(&info, 4) == nonce {
                return info;
            }
        }
    }
    /// What DONE says. Nothing comes after it, and the place is free again.
    fn why(mut self) -> String {
        let why = loop {
            match self.next() {
                (tag, why) if tag == "DONE" => break why,
                _ => {}
            }
        };
        let mut rest = vec![];
        self.stream.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty());
        self.session.take().unwrap().join().unwrap();
        assert_eq!(self.host.viewer(), None);
        String::from_utf8(why).unwrap()
    }
    /// Three frames, then it quits.
    fn watches(mut self, nonce: u32) {
        self.info(nonce);
        for _ in 0..3 {
            self.until("FRAM");
        }
        self.say(&record(b"QUIT", &[], 0));
        assert_eq!(self.why(), "Ended by PC");
    }
}

#[test]
fn frames_come_whole_and_numbered() {
    let mut pc = connect();
    pc.say(&[b"left over", &hello(7, 1, 0, 0)[..]].concat());
    assert_eq!(pc.info(7), numbers(&[5, 7, 1920, 1080, 60, 1]));
    let first = pc.until("FRAM");
    let next = pc.until("FRAM");
    assert_eq!(
        (u32_at(&first, 8), &first[12..]),
        (0, &b"\0\0\0\x01\x67\x01\x02\x03frame"[..])
    );
    assert_eq!(u32_at(&next, 8), 1);
    pc.say(&record(b"PING", &[1, 2, 3, 4, 5, 6, 7, 8], 0));
    let pong = pc.until("PONG");
    assert_eq!(
        (&pong[..8], pong.len()),
        (&[1, 2, 3, 4, 5, 6, 7, 8][..], 16)
    );
    let stat = pc.until("STAT");
    assert_eq!(stat.len(), 52);
    assert!(u32_at(&stat, 8) >= 1000 && u32_at(&stat, 16) > 10);
    assert_eq!(pc.host.viewer().unwrap().format, Format::H264);
    pc.say(&record(b"QUIT", &[], 0));
    assert_eq!(pc.why(), "Ended by PC");
}

#[test]
fn a_hello_left_in_the_cable_does_not_keep_the_pc_waiting() {
    let mut pc = connect();
    pc.say(&hello(111, 1, 0, 0));
    pc.say(&hello(222, 1, 0, 0));
    pc.watches(222);
    // the same request in other words
    let mut pc = connect();
    pc.say(&hello(666, 2, 0, 0));
    pc.say(&hello(777, 2, 2, 30));
    pc.watches(777);
    // with its QUIT, all at once
    let mut pc = connect();
    pc.say(
        &[
            hello(888, 0, 0, 0),
            record(b"QUIT", &[], 0),
            hello(999, 1, 0, 0),
        ]
        .concat(),
    );
    pc.watches(999);
}

#[test]
fn another_request_meanwhile_ends_it_with_a_reason() {
    let mut pc = connect();
    pc.say(&hello(444, 2, 2, 10));
    assert_eq!(pc.info(444), numbers(&[5, 444, 8, 4, 10, 2]));
    let frame = pc.until("FRAM");
    assert_eq!(frame.len(), 12 + 8 * 4 * 3 / 2);
    pc.say(&hello(555, 1, 0, 0));
    pc.info(555);
    assert!(pc.why().contains("Request changed"));
}

#[test]
fn a_request_that_cannot_be_gets_its_reason() {
    let network = || Peer::Network("192.168.4.9".into());
    for (peer, request, why) in [
        (USB, hello(1, 0, 2, 10), "scale and fps must be 0"),
        (USB, hello(1, 2, 3, 0), "scale 3"),
        (network(), hello(1, 2, 2, 0), "needs scale 4"),
        (USB, record(b"HELO", &numbers(&[4, 1, 1, 0, 0]), 0), "PC 4,"),
    ] {
        let mut pc = connect_to(&host(Video::default()), peer);
        pc.say(&request);
        assert_eq!(pc.next().0, "INFO");
        let got = pc.why();
        assert!(got.contains(why), "{got}");
    }
    let mut pc = connect_to(&host(Video::default()), network());
    pc.say(&hello(1, 2, 4, 0));
    pc.watches(1);
}

#[test]
fn one_pc_watches_at_a_time() {
    let host = host(Video::default());
    let silent = connect_to(&host, USB);
    let mut first = connect_to(&host, USB);
    first.say(&hello(1, 1, 0, 0));
    first.until("FRAM");
    let mut second = connect_to(&host, USB);
    second.say(&hello(2, 1, 0, 0));
    second.info(2);
    let mut why = vec![];
    second.stream.read_to_end(&mut why).unwrap();
    assert!(why.ends_with(b"In use by another PC"));
    first.say(&record(b"QUIT", &[], 0));
    assert_eq!(first.why(), "Ended by PC");
    let mut third = connect_to(&host, USB);
    third.say(&hello(3, 1, 0, 0));
    third.watches(3);
    silent.stop.set(SWITCHED_OFF);
}

#[test]
fn a_stop_is_told_to_a_pc_that_reads() {
    let mut pc = connect();
    pc.say(&hello(1, 1, 0, 0));
    pc.until("FRAM");
    pc.stop.set(SWITCHED_OFF);
    assert_eq!(pc.why(), "Screen mirroring to PC is off");
}

#[test]
fn a_pc_that_does_not_read_or_is_gone_ends_it() {
    let mut pc = connect();
    pc.say(&hello(1, 1, 0, 0));
    pc.until("FRAM");
    let from = Instant::now();
    pc.session.take().unwrap().join().unwrap();
    assert!(from.elapsed() < Duration::from_secs(9));
    let mut pc = connect();
    pc.say(&hello(1, 1, 0, 0));
    pc.until("FRAM");
    let session = pc.session.take().unwrap();
    drop(pc);
    session.join().unwrap();
}

#[test]
fn a_pc_on_the_network_that_does_not_read_ends_it() {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let mut pc = TcpStream::connect(door.local_addr().unwrap()).unwrap();
    let theirs = door.accept().unwrap().0;
    let host = host(Video {
        // the buffers of both ends are full soon
        more: 1 << 20,
        ..Default::default()
    });
    let (h, stop) = (host.clone(), Stop::default());
    let peer = Peer::Network("127.0.0.1".into());
    pc.write_all(&hello(1, 1, 0, 0)).unwrap();
    let (tell, ended) = mpsc::channel();
    std::thread::spawn(move || {
        serve(&h, theirs.into(), &peer, &stop);
        tell.send(()).unwrap();
    });
    assert!(
        ended.recv_timeout(Duration::from_secs(9)).is_ok(),
        "it waits for the PC"
    );
    assert_eq!(host.viewer(), None);
}

#[test]
fn what_is_not_the_protocol_and_a_dead_service_end_it() {
    let mut pc = connect();
    pc.say(&hello(1, 1, 0, 0));
    pc.until("FRAM");
    pc.say(b"\xff\xff\xff\xffHTTP");
    assert_eq!(pc.why(), "Invalid data from PC");
    let mut pc = connect_to(
        &host(Video {
            dies: true,
            ..Default::default()
        }),
        USB,
    );
    pc.say(&hello(1, 1, 0, 0));
    assert_eq!(pc.why(), "DJI video service stopped");
}

#[test]
fn once_somebody_has_chosen_the_setting_counts_here_too() {
    let network = || Peer::Network("192.168.4.9".into());
    let host = host(Video::default());
    let begin = |peer, format, scale| {
        let mut pc = connect_to(&host, peer);
        pc.say(&hello(1, format, scale, 0));
        pc
    };
    let mut before = begin(network(), 2, 4);
    before.until("FRAM");
    host.set(Mode::Password, false);
    assert_eq!(before.why(), NEEDS_PASSWORD);
    // the camera, too: nobody comes in this way who could not before
    assert_eq!(begin(network(), 2, 4).why(), NEEDS_PASSWORD);
    let mut cable = begin(USB, 1, 0);
    cable.until("FRAM");
    host.0 .2.dji("linked=1\narmed=1\nlost=0\nlosses=1");
    assert_eq!(cable.why(), "Drone armed");
    let mut camera = begin(USB, 2, 4);
    camera.until("FRAM");
    host.0 .2.dji("linked=0\narmed=0\nlost=0");
    camera.say(&record(b"QUIT", &[], 0));
    assert_eq!(camera.why(), "Ended by PC");
    host.set(Mode::Off, false);
    assert_eq!(begin(network(), 2, 4).why(), NEEDS_PASSWORD);
    assert_eq!(begin(USB, 1, 0).why(), OFF);
}

/// The PC program has no login. So over the Wi-Fi it gets the drone's picture when that is shared, and never the menus.
#[test]
fn over_the_wifi_there_is_the_drone_view_in_place_of_the_goggles_view() {
    let host = host(Video::default());
    let folder = host.0 .2.root().join("run").join(source::ID);
    std::fs::create_dir_all(&folder).unwrap();
    let source = Source::listen(&folder).unwrap();
    source.ready();
    let begin = || {
        let mut pc = connect_to(&host, Peer::Network("192.168.4.9".into()));
        pc.say(&hello(1, 1, 0, 0));
        pc
    };
    let sets = |view, feed, as_before| {
        let mut new = set(view, as_before);
        new.rules.feed = feed;
        host.0 .1.lock().unwrap().set(new);
    };
    for (view, as_before) in [(Mode::Open, false), (Mode::Password, true)] {
        sets(view, Mode::Off, as_before);
        assert_eq!(begin().why(), NEEDS_LOGIN);
        sets(view, Mode::Password, as_before);
        assert_eq!(begin().why(), NEEDS_PASSWORD);
    }
    sets(Mode::Password, Mode::Open, false);
    let mut pc = begin();
    let begun = Instant::now();
    while !source.is_watched() {
        assert!(begun.elapsed() < Duration::from_secs(5));
        sleep(Duration::from_millis(5));
    }
    source.picture(b"\0\0\0\x01\x67sets", b"\0\0\0\x01\x65drone");
    assert_eq!(pc.info(1), numbers(&[5, 1, 960, 536, 30, 1]));
    let got = pc.until("FRAM");
    assert!(got.windows(5).any(|w| w == b"drone"));
}
