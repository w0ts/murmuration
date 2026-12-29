//! The goggles' picture on a TV, all on this computer. The TV is our own receiver, which others' programs were tried with, or
//! a made-up Apple TV.

use std::io::Write;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, UdpSocket};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::cast::{Cast, Event, Job, To, BY_OTHERS};
use super::find::{Finder, Tv, AIRPLAY};
use super::near::Near;
use super::own::Own;
use super::testing::{AppleTv, Moods, Video, CLOCK, NEW_CLOCK};
use crate::codes::Codes;
use crate::keyring::Keyring;
use crate::mdns;
use crate::plist::text;
use crate::server::Server;
use crate::session::{Ports, Shared};
use crate::testing::{no_aircraft, nowhere, Folder, Screen};
use crate::trace::Trace;
use tg_screen::Guard;

const HOME: Ipv4Addr = Ipv4Addr::LOCALHOST;
const SOON: Duration = Duration::from_secs(20);
/// Of an Apple TV 4K.
const APPLE: u64 = 0x3c17_7fde_4a7f_dfd5;

fn ring(folder: &Folder, name: &str) -> Arc<Keyring> {
    Arc::new(Keyring::open(&folder.0.join(name)).unwrap())
}

/// Our receiver as a TV.
struct OurTv {
    screen: Screen,
    codes: Arc<Codes>,
    ring: Arc<Keyring>,
    server: Server,
    _events: Receiver<crate::session::Event>,
}

fn our_tv(folder: &Folder, asks: bool) -> OurTv {
    no_aircraft(folder);
    let (screen, codes) = (Screen::default(), Arc::new(Codes::new(asks)));
    let (tell, events) = mpsc::channel();
    let ring = ring(folder, "tv");
    let shared = Arc::new(Shared {
        ring: ring.clone(),
        codes: codes.clone(),
        display: Arc::new(screen.clone()),
        guard: Guard::new(&folder.0),
        address: HOME,
        name: "Attic".into(),
        host: "attic".into(),
        ports: Ports::default(),
        busy: false.into(),
        trace: Trace::new(&folder.0),
        tell,
    });
    let server = Server::start(shared, nowhere()).unwrap();
    OurTv {
        screen,
        codes,
        ring,
        server,
        _events: events,
    }
}

fn tv(port: u16, features: u64) -> Tv {
    Tv {
        id: "AA:01".into(),
        name: "TV".into(),
        address: SocketAddrV4::new(HOME, port),
        features,
    }
}

fn cast(tv: Tv, ring: &Arc<Keyring>, silent: bool) -> (Cast, Receiver<Event>) {
    cast_to(To::ItsWay, tv, ring, silent)
}

fn cast_to(to: To, tv: Tv, ring: &Arc<Keyring>, silent: bool) -> (Cast, Receiver<Event>) {
    let (tell, events) = mpsc::channel();
    let job = Job {
        tv,
        name: "Attic".into(),
        ring: ring.clone(),
        media: Arc::new(Video { silent }),
        to,
        tell,
        trace: Trace::new(std::path::Path::new("/nowhere")),
    };
    (Cast::start(job).unwrap(), events)
}

