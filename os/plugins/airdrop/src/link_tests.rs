//! The whole view: with the login, by the link, and for everybody.

use plugin_share::rules::Mode;
use plugin_share::source::Source;

use super::*;
use crate::serve::{VIEWERS, WATCHERS};
use crate::testing::{both, slow, word};

const SETS: &[u8] = b"\0\0\0\x01\x67\x64\0\x34\0\0\0\x01\x68\xee\0\0\0\x01\x65";
pub const OURS: &str = "X-Goggles: 1\r\n";

pub fn bench(mode: Mode) -> (Bench, Arc<Studio>) {
    bench_with(mode, |_| {})
}

fn bench_with(mode: Mode, change: impl FnOnce(&mut Config)) -> (Bench, Arc<Studio>) {
    let studio = Arc::new(Studio::default());
    let all = Folder::new("link");
    quiet(&all);
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.share = all.shares(all.path(""), studio.clone());
    config.card.root = Some(all.path(""));
    all.set(mode, 1);
    change(&mut config);
    let server = started(config).unwrap();
    (Bench { server, all }, studio)
}

/// The drone's video is open to everybody, and comes.
fn open_feed(change: impl FnOnce(&mut Config)) -> (Bench, Source) {
    let (b, _studio) = bench_with(Mode::Password, change);
    let source = b.all.feeds();
    source.ready();
    b.all.set_all(both(Mode::Password, Mode::Open));
    // it is asked now and then
    std::thread::sleep(6 * LOOK);
    (b, source)
}

/// Once somebody watches it.
fn send(source: &Source, frame: &Frame) {
    let begun = Instant::now();
    while !source.is_watched() {
        assert!(begun.elapsed() < SOON);
        std::thread::sleep(Duration::from_millis(5));
    }
    let (sets, data) = frame.parts();
    source.picture(sets, data);
}

pub fn by_link(link: u32) -> String {
    format!("/live/{}.mp4", word(link))
}

pub fn key(name: &str) -> Frame {
    Frame::whole(&[SETS, name.as_bytes()].concat())
}

pub fn status(b: &Bench, line: &str, headers: &str) -> String {
    b.as_guest(line, headers).status().into()
}

/// The stream behind its headers.
pub fn open(b: &Bench, path: &str, headers: &str) -> TcpStream {
    let (stream, head) = begin(b, path, headers);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    stream
}

pub fn begin(b: &Bench, path: &str, headers: &str) -> (TcpStream, String) {
    let mut stream = b.begin(&format!("GET {path}"), headers);
    let head = head_of(&mut stream);
    (stream, head)
}

fn head_of(stream: &mut impl Read) -> String {
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    String::from_utf8(head).unwrap()
}

/// The same as `adb` brings it.
pub fn cable(b: &Bench, path: &str, headers: &str) -> UnixStream {
    let mut stream = UnixStream::connect(b.all.path("usb.sock")).unwrap();
    stream.set_read_timeout(Some(SOON)).unwrap();
    let head = format!("GET {path} HTTP/1.1\r\nHost: {BY_ADB}\r\n{headers}\r\n");
    stream.write_all(head.as_bytes()).unwrap();
    let head = head_of(&mut stream);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    stream
}

/// Reads on until this is in it.
pub fn gets(stream: &mut impl Read, wanted: &str) -> Vec<u8> {
    let (mut all, begun) = (vec![], Instant::now());
    let (mut some, mut from) = ([0; 65536], 0);
    // only what is new, or this computer is busy with it
    while !all[from..]
        .windows(wanted.len())
        .any(|w| w == wanted.as_bytes())
    {
        from = all.len().saturating_sub(wanted.len());
        let n = stream.read(&mut some).unwrap();
        // there are signs of life in between
        assert!(n > 0, "over before {wanted}, after {:?}", begun.elapsed());
        assert!(begun.elapsed() < SOON, "no {wanted}");
        all.extend_from_slice(&some[..n]);
    }
    all
}

/// Until it is over; what still came.
pub fn over(mut stream: TcpStream) -> Vec<u8> {
    let begun = Instant::now();
    let mut left = vec![];
    // it may break off
    let _ = stream.read_to_end(&mut left);
    assert!(begun.elapsed() < Duration::from_secs(5));
    left
}

