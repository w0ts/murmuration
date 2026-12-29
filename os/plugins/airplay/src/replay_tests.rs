//! What a phone sent, once more and without the phone. `AIRPLAY_RECORDING=<file>` with a recording that `tool.rs` made,
//! else one that is made here. The pairing is a new one; the requests, and the pictures' packets, are the recorded ones.
//! The pictures that would have been shown are then beside the recording, as `.h264`, for any player.

use std::io::Write;
use std::net::TcpStream;
use std::{env, fs};

use crate::line::Sealer;
use crate::plist::{self, int, Value};
use crate::session_tests::{bench, port, until, Bench, Wire, HOME};
use crate::testing::{record, sps};
use crate::trace::{read_recording, Kind};
use crate::video::{self, phone as packets};

type Part = (u8, Vec<u8>, Vec<u8>);

/// A phone with ten pictures, while the recording is on.
fn made_up() -> Vec<u8> {
    let b = bench("re-made", false);
    b.look.put("on", "record");
    b.shared.trace.look_now();
    let (mut wire, shared) = b.trusted();
    let mut picture = wire.begin(0);
    let mut sealer = crate::session_tests::sealer(&shared);
    let start = packets::parameters(&record(&sps(498, 1080)));
    picture.write_all(&start).unwrap();
    for n in 0..10 {
        let kind = if n == 0 { 0x65 } else { 0x61 };
        let packet = packets::picture(&mut sealer, &[kind, n]);
        picture.write_all(&packet).unwrap();
    }
    until("shown", || b.screen.pictures().len() == 10);
    assert_eq!(wire.ask("POST", "/unknown", &[]).0, 404);
    let log = fs::read_to_string(b.look.0.join("log")).unwrap();
    for seen in [
        "/pair-verify step 1",
        "SETUP",
        "first picture",
        "/unknown",
        "498 x 1080",
    ] {
        assert!(log.contains(seen), "no {seen}: {log}");
    }
    assert!(!log.contains("phone"), "{log}");
    fs::read(b.look.0.join("recording")).unwrap()
}

/// One phone's way through the recording.
struct Replay {
    wire: Wire,
    shared: [u8; 32],
    sealer: Option<Sealer>,
    id: u64,
    picture: Option<TcpStream>,
    events: Option<TcpStream>,
}

impl Replay {
    fn request(&mut self, head: &[u8], body: &[u8]) {
        let head = String::from_utf8_lossy(head);
        let (method, path) = head.split_once(' ').unwrap();
        if path.starts_with("/pair-") {
            return;
        }
        let list = plist::read(body);
        let streams = list.as_ref().and_then(|l| l.get("streams"));
        let screen = streams.and_then(Value::list).unwrap_or_default().iter();
        if let Some(id) = screen
            .filter(|s| s.get("type") == Some(&int(110)))
            .find_map(|s| s.get("streamConnectionID")?.int())
        {
            self.id = id as u64;
        }
        let (code, answer) = self.wire.ask(method, path, body);
        println!("{method} {path} -> {code}");
        if let Some(answer) = plist::read(&answer) {
            self.connect(&answer);
        }
    }

    fn connect(&mut self, answer: &Value) {
        if answer.get("eventPort").is_some() {
            self.events = TcpStream::connect((HOME, port(answer, "eventPort"))).ok();
        }
        let streams = answer.get("streams").and_then(Value::list);
        let mut screen = streams.unwrap_or_default().iter();
        if let Some(screen) = screen.find(|s| s.get("type") == Some(&int(110))) {
            let to = (HOME, port(screen, "dataPort"));
            self.picture = Some(TcpStream::connect(to).unwrap());
            self.sealer = Some(Sealer::new(&video::key(&self.shared, self.id)));
        }
    }

    /// Whether it still wants more.
    fn packet(&mut self, head: &[u8], body: &[u8]) -> bool {
        let (Some(to), Some(sealer)) = (&mut self.picture, &mut self.sealer) else {
            return false;
        };
        let mut body = body.to_vec();
        if head[4] == 0 {
            let tag = sealer.seal(head, &mut body).unwrap();
            body.extend(tag);
        }
        to.write_all(&[head, &body].concat()).is_ok()
    }
}

fn play(b: &Bench, parts: &[Part]) {
    let (wire, shared) = b.trusted();
    let mut replay = Replay {
        wire,
        shared,
        sealer: None,
        id: 0,
        picture: None,
        events: None,
    };
    let mut goes_on = true;
    for (kind, head, body) in parts {
        if *kind == Kind::Request as u8 {
            replay.request(head, body);
        } else if goes_on {
            goes_on = replay.packet(head, body);
        }
    }
}

#[test]
fn a_recording_is_played_again() {
    let file = env::var_os("AIRPLAY_RECORDING");
    let recording = file
        .as_ref()
        .map_or_else(made_up, |file| fs::read(file).unwrap());
    let parts = read_recording(&recording);
    let packets = parts.iter().filter(|p| p.0 == Kind::Packet as u8);
    let pictures = packets.filter(|p| p.1[4] == 0).count();
    println!("{} parts, {pictures} of them pictures", parts.len());
    // the ending of a phone's session takes the picture with it: that comes after all of them
    let ends = |p: &Part| p.0 == Kind::Request as u8 && p.1.starts_with(b"TEARDOWN");
    let (last, parts): (Vec<Part>, Vec<Part>) = parts.into_iter().partition(ends);
    println!("{} times over", last.len());

    let b = bench("re-play", false);
    b.look.put("on", "log");
    b.shared.trace.look_now();
    play(&b, &parts);
    until("all shown", || b.screen.pictures().len() == pictures);
    println!("{}", fs::read_to_string(b.look.0.join("log")).unwrap());
    if let Some(file) = file {
        let shown = b.screen.pictures().into_iter().flat_map(|p| p.0);
        let file = std::path::Path::new(&file).with_extension("h264");
        fs::write(file, shown.collect::<Vec<u8>>()).unwrap();
    } else {
        assert_eq!((pictures, b.screen.sizes()), (10, vec![(498, 1080)]));
    }
}