fn until(what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + SOON;
    while !done() {
        assert!(Instant::now() < end, "not {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn waits_for_code(events: &Receiver<Event>) {
    loop {
        match events.recv_timeout(SOON).unwrap() {
            Event::Code(true) => return,
            Event::Over(why) => panic!("over: {why:?}"),
            _ => {}
        }
    }
}

/// `Err`: why it ended.
fn shows(events: &Receiver<Event>) -> Result<(u32, u32), String> {
    loop {
        match events.recv_timeout(SOON).unwrap() {
            Event::Showing(size) => return Ok((size.width, size.height)),
            Event::Over(why) => return Err(why.map(|why| why.to_string()).unwrap_or_default()),
            _ => {}
        }
    }
}

fn over(events: &Receiver<Event>) -> Option<String> {
    loop {
        if let Event::Over(why) = events.recv_timeout(SOON).unwrap() {
            return why.map(|why| why.to_string());
        }
    }
}

/// As the Mac's program sends its screen.
fn from_mac(to: To, goggles: &OurTv, ring: &Arc<Keyring>) -> (Cast, Receiver<Event>) {
    let tv = tv(goggles.server.port, crate::info::features(true));
    cast_to(to, tv, ring, false)
}

#[test]
fn a_mac_shows_nothing_to_goggles_that_ask_for_no_code() {
    let folder = Folder::new("mac-open");
    let (open, mac) = (our_tv(&folder, false), ring(&folder, "mac"));
    for to in [To::TheKnown, To::OneMore] {
        let (_cast, events) = from_mac(to, &open, &mac);
        assert!(shows(&events).unwrap_err().contains("without pairing code"));
    }
    assert!(open.screen.pictures().is_empty() && mac.count() == 0);
}

#[test]
fn a_mac_shows_its_screen_only_to_the_goggles_whose_key_it_has() {
    let (folder, other) = (Folder::new("mac-known"), Folder::new("mac-other"));
    let (goggles, mac) = (our_tv(&folder, true), ring(&folder, "mac"));
    let (one, events) = from_mac(To::TheKnown, &goggles, &mac);
    waits_for_code(&events);
    one.code(&goggles.codes.shown().unwrap());
    assert!(shows(&events).is_ok());
    drop(one);

    // the same name and number, but another key, with and without a code
    for asks in [true, false] {
        let stranger = our_tv(&other, asks);
        let (_cast, events) = from_mac(To::TheKnown, &stranger, &mac);
        assert!(shows(&events)
            .unwrap_err()
            .contains("Not paired with this Mac"));
        assert!(stranger.codes.shown().is_none() && stranger.screen.pictures().is_empty());
    }
    assert_eq!(mac.count(), 1);

    // its own ones may forget the Mac: they have proven who they are, and ask again
    goggles.ring.forget_all().unwrap();
    let (again, events) = from_mac(To::TheKnown, &goggles, &mac);
    waits_for_code(&events);
    again.code(&goggles.codes.shown().unwrap());
    assert!(shows(&events).is_ok());
}

#[test]
fn a_wrong_code_shows_nothing_and_more_goggles_need_theirs() {
    let (folder, other) = (Folder::new("mac-wrong"), Folder::new("mac-more"));
    let (goggles, mac) = (our_tv(&folder, true), ring(&folder, "mac"));
    let (one, events) = from_mac(To::TheKnown, &goggles, &mac);
    waits_for_code(&events);
    let shown = goggles.codes.shown().unwrap();
    one.code(if shown == "0000" { "0001" } else { "0000" });
    assert!(shows(&events).unwrap_err().contains("Wrong code"));
    assert!(goggles.screen.pictures().is_empty() && mac.count() == 0);

    mac.remember(b"others", [7; 32]).unwrap();
    let more = our_tv(&other, true);
    let (two, events) = from_mac(To::OneMore, &more, &mac);
    waits_for_code(&events);
    two.code(&more.codes.shown().unwrap());
    assert!(shows(&events).is_ok() && mac.count() == 2);
}

#[test]
fn a_tv_shows_the_code_once_and_then_the_picture() {
    let folder = Folder::new("tv-code");
    let (theirs, ours) = (our_tv(&folder, true), ring(&folder, "ours"));
    let to = || tv(theirs.server.port, crate::info::features(true));
    let (one, events) = cast(to(), &ours, false);
    waits_for_code(&events);
    one.code(&theirs.codes.shown().unwrap());
    assert_eq!(shows(&events), Ok((1920, 1080)));
    until("many pictures", || theirs.screen.pictures().len() > 50);
    let pictures = theirs.screen.pictures();
    assert!(pictures[0].1 && pictures[0].0.ends_with(&[0, 0, 0, 1, 0x65, 1, 2]));
    assert_eq!(pictures[1], (vec![0, 0, 0, 1, 0x61, 3], false));
    let begun = Instant::now();
    drop(one);
    assert!(begun.elapsed() < Duration::from_secs(3));
    until("dark", || theirs.screen.open() == 0);
    assert_eq!((ours.count(), theirs.ring.count()), (1, 1));

    // and without a code from now on
    let (_two, events) = cast(to(), &ours, false);
    assert_eq!(shows(&events), Ok((1920, 1080)));
    assert_eq!(theirs.codes.shown(), None);
}

#[test]
fn a_wrong_code_ends_it_and_a_tv_that_forgot_us_asks_again() {
    let folder = Folder::new("tv-wrong");
    let (theirs, ours) = (our_tv(&folder, true), ring(&folder, "ours"));
    let to = || tv(theirs.server.port, crate::info::features(true));
    let (one, events) = cast(to(), &ours, false);
    waits_for_code(&events);
    one.code("nope");
    assert!(over(&events).unwrap().contains("Wrong code"));
    assert_eq!(ours.count(), 0);
    // the TV has a key of ours, but another one
    theirs.ring.remember(ours.id.as_bytes(), [1; 32]).unwrap();
    let (id, key) = (theirs.ring.id.as_bytes(), theirs.ring.public());
    ours.remember(id, key).unwrap();
    until("ready for a new code", || {
        theirs.codes.begin().unwrap().is_some()
    });
    let (two, events) = cast(to(), &ours, false);
    waits_for_code(&events);
    two.code(&theirs.codes.shown().unwrap());
    assert!(shows(&events).is_ok());
}

/// Somebody else in the network may call himself like it.
#[test]
fn one_with_the_name_of_a_paired_tv_gets_no_picture_without_a_code() {
    let folder = Folder::new("tv-name");
    let (theirs, ours) = (our_tv(&folder, false), ring(&folder, "ours"));
    ours.remember_as(b"another", [2; 32], &["CC:03", "TV"])
        .unwrap();
    let to = tv(theirs.server.port, crate::info::features(false));
    let (one, events) = cast(to, &ours, false);
    waits_for_code(&events);
    drop(one);
    assert!(theirs.screen.pictures().is_empty());
    // and one that shows no code at all
    let moods = Moods {
        shows_no_code: true,
        ..Moods::default()
    };
    let theirs = AppleTv::start(ring(&folder, "tv-2"), moods);
    let (_two, events) = cast(tv(theirs.address.port(), APPLE), &ours, false);
    assert!(over(&events).unwrap().contains("Identity check failed"));
}

/// A byte now and then.
#[test]
fn one_that_only_trickles_holds_nobody() {
    let folder = Folder::new("tv-trickles");
    let slow = TcpListener::bind((HOME, 0)).unwrap();
    let port = slow.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in slow.incoming() {
            let mut stream = stream.unwrap();
            std::thread::spawn(move || {
                while stream.write_all(b"R").is_ok() {
                    std::thread::sleep(Duration::from_millis(100));
                }
            });
        }
    });
    let ours = ring(&folder, "ours");
    let (one, _events) = cast(tv(port, APPLE), &ours, false);
    std::thread::sleep(Duration::from_millis(500));
    let begun = Instant::now();
    drop(one);
    assert!(begun.elapsed() < Duration::from_secs(1));
    let (_two, events) = cast(tv(port, APPLE), &ours, false);
    assert!(over(&events).unwrap().contains("No response"));
}

