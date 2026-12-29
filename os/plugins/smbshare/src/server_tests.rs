//! How fast a recording ends the server. Its clients are real connections.

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::os::unix::fs::symlink;
use std::thread::sleep;
use std::time::{Duration, Instant};

use plugin_airdrop::may::{May, Sources};

use super::{Config, Event, Glance, Glances, Server};
use crate::ntlm;
use crate::testing::Folder;

const LOOK: Duration = Duration::from_millis(500);
/// Every look alone would notice it by then. Without a client there are ten looks between two whole ones.
const AS_FAST: Duration = Duration::from_millis(1500);

struct Bench {
    server: Server,
    all: Folder,
}

impl Bench {
    fn new(name: &str) -> Self {
        Self::with(name, Glance::at)
    }

    fn with(name: &str, glance: Glances) -> Self {
        let all = Folder::new(name);
        all.write("DCIM/100MEDIA/a.MP4", b"0123456789");
        fs::create_dir(all.path("proc")).unwrap();
        let config = Config {
            name: "Test".into(),
            host: "test".into(),
            address: Ipv4Addr::LOCALHOST,
            port: 0,
            card: Sources {
                folder: all.path("DCIM"),
                processes: all.path("proc"),
                root: None,
            },
            users: ntlm::tests::users(),
            changes: false,
            look: LOOK,
            group: None,
        };
        let server = Server::start_with(config, glance).unwrap();
        Bench { server, all }
    }

    fn connect(&self) -> TcpStream {
        let stream = TcpStream::connect(self.server.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        stream
    }

    /// Another program has a new recording open.
    fn records(&self) {
        let fd = self.all.path("proc/200/fd");
        fs::create_dir_all(&fd).unwrap();
        // without its flags it counts as written
        symlink(self.all.path("DCIM/100MEDIA/a.MP4"), fd.join("7")).unwrap();
    }

    /// How long until it ended because of the recording.
    fn pauses(&self) -> Duration {
        let begun = Instant::now();
        loop {
            let left = Duration::from_secs(20).saturating_sub(begun.elapsed());
            match self.server.events.recv_timeout(left).expect("a pause") {
                Event::Over(May::Not(why)) if why.contains("recording") => return begun.elapsed(),
                Event::Over(other) => panic!("{other:?}"),
                _ => {}
            }
        }
    }
}

/// The first word of a client.
fn hello(stream: &mut TcpStream) {
    let body = [&[36, 0, 1, 0, 1, 0, 0, 0][..], &[0; 28], &[0x11, 0x03]].concat();
    let head = [&b"\xfeSMB\x40\0\x01\0"[..], &[0; 56]].concat();
    let long = u32::try_from(head.len() + body.len()).unwrap();
    let message = [&long.to_be_bytes()[..], &head, &body].concat();
    stream.write_all(&message).unwrap();
}

fn hears_something(stream: &mut TcpStream) -> bool {
    // an error: it was cut off
    matches!(stream.read(&mut [0; 64]), Ok(1..))
}

#[test]
fn a_recording_pauses_it_as_fast_with_a_client() {
    let b = Bench::new("fast-client");
    let mut client = b.connect();
    hello(&mut client);
    assert!(hears_something(&mut client));
    sleep(2 * LOOK);
    b.records();
    let took = b.pauses();
    assert!(took < AS_FAST, "{took:?}");
}

#[test]
fn a_recording_pauses_it_as_fast_with_nobody() {
    let b = Bench::new("fast-nobody");
    sleep(2 * LOOK);
    b.records();
    b.all.write("DCIM/100MEDIA/b.MP4", b"x");
    let took = b.pauses();
    assert!(took < AS_FAST, "{took:?}");
}

/// A card that does not show that something is written: nobody has looked yet, and still the first word is not answered.
#[test]
fn who_comes_during_a_recording_gets_nothing() {
    let b = Bench::with("late-client", |_| None);
    sleep(LOOK * 5 / 2);
    b.records();
    sleep(LOOK * 5 / 2);
    let noticed = |e| matches!(e, Event::Over(_));
    assert!(!b.server.events.try_iter().any(noticed), "it rests");
    let mut client = b.connect();
    hello(&mut client);
    assert!(!hears_something(&mut client));
    let took = b.pauses();
    assert!(took < LOOK, "{took:?}");
}