/// Once the goggles are as they have to be for it.
pub fn soon(b: &Bench, path: &str, headers: &str) -> TcpStream {
    let begun = Instant::now();
    loop {
        let (stream, head) = begin(b, path, headers);
        if head.starts_with("HTTP/1.1 200") {
            return stream;
        }
        assert!(begun.elapsed() < SOON, "{head}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_player_gets_the_view_with_the_login_also_by_the_link() {
    let (b, studio) = bench(Mode::Password);
    let mut all = [
        open(&b, &by_link(1), &format!("{LOGIN}Range: bytes=0-\r\n")),
        open(&b, "/live.mp4", LOGIN),
    ];
    studio.send(&key("one"));
    studio.send(&Frame::next(b"\0\0\0\x01\x41two"));
    for stream in &mut all {
        let got = gets(stream, "two");
        assert_eq!(&got[4..12], b"ftypiso5");
        assert!(got.windows(3).any(|w| w == b"one"));
    }
    // it asks its user for it
    for path in ["/live.mp4".into(), by_link(1)] {
        let got = b.as_guest(&format!("GET {path}"), "");
        assert!(got.status() == "401" && got.0.contains("WWW-Authenticate: Basic"));
    }
    let head = b.as_guest(&format!("HEAD {}", by_link(1)), LOGIN);
    assert!(head.has("Content-Type: video/mp4") && head.1.is_empty());
    // it opens nothing else
    for path in ["/", "/screen/film", "/live/link", "/settings"] {
        assert_eq!(status(&b, &format!("GET {path}"), OURS), "401", "{path}");
    }
    let foreign = format!("GET {} HTTP/1.1\r\nHost: evil.example\r\n\r\n", by_link(1));
    assert_eq!(rest(b.send(&foreign)).status(), "403");
}

#[test]
fn a_wrong_link_has_to_wait_and_is_in_no_log() {
    let (b, _studio) = bench(Mode::Password);
    for path in [by_link(2), "/live/.mp4".into(), "/live/x%0a.mp4".into()] {
        assert_eq!(status(&b, &format!("GET {path}"), ""), "403", "{path}");
    }
    // also with the right one
    let waits = b.as_guest(&format!("GET {}", by_link(1)), "");
    assert!(waits.status() == "429" && waits.has("Retry-After: 2"));
    while let Ok(event) = b.server.events.try_recv() {
        assert!(!format!("{event:?}").contains("abcdefghjk"), "{event:?}");
    }
}

#[test]
fn a_new_link_and_every_setting_count_for_who_watches() {
    let (b, studio) = bench(Mode::Password);
    let mut old = open(&b, &by_link(1), LOGIN);
    let mut known = open(&b, "/live.mp4", LOGIN);
    studio.send(&key("one"));
    b.all.set(Mode::Password, 2);
    assert_eq!(status(&b, &format!("GET {}", by_link(1)), LOGIN), "403");
    let new = open(&b, &by_link(2), LOGIN);
    // it has the login
    gets(&mut old, "one");
    gets(&mut known, "one");
    b.all.set(Mode::Open, 2);
    assert_eq!(status(&b, "GET /live.mp4", ""), "401", "never open");
    b.all.set(Mode::Password, 2);
    studio.send(&key("six"));
    gets(&mut known, "six");
    b.all.set(Mode::Off, 2);
    over(new);
    over(known);
    for (path, login) in [
        ("/live.mp4", LOGIN),
        ("/screen/live", LOGIN),
        ("/screen/film", LOGIN),
    ] {
        let got = b.as_guest(&format!("GET {path}"), &format!("{login}{OURS}"));
        assert_eq!(
            (got.status(), got.body().trim()),
            ("503", "Goggles view is off"),
            "{path}"
        );
    }
    over(old);
    let old = b.as_guest(&format!("GET {}", by_link(2)), "");
    assert_eq!(old.status(), "403", "it says no more than to a wrong one");
}

#[test]
fn open_is_the_drone_view_and_nothing_else() {
    let (b, source) = open_feed(|_| {});
    let page = b.as_guest("GET /", "");
    assert_eq!(page.status(), "200");
    assert!(page.body().contains("href=\"/login\""));
    assert_eq!(status(&b, "GET /film.js", ""), "200");
    let mut page = open(&b, "/watch/drone-view/film", OURS);
    send(&source, &key("one"));
    gets(&mut page, "one");
    for path in [
        "/screen",
        "/live.mp4",
        "/watch/goggles-view",
        "/watch/goggles-view/film",
        "/screen/film",
        "/screen/live",
        "/screen.js",
        "/settings",
        "/logs",
        "/f/big.MP4",
        "/live/link",
        "/home.js",
        "/about",
        "/login",
    ] {
        assert_eq!(status(&b, &format!("GET {path}"), OURS), "401", "{path}");
    }
    assert_eq!(
        status(&b, "GET /watch/drone-view/film", ""),
        "401",
        "another site's page"
    );
    assert_eq!(status(&b, "GET /video/live", OURS), "401");
    b.all.set_all(both(Mode::Password, Mode::Password));
    over(page);
    assert_eq!(status(&b, "GET /", ""), "401");
}

const SECRET: &str = "data/tinkerglass/run/home/secret";

/// The page opens and closes a few times. Who is in and who is on the cable goes on as if nothing were, and nobody else sees the view.
#[test]
fn login_data_is_only_for_who_is_in_and_the_cable() {
    let (b, studio) = bench(Mode::Open);
    let ours = format!("{LOGIN}{OURS}");
    let mut known = [
        open(&b, "/screen/film", &ours),
        open(&b, "/watch/goggles-view/film", &ours),
        open(&b, "/live.mp4", LOGIN),
        open(&b, &by_link(1), LOGIN),
    ];
    let mut cable = [
        cable(&b, "/screen/film", OURS),
        cable(&b, "/live.mp4", ""),
        cable(&b, &by_link(1), ""),
    ];
    studio.send(&key("begin"));
    for _ in 0..3 {
        // Home says so before it draws it: the first picture with it may come at once
        b.all.write(SECRET, b"");
        studio.send(&Frame::next(b"\0\0\x01\x41password"));
        known.iter_mut().for_each(|s| drop(gets(s, "password")));
        cable.iter_mut().for_each(|s| drop(gets(s, "password")));
        for path in ["/watch/goggles-view/film", "/live.mp4", &by_link(1)] {
            assert_eq!(status(&b, &format!("GET {path}"), OURS), "401", "{path}");
        }
        fs::remove_file(b.all.path(SECRET)).unwrap();
        studio.send(&key("after"));
        known.iter_mut().for_each(|s| drop(gets(s, "after")));
        cable.iter_mut().for_each(|s| drop(gets(s, "after")));
    }
}

#[test]
fn a_receiver_a_drone_or_the_end_of_the_service_ends_it() {
    let (b, _studio) = bench(Mode::Password);
    let dji = "data/tinkerglass/run/radio/dji";
    let quiet = fs::read(b.all.path(dji)).unwrap();
    let player = open(&b, "/live.mp4", LOGIN);
    b.all.write(
        dji,
        b"boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nlosses=1\n",
    );
    over(player);
    assert_eq!(b.get("/live.mp4").body(), "DJI drone connected");
    b.all.write(dji, &quiet);
    let player = soon(&b, "/live.mp4", LOGIN);
    let radio = "data/tinkerglass/run/fpvos/radio";
    b.all.write(radio, b"this-start\n");
    over(player);
    assert_eq!(b.get("/live.mp4").status(), "503");
    // who has the login still gets the small pictures, as before
    assert_eq!(
        status(&b, "HEAD /screen/film", &format!("{LOGIN}{OURS}")),
        "200"
    );
    fs::remove_file(b.all.path(radio)).unwrap();
    let player = soon(&b, "/live.mp4", LOGIN);
    b.all.stops_sharing();
    over(player);
    assert_eq!(b.get("/live.mp4").status(), "503");
    assert_eq!(status(&b, "GET /", ""), "401", "nothing is open without it");
}

#[test]
fn ten_watch_and_a_stuck_one_holds_up_nobody() {
    let (b, source) = open_feed(|_| {});
    let stuck = open(&b, "/feed.mp4", "");
    let mut others: Vec<_> = (1..VIEWERS).map(|_| open(&b, "/feed.mp4", "")).collect();
    assert_eq!(status(&b, "GET /feed.mp4", ""), "503");
    for n in 0..100 {
        let name = format!("<{n}>");
        let data = [&b"\0\0\x01\x41"[..], &[1; 60_000], name.as_bytes()].concat();
        let frame = if n % 20 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        };
        send(&source, &frame);
        let begun = Instant::now();
        others.iter_mut().for_each(|s| drop(gets(s, &name)));
        assert!(begun.elapsed() < Duration::from_secs(1), "{n}");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(stuck);
    // who has the login takes the place of somebody who has not
    let _new = open(&b, "/feed.mp4", "");
    let _known = open(&b, "/feed.mp4", LOGIN);
    // and a player is not pushed out by who only connects
    let _strangers: Vec<_> = (0..2 * PLACES).map(|_| b.connect()).collect();
    send(&source, &key("last"));
    let mut still = others.iter_mut().map(|s| {
        let mut some = [0; 4096];
        matches!(s.read(&mut some), Ok(1..))
    });
    assert!(still.by_ref().filter(|is| *is).count() >= VIEWERS - 2);
}

#[test]
fn small_pictures_are_for_a_few() {
    let (b, _studio) = bench(Mode::Password);
    let headers = format!("{LOGIN}{OURS}");
    let _all: Vec<_> = (0..WATCHERS)
        .map(|_| open(&b, "/screen/live", &headers))
        .collect();
    assert_eq!(status(&b, "GET /screen/live", &headers), "503");
    let _film = open(&b, "/screen/film", &headers);
}

#[test]
fn the_link_as_text_only_with_the_login() {
    let (b, _studio) = bench(Mode::Password);
    let link = format!("http://attic.local{}", by_link(1));
    assert_eq!(b.ask("GET /live/link", OURS).body(), link);
    assert_eq!(
        b.ask("GET /live/link", "").status(),
        "404",
        "another site's page"
    );
    let free = trusting("link-free", |_| {});
    assert_eq!(status(&free, "GET /live/link", OURS), "404");
    assert_eq!(
        over_cable(&free, "GET /live/link", BY_ADB, OURS).status(),
        "200"
    );
}

/// Two pictures' times in the file, in ms.
fn times(all: &[u8]) -> Vec<u64> {
    let at = |i: &usize| all[*i..].starts_with(b"tfdt");
    let found = (0..all.len()).filter(at);
    let time = |i: usize| u64::from_be_bytes(all[i + 8..i + 16].try_into().unwrap());
    found.map(time).collect()
}

#[test]
fn after_a_stall_the_time_goes_on() {
    let (b, studio) = bench(Mode::Password);
    let mut player = open(&b, "/live.mp4", LOGIN);
    studio.send(&key("one"));
    studio.send(&Frame::next(b"\0\0\0\x01\x41two"));
    let mut all = gets(&mut player, "two");
    // longer than a video without a new picture counts as one
    std::thread::sleep(Duration::from_millis(900));
    studio.send(&Frame::next(b"\0\0\0\x01\x41six"));
    all.extend(gets(&mut player, "six"));
    let all_times = times(&all);
    assert_eq!(all_times.len(), 3, "none comes twice: {all_times:?}");
    assert!(all_times.is_sorted() && (900..5000).contains(&all_times[2]));
}

/// What a check asks answers late each time: the file of DJI's link, for the sharing service and the web page, and the Wi-Fi's program
/// not at all: a look takes about 400 ms. And the card is asked for again and again.
#[test]
fn slow_checks_make_no_gap_for_three_viewers() {
    let (studio, all, other) = (
        Arc::new(Studio::default()),
        Folder::new("slow"),
        Folder::new("slow-share"),
    );
    quiet(&all);
    quiet(&other);
    all.write("DCIM/a.MP4", b"0123456789");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.share = all.shares(other.path(""), studio.clone());
    config.card.root = Some(all.path(""));
    config.trusted = Some(Trusted {
        socket: wifi(&all),
        network: Some(1),
    });
    config.idle = SOON;
    let b = Bench {
        server: started(config).unwrap(),
        all,
    };
    let headers = format!("{LOGIN}{OURS}");
    let mut viewers = [
        open(&b, "/live.mp4", LOGIN),
        open(&b, "/screen/film", &headers),
        open(&b, &by_link(1), LOGIN),
    ];
    let dji = "data/tinkerglass/run/radio/dji";
    let late = [&b.all, &other].map(|f| slow(f.path(dji), Duration::from_millis(40)));
    let line = format!("HEAD /f/a.MP4 HTTP/1.1\r\nHost: {}\r\n{LOGIN}\r\n", b.at());
    let address = b.at();
    let asks = std::thread::spawn(move || {
        let begun = Instant::now();
        let mut n = 0;
        while begun.elapsed() < Duration::from_secs(3) {
            let mut stream = TcpStream::connect(address).unwrap();
            stream.set_read_timeout(Some(SOON)).unwrap();
            stream.write_all(line.as_bytes()).unwrap();
            assert_eq!(rest(stream).status(), "200");
            n += 1;
        }
        n
    });
    let mut longest = Duration::ZERO;
    let mut n = 0;
    while !asks.is_finished() {
        let name = format!("<{n}>");
        let data = [&b"\0\0\x01\x41"[..], &[1; 57_000], name.as_bytes()].concat();
        let sent = Instant::now();
        studio.send(&if n % 30 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        });
        viewers.iter_mut().for_each(|s| drop(gets(s, &name)));
        longest = longest.max(sent.elapsed());
        n += 1;
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(asks.join().unwrap() > 2 && late.iter().all(|l| l.answers() > 10));
    assert!(
        n > 50 && longest < Duration::from_millis(100),
        "{n} {longest:?}"
    );
    // when it never answers nobody goes on
    late[0].hangs();
    viewers.into_iter().for_each(|v| drop(over(v)));
}

#[test]
fn who_is_not_in_and_goes_on_talking_goes() {
    let (b, _source) = open_feed(|_| {});
    let mut player = open(&b, "/feed.mp4", "");
    player.write_all(b"and another thing").unwrap();
    over(player);
}

#[test]
fn when_all_together_are_too_much_for_the_wifi_one_goes_and_no_other_comes() {
    // however slowly this computer sends: not even the key pictures of two fit
    let (b, source) = open_feed(|c| c.most = 1);
    let mut known = open(&b, "/feed.mp4", LOGIN);
    let mut other = open(&b, "/feed.mp4", "");
    let begun = Instant::now();
    let mut n = 0;
    // for one alone it is not too much
    let mut send = || {
        let data = [&b"\0\0\x01\x41"[..], &[1; 1000], b"<>"].concat();
        let frame = if n % 30 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        };
        send(&source, &frame);
        n += 1;
        gets(&mut known, "<>");
        std::thread::sleep(Duration::from_millis(5));
    };
    other.set_nonblocking(true).unwrap();
    let mut some = [0; 65536];
    while !matches!(other.read(&mut some), Ok(0)) {
        assert!(begun.elapsed() < SOON);
        send();
    }
    let refused = b.as_guest("GET /feed.mp4", "");
    assert_eq!(
        (refused.status(), refused.body().trim()),
        ("503", "Too much for the Wi-Fi")
    );
    (0..100).for_each(|_| send());
}

/// The first one keeps all of it. The second one is not refused: it gets the beginning of each group.
#[test]
fn a_second_viewer_gets_less_when_all_of_it_is_too_much() {
    let (b, source) = open_feed(|c| c.most = 240_000);
    let mut first = open(&b, "/feed.mp4", LOGIN);
    let mut second = None;
    let mut late = vec![];
    for n in 0..600 {
        let data = [
            &b"\0\0\x01\x41"[..],
            &[1; 1000],
            format!("<{}>", n % 30).as_bytes(),
        ]
        .concat();
        let frame = if n % 30 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        };
        send(&source, &frame);
        gets(&mut first, &format!("<{}>", n % 30));
        if n == 230 {
            second = Some(open(&b, "/feed.mp4", ""));
        }
        if let Some(second) = &mut second {
            second.set_nonblocking(true).unwrap();
            let mut some = [0; 65536];
            if let Ok(got) = second.read(&mut some) {
                assert!(got > 0, "it was sent away");
                late.extend_from_slice(&some[..got]);
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let count = |wanted: &str| {
        late.windows(wanted.len())
            .filter(|w| *w == wanted.as_bytes())
            .count()
    };
    let (keys, starts, ends) = (count("<0>"), count("<2>"), count("<29>"));
    // the first groups may come whole: how much it is, is only known after a second
    assert!(
        keys >= 10 && starts >= 10 && ends <= 5,
        "{keys} {starts} {ends}"
    );
}

#[test]
fn a_wrong_login_in_a_trusted_network_counts_once_for_a_recording() {
    let b = trusting("once", |_| {});
    let wrong = "Authorization: Basic bm9ib2R5Om5v\r\n";
    // the third one has to wait: with two for each of them the right one would, too
    for _ in 0..2 {
        assert_eq!(status(&b, "GET /f/100MEDIA/a.MP4", wrong), "200");
    }
    b.all.write("wifi", b"id=1\nwpa_state=SCANNING\n");
    assert_eq!(b.get("/").status(), "200");
}

const RADIO: &str = "data/tinkerglass/data/analog/radio";
const BENCH: &str = "data/tinkerglass/run/share/bench";
const HEAT: &str = "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp0";

/// Analog runs, with this picture unlocked beside it, if any.
fn analog(b: &Bench, unlocked: &str) {
    b.all.write("proc/meminfo", b"MemAvailable: 60000 kB\n");
    b.all.write(HEAT, b"54000\n");
    let pair = format!("this-start analog {unlocked} 160\n");
    b.all.write(BENCH, pair.as_bytes());
    b.all.write(RADIO, b"this-start\n");
}

/// Encodes until the test is over.
pub fn send_feed(source: &plugin_share::source::Source, name: &str) {
    let begun = Instant::now();
    while !source.is_watched() {
        assert!(begun.elapsed() < SOON);
        std::thread::sleep(Duration::from_millis(5));
    }
    let sets = &SETS[..SETS.len() - 5];
    source.picture(sets, &[b"\0\0\0\x01\x65", name.as_bytes()].concat());
}

/// All that comes in this time, while the stream goes on.
fn sent_within(stream: &mut TcpStream, time: Duration) -> Vec<u8> {
    let (begun, mut all, mut piece) = (Instant::now(), vec![], [0; 4096]);
    stream
        .set_read_timeout(Some(Duration::from_millis(20)))
        .unwrap();
    while begun.elapsed() < time {
        match stream.read(&mut piece) {
            Ok(0) => panic!("it ended"),
            Ok(n) => all.extend_from_slice(&piece[..n]),
            // nothing now
            Err(_) => {}
        }
    }
    stream.set_read_timeout(Some(SOON)).unwrap();
    all
}

#[test]
fn beside_a_receiver_the_page_shows_small_pictures_and_only_the_log_says_why() {
    let (b, studio) = bench(Mode::Password);
    let headers = format!("{LOGIN}{OURS}");
    let mut page = open(&b, "/screen/film", &headers);
    studio.send(&key("one"));
    gets(&mut page, "one");
    analog(&b, "feed");
    let why = "Locked beside Analog";
    b.hears(Event::Log(format!("no video of the screen: {why}")));
    // nothing else was changed: it stays, and a new one gets the same
    let mut new = soon(&b, "/screen/film", &headers);
    for page in [&mut page, &mut new] {
        let sent = sent_within(page, Duration::from_millis(500));
        assert!(!sent.windows(why.len()).any(|w| w == why.as_bytes()));
    }
    // a player has nothing else to show
    assert_eq!(b.get("/live.mp4").body(), why);
    // unlocked for the test, it goes on by itself
    analog(&b, "view");
    let begun = Instant::now();
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (is_done, sends) = (done.clone(), studio.clone());
    let sender = std::thread::spawn(move || {
        while !is_done.load(std::sync::atomic::Ordering::Relaxed) && begun.elapsed() < SOON {
            sends.send(&key("two"));
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    gets(&mut page, "two");
    done.store(true, std::sync::atomic::Ordering::Relaxed);
    sender.join().unwrap();
}

#[test]
fn armed_only_the_unlocked_video_goes_on() {
    let (b, studio) = bench(Mode::Password);
    analog(&b, "view");
    let headers = format!("{LOGIN}{OURS}");
    let mut page = soon(&b, "/screen/film", &headers);
    let mut player = soon(&b, &by_link(1), LOGIN);
    b.all.write("data/tinkerglass/data/analog/flying", b"");
    b.all.write("DCIM/a.MP4", b"0123456789");
    let begun = Instant::now();
    while b.get("/f/a.MP4").status() != "503" {
        assert!(begun.elapsed() < SOON);
    }
    // the small pictures, too: who has logged in presses and sees what he does
    let _small = open(&b, "/screen/live", &headers);
    studio.send(&key("one"));
    gets(&mut page, "one");
    gets(&mut player, "one");
    assert_eq!(b.get("/f/a.MP4").status(), "503", "no recording is open");
    // locked again: at once
    fs::remove_file(b.all.path(BENCH)).unwrap();
    over(player);
    // the page of who has logged in goes on, with the small ones
    let mut some = [0; 4096];
    assert!(matches!(page.read(&mut some), Ok(1..)));
}

#[test]
fn each_picture_has_its_own_setting_and_link() {
    let (b, studio) = bench(Mode::Password);
    b.all.set_all(both(Mode::Off, Mode::Password));
    let source = b.all.feeds();
    let feed = format!("/live/{}.mp4", word(51));
    let mut player = soon(&b, &feed, "");
    send_feed(&source, "feed-one");
    let got = gets(&mut player, "feed-one");
    assert_eq!(&got[4..12], b"ftypiso5");
    assert_eq!(b.get("/live.mp4").body(), "Goggles view is off");
    assert_eq!(status(&b, &format!("GET {}", by_link(1)), ""), "403");
    let link = |path: &str| b.ask(&format!("GET {path}"), OURS).body().to_string();
    assert!(link("/live/link-feed").ends_with(&feed));
    // the page takes what there is, and is told that it is not Home
    let headers = format!("{LOGIN}{OURS}");
    let mut page = open(&b, "/screen/film", &headers);
    send_feed(&source, "feed-two");
    let got = gets(&mut page, "feed-two");
    let size = [
        b"S",
        &1920u16.to_le_bytes()[..],
        &1080u16.to_le_bytes(),
        &[1],
    ]
    .concat();
    assert!(got.windows(size.len()).any(|w| w == size));
    // the whole view comes back when it may, and who wants only the feed keeps it
    let mut only = open(&b, "/screen/feed", &headers);
    b.all.set_all(both(Mode::Password, Mode::Password));
    let begun = Instant::now();
    while studio.is_idle() {
        assert!(begun.elapsed() < SOON);
        std::thread::sleep(Duration::from_millis(5));
    }
    studio.send(&key("whole"));
    gets(&mut page, "whole");
    send_feed(&source, "feed-six");
    gets(&mut only, "feed-six");
    b.all.set_all(both(Mode::Password, Mode::Off));
    over(only);
    over(player);
    assert_eq!(b.ask("GET /screen/feed", OURS).body(), "Drone view is off");
}

#[test]
fn an_open_feed_opens_no_whole_view() {
    let (b, _studio) = bench(Mode::Password);
    b.all.set_all(both(Mode::Password, Mode::Open));
    let source = b.all.feeds();
    let mut player = soon(&b, "/feed.mp4", "");
    let mut page = soon(&b, "/watch/drone-view/film", OURS);
    for path in [
        "/live.mp4",
        "/screen/film",
        "/screen/feed",
        "/live/link-feed",
    ] {
        assert_eq!(status(&b, &format!("GET {path}"), OURS), "401", "{path}");
    }
    send_feed(&source, "one");
    gets(&mut player, "one");
    gets(&mut page, "one");
    // no small pictures of the panel in its place
    source.end("No picture");
    let left = over(page);
    assert!(!left.contains(&b'J'));
    assert_eq!(
        b.as_guest("GET /watch/drone-view/film", OURS).body(),
        "No video"
    );
}

#[test]
fn login_data_on_the_screen_changes_nothing_for_the_feed() {
    let (b, studio) = bench(Mode::Password);
    b.all.set_all(both(Mode::Password, Mode::Open));
    let source = b.all.feeds();
    let mut page = soon(&b, "/watch/goggles-view/film", &format!("{LOGIN}{OURS}"));
    let mut feed = soon(&b, "/watch/drone-view/film", OURS);
    studio.send(&key("whole"));
    gets(&mut page, "whole");
    b.all.write(SECRET, b"");
    std::thread::sleep(6 * LOOK);
    send_feed(&source, "feed");
    gets(&mut feed, "feed");
    // nothing says that there is login data now
    let texts = [
        b.as_guest("GET /", "").body(),
        b.as_guest("GET /watch/drone-view", "").body(),
    ];
    for text in texts {
        assert!(
            !text.contains("ogin data") && !text.contains("idden\""),
            "{text}"
        );
    }
    assert_eq!(
        b.as_guest("HEAD /watch/drone-view/film", OURS).status(),
        "200"
    );
}