#[test]
fn a_tv_that_lets_everybody_in_needs_no_code() {
    for maker in [0, BY_OTHERS] {
        let folder = Folder::new(&format!("tv-open-{}", maker & 1 << 26));
        let theirs = our_tv(&folder, false);
        let to = tv(theirs.server.port, crate::info::features(false) | maker);
        let (_cast, events) = cast(to, &ring(&folder, "ours"), false);
        assert!(shows(&events).is_ok());
    }
}

#[test]
fn the_tv_ends_it() {
    let folder = Folder::new("tv-ends");
    let theirs = our_tv(&folder, false);
    let to = tv(theirs.server.port, crate::info::features(false));
    let (_cast, events) = cast(to, &ring(&folder, "ours"), false);
    assert!(shows(&events).is_ok());
    theirs.screen.back();
    assert_eq!(over(&events).unwrap(), "Disconnected by device");
}

#[test]
fn an_apple_tv_gets_each_picture_in_its_own_time() {
    let folder = Folder::new("tv-apple");
    let theirs = AppleTv::start(ring(&folder, "tv"), Moods::default());
    let to = tv(theirs.address.port(), APPLE);
    let (one, events) = cast(to, &ring(&folder, "ours"), false);
    assert_eq!(shows(&events), Ok((1920, 1080)));
    let next = || theirs.packets.recv_timeout(SOON).unwrap();
    let (config, record) = next();
    assert_eq!((config[4], config[6], record[0]), (1, 0x16, 1));
    let (mut last, mut names) = (0, vec![]);
    while !names.contains(&NEW_CLOCK) {
        let (head, body) = next();
        let time = u64::from_le_bytes(head[8..16].try_into().unwrap());
        assert!(time > last && body.starts_with(&[0, 0, 0]));
        // it has been on for a day
        assert!((86_400..86_420).contains(&(time >> 32)));
        last = time;
        names.push(i64::from_le_bytes(head[40..48].try_into().unwrap()));
    }
    assert!(names.iter().all(|n| [CLOCK, NEW_CLOCK].contains(n)));
    drop(one);
    let asked: Vec<_> = theirs.asked.try_iter().collect();
    let methods = asked.iter().filter_map(|(a, _)| a.split(' ').next());
    let methods: Vec<&str> = methods.collect();
    let session = methods.iter().position(|m| *m == "SETUP").unwrap();
    let expected = ["SETUP", "SETUP", "RECORD", "POST"];
    assert_eq!(methods[session..session + 4], expected);
    assert_eq!(methods.last(), Some(&"TEARDOWN"));
}

#[test]
fn one_that_hides_its_time_gets_ours() {
    let folder = Folder::new("tv-hides");
    let moods = Moods {
        hides_clock: true,
        ..Moods::default()
    };
    let theirs = AppleTv::start(ring(&folder, "tv"), moods);
    let to = tv(theirs.address.port(), APPLE);
    let (_cast, events) = cast(to, &ring(&folder, "ours"), false);
    assert!(shows(&events).is_ok());
    let wishes = theirs.asked.try_iter().filter_map(|(_, wish)| wish);
    let times = wishes.filter_map(|w| w.get("timingProtocol").cloned());
    assert_eq!(times.collect::<Vec<_>>(), [text("PTP"), text("NTP")]);
}

#[test]
fn what_goes_wrong_is_told() {
    let folder = Folder::new("tv-told");
    let ours = ring(&folder, "ours");
    for (code, why) in [(403, "Access denied"), (401, "password"), (500, "(500)")] {
        let moods = Moods {
            refuses: Some(code),
            ..Moods::default()
        };
        let theirs = AppleTv::start(ring(&folder, "tv"), moods);
        let (_cast, events) = cast(tv(theirs.address.port(), APPLE), &ours, false);
        let told = shows(&events).unwrap_err();
        assert!(told.contains(why), "{told}");
    }
    let nobody = TcpListener::bind((HOME, 0)).unwrap().local_addr().unwrap();
    let (_cast, events) = cast(tv(nobody.port(), APPLE), &ours, false);
    assert!(shows(&events).unwrap_err().contains("AirPlay is off"));
    let theirs = AppleTv::start(ring(&folder, "tv"), Moods::default());
    let (_cast, events) = cast(tv(theirs.address.port(), APPLE), &ours, true);
    assert!(shows(&events).unwrap_err().contains("No video"));
}

#[test]
fn it_can_be_ended_while_it_waits() {
    let folder = Folder::new("tv-waits");
    let theirs = our_tv(&folder, true);
    let to = tv(theirs.server.port, crate::info::features(true));
    let (one, events) = cast(to, &ring(&folder, "ours"), false);
    waits_for_code(&events);
    let begun = Instant::now();
    drop(one);
    assert!(begun.elapsed() < Duration::from_secs(1));
    assert_eq!(over(&events), None);
    // one that says nothing at all
    let silent = TcpListener::bind((HOME, 0)).unwrap();
    let to = tv(silent.local_addr().unwrap().port(), APPLE);
    let (one, _events) = cast(to, &ring(&folder, "ours"), false);
    let _open = silent.accept().unwrap();
    let begun = Instant::now();
    drop(one);
    assert!(begun.elapsed() < Duration::from_secs(1));
}

fn near(known: Vec<SocketAddrV4>) -> Near {
    Near {
        known: Arc::new(move || known.clone()),
        is_watched: Arc::new(|| false),
        shown: "/nowhere/shown".into(),
    }
}

#[test]
fn it_finds_a_tv_in_the_network() {
    let group = nowhere();
    let finder = Finder::start(
        AIRPLAY,
        HOME,
        group,
        Own {
            kept: "/nowhere".into(),
            has: Arc::new(|_| false),
            near: near(vec![]),
        },
    )
    .unwrap();
    let service = mdns::Service {
        name: "Living Room".into(),
        kind: "_airplay._tcp",
        host: "living".into(),
        address: HOME,
        port: 7000,
        text: vec!["deviceid=AA:01".into(), "features=0x80,0x4000".into()],
    };
    let tv = UdpSocket::bind((HOME, 0)).unwrap();
    until("found", || {
        tv.send_to(&service.announcement(true), group).unwrap();
        finder.tvs().iter().any(|t| t.name == "Living Room")
    });
}

/// Nothing that goes to all arrives at it.
#[test]
fn it_finds_one_that_hears_only_what_goes_to_it() {
    let mac = UdpSocket::bind((HOME, 0)).unwrap();
    let SocketAddr::V4(there) = mac.local_addr().unwrap() else {
        panic!("not an address of version 4");
    };
    let own = Own {
        kept: "/nowhere".into(),
        has: Arc::new(|_| false),
        near: near(vec![there]),
    };
    let finder = Finder::start(AIRPLAY, HOME, nowhere(), own).unwrap();
    let service = mdns::Service {
        name: "Mac".into(),
        kind: "_airplay._tcp",
        host: "mac".into(),
        address: HOME,
        port: 7000,
        text: vec!["deviceid=AA:02".into(), "features=0x80,0x4000".into()],
    };
    let mut question = [0; 1500];
    mac.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (_, from) = mac.recv_from(&mut question).unwrap();
    mac.send_to(&service.announcement(true), from).unwrap();
    until("found", || finder.tvs().iter().any(|t| t.name == "Mac"));
}

#[test]
fn two_with_the_same_name_are_told_apart() {
    let (one, mut other) = (tv(7000, APPLE), tv(7000, APPLE));
    assert_eq!(super::label(&one, std::slice::from_ref(&one)), one.name);
    other.address = "192.168.1.9:7000".parse().unwrap();
    let all = [one.clone(), other.clone()];
    assert_eq!(
        super::label(&other, &all),
        format!("{} (192.168.1.9)", other.name)
    );
}
