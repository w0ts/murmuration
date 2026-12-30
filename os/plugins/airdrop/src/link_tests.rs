//! The whole view: with the login, by the link, and for everybody.

use plugin_share::rules::Mode;

use super::*;
use crate::serve::{VIEWERS, WATCHERS};
use crate::testing::{both, slow, word};

const SETS: &[u8] = b"\0\0\0\x01\x67\x64\0\x34\0\0\0\x01\x68\xee\0\0\0\x01\x65";
const OURS: &str = "X-Goggles: 1\r\n";

fn bench(mode: Mode) -> (Bench, Arc<Studio>) {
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
    let server = Server::start(config).unwrap();
    (Bench { server, all }, studio)
}

fn by_link(link: u32) -> String {
    format!("/live/{}.mp4", word(link))
}

fn key(name: &str) -> Frame {
    Frame::whole(&[SETS, name.as_bytes()].concat())
}

fn status(b: &Bench, line: &str, headers: &str) -> String {
    b.as_guest(line, headers).status().into()
}

/// The stream behind its headers.
fn open(b: &Bench, path: &str, headers: &str) -> TcpStream {
    let (stream, head) = begin(b, path, headers);
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    stream
}

fn begin(b: &Bench, path: &str, headers: &str) -> (TcpStream, String) {
    let mut stream = b.begin(&format!("GET {path}"), headers);
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    (stream, String::from_utf8(head).unwrap())
}

/// Reads on until this is in it.
fn gets(stream: &mut TcpStream, wanted: &str) -> Vec<u8> {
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
        assert!(n > 0 && begun.elapsed() < SOON, "over before {wanted}");
        all.extend_from_slice(&some[..n]);
    }
    all
}

/// Until it is over; what still came.
fn over(mut stream: TcpStream) -> Vec<u8> {
    let begun = Instant::now();
    let mut left = vec![];
    // it may break off
    let _ = stream.read_to_end(&mut left);
    assert!(begun.elapsed() < Duration::from_secs(5));
    left
}

/// Once the goggles are as they have to be for it.
fn soon(b: &Bench, path: &str, headers: &str) -> TcpStream {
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
fn a_player_gets_a_file_by_the_link_or_with_the_login() {
    let (b, studio) = bench(Mode::Password);
    let mut all = [
        open(&b, &by_link(1), "Range: bytes=0-\r\n"),
        open(&b, "/live.mp4", LOGIN),
    ];
    studio.send(&key("one"));
    studio.send(&Frame::next(b"\0\0\0\x01\x41two"));
    for stream in &mut all {
        let got = gets(stream, "two");
        assert_eq!(&got[4..12], b"ftypiso5");
        assert!(got.windows(3).any(|w| w == b"one"));
    }
    assert_eq!(status(&b, "GET /live.mp4", ""), "401");
    let head = b.as_guest(&format!("HEAD {}", by_link(1)), "");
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
    let old = open(&b, &by_link(1), "");
    let mut known = open(&b, "/live.mp4", LOGIN);
    studio.send(&key("one"));
    b.all.set(Mode::Password, 2);
    over(old);
    assert_eq!(status(&b, &format!("GET {}", by_link(1)), ""), "403");
    let new = open(&b, &by_link(2), "");
    gets(&mut known, "one");
    b.all.set(Mode::Open, 2);
    let mut anybody = open(&b, "/live.mp4", "");
    studio.send(&key("two"));
    gets(&mut anybody, "two");
    b.all.set(Mode::Password, 2);
    over(anybody);
    studio.send(&key("six"));
    gets(&mut known, "six");
    b.all.set(Mode::Off, 2);
    over(new);
    over(known);
    for (path, login) in [
        ("/live.mp4", LOGIN),
        (&*by_link(2), ""),
        ("/screen/live", LOGIN),
        ("/screen/film", LOGIN),
    ] {
        let got = b.as_guest(&format!("GET {path}"), &format!("{login}{OURS}"));
        assert_eq!(
            (got.status(), got.body().trim()),
            ("503", "Whole goggles view is off"),
            "{path}"
        );
    }
}

#[test]
fn open_is_the_whole_view_and_nothing_else() {
    let (b, studio) = bench(Mode::Open);
    let page = b.as_guest("GET /", "");
    assert_eq!(page.status(), "200");
    assert!(page.body().contains("<video") && page.body().contains("href=\"/login\""));
    assert_eq!(status(&b, "GET /film.js", ""), "200");
    let mut page = open(&b, "/video/film", OURS);
    studio.send(&key("one"));
    gets(&mut page, "one");
    for path in [
        "/screen",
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
        status(&b, "GET /video/film", ""),
        "401",
        "another site's page"
    );
    assert_eq!(status(&b, "GET /video/live", OURS), "503");
    b.all.set(Mode::Password, 1);
    over(page);
    assert_eq!(status(&b, "GET /", ""), "401");
}

#[test]
fn nobody_without_the_login_sees_login_data() {
    let (b, studio) = bench(Mode::Open);
    let mut player = open(&b, "/live.mp4", "");
    let mut known = open(&b, "/screen/film", &format!("{LOGIN}{OURS}"));
    let page = open(&b, "/video/film", OURS);
    studio.send(&key("one"));
    gets(&mut player, "one");
    gets(&mut known, "one");
    b.all.write("data/tinkerglass/run/home/secret", b"");
    studio.send(&key("password"));
    let left = over(page);
    assert!(!left.windows(8).any(|w| w == b"password"));
    // longer than a silent browser may be
    std::thread::sleep(2 * IDLE);
    fs::remove_file(b.all.path("data/tinkerglass/run/home/secret")).unwrap();
    studio.send(&Frame::next(b"\0\0\x01\x41useless"));
    std::thread::sleep(Duration::from_millis(100));
    studio.send(&key("after"));
    let got = gets(&mut player, "after");
    for wrong in ["password", "useless"] {
        assert!(
            !got.windows(wrong.len()).any(|w| w == wrong.as_bytes()),
            "{wrong}"
        );
    }
}

#[test]
fn a_receiver_a_drone_or_the_end_of_the_service_ends_it() {
    let (b, _studio) = bench(Mode::Open);
    let dji = "data/tinkerglass/run/radio/dji";
    let quiet = fs::read(b.all.path(dji)).unwrap();
    let player = open(&b, "/live.mp4", "");
    b.all.write(
        dji,
        b"boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nlosses=1\n",
    );
    over(player);
    assert_eq!(
        b.as_guest("GET /live.mp4", "").body(),
        "DJI drone connected"
    );
    b.all.write(dji, &quiet);
    let player = soon(&b, "/live.mp4", "");
    let radio = "data/tinkerglass/run/fpvos/radio";
    b.all.write(radio, b"this-start\n");
    over(player);
    assert_eq!(
        b.as_guest("GET /live.mp4", "").body(),
        "Not tested beside fpvOS yet"
    );
    assert_eq!(status(&b, "HEAD /video/film", OURS), "503");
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
    let (b, studio) = bench(Mode::Open);
    let stuck = open(&b, "/live.mp4", "");
    let mut others: Vec<_> = (1..VIEWERS).map(|_| open(&b, "/live.mp4", "")).collect();
    assert_eq!(status(&b, "GET /live.mp4", ""), "503");
    for n in 0..100 {
        let name = format!("<{n}>");
        let data = [&b"\0\0\x01\x41"[..], &[1; 60_000], name.as_bytes()].concat();
        studio.send(&if n % 20 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        });
        let begun = Instant::now();
        others.iter_mut().for_each(|s| drop(gets(s, &name)));
        assert!(begun.elapsed() < Duration::from_secs(1), "{n}");
        std::thread::sleep(Duration::from_millis(10));
    }
    drop(stuck);
    // who has the login takes the place of somebody who has not
    let _new = open(&b, "/live.mp4", "");
    let _known = open(&b, "/live.mp4", LOGIN);
    // and a player is not pushed out by who only connects
    let _strangers: Vec<_> = (0..2 * PLACES).map(|_| b.connect()).collect();
    studio.send(&key("last"));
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
        over_cable(&free, "GET /live/link", CABLE, OURS).status(),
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
        server: Server::start(config).unwrap(),
        all,
    };
    let headers = format!("{LOGIN}{OURS}");
    let mut viewers = [
        open(&b, "/live.mp4", LOGIN),
        open(&b, "/screen/film", &headers),
        open(&b, &by_link(1), ""),
    ];
    let dji = "data/tinkerglass/run/radio/dji";
    let late = [&b.all, &other].map(|f| slow(f.path(dji), Duration::from_millis(40)));
    let line = format!(
        "HEAD /f/a.MP4 HTTP/1.1\r\nHost: {}\r\n{LOGIN}\r\n",
        b.server.address
    );
    let address = b.server.address;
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
fn who_is_in_gets_the_place_of_who_is_not_for_small_pictures() {
    let (b, _studio) = bench(Mode::Open);
    let strangers: Vec<_> = (0..WATCHERS)
        .map(|_| open(&b, "/video/film", OURS))
        .collect();
    assert_eq!(
        status(&b, "HEAD /screen/live", &format!("{LOGIN}{OURS}")),
        "200"
    );
    let known = open(&b, "/screen/live", &format!("{LOGIN}{OURS}"));
    let is_over = |mut s: TcpStream| {
        s.set_read_timeout(Some(4 * LOOK)).unwrap();
        let mut some = [0; 4096];
        let begun = Instant::now();
        // the others get signs of life
        while begun.elapsed() < 10 * LOOK {
            match s.read(&mut some) {
                Ok(0) => return true,
                Ok(_) => {}
                Err(e) => return e.kind() == std::io::ErrorKind::ConnectionReset,
            }
        }
        false
    };
    known.set_read_timeout(Some(SOON)).unwrap();
    let gone = strangers
        .into_iter()
        .filter(|s| is_over(s.try_clone().unwrap()));
    assert_eq!(gone.count(), 1);
    assert!((&known).read(&mut [0; 16]).unwrap() > 0);
}

#[test]
fn who_is_not_in_and_goes_on_talking_goes() {
    let (b, _studio) = bench(Mode::Open);
    let mut player = open(&b, "/live.mp4", "");
    player.write_all(b"and another thing").unwrap();
    over(player);
}

#[test]
fn when_all_together_are_too_much_for_the_wifi_one_goes_and_no_other_comes() {
    let (b, studio) = bench_with(Mode::Open, |c| c.most = 50_000);
    let mut known = open(&b, "/live.mp4", LOGIN);
    let mut other = open(&b, "/live.mp4", "");
    let begun = Instant::now();
    let mut n = 0;
    // for one alone it is not too much
    let mut send = || {
        let data = [&b"\0\0\x01\x41"[..], &[1; 1000], b"<>"].concat();
        studio.send(&if n % 30 == 0 {
            key(&String::from_utf8(data).unwrap())
        } else {
            Frame::next(&data)
        });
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
    let refused = b.as_guest("GET /live.mp4", "");
    assert_eq!(
        (refused.status(), refused.body().trim()),
        ("503", "Too much for the Wi-Fi")
    );
    (0..100).for_each(|_| send());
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
    let pair = format!("this-start analog {unlocked}\n");
    b.all.write(BENCH, pair.as_bytes());
    b.all.write(RADIO, b"this-start\n");
}

/// Encodes until the test is over.
fn send_feed(source: &plugin_share::source::Source, name: &str) {
    let begun = Instant::now();
    while !source.is_watched() {
        assert!(begun.elapsed() < SOON);
        std::thread::sleep(Duration::from_millis(5));
    }
    let sets = &SETS[..SETS.len() - 5];
    source.picture(sets, &[b"\0\0\0\x01\x65", name.as_bytes()].concat());
}

#[test]
fn beside_a_receiver_the_page_says_what_was_not_tested_and_shows_small_pictures() {
    let (b, studio) = bench(Mode::Password);
    let headers = format!("{LOGIN}{OURS}");
    let mut page = open(&b, "/screen/film", &headers);
    studio.send(&key("one"));
    gets(&mut page, "one");
    analog(&b, "feed");
    gets(&mut page, "WNot tested beside Analog yet");
    // nothing else was changed: it stays, and a new one gets the same
    let mut new = soon(&b, "/screen/film", &headers);
    gets(&mut new, "WNot tested beside Analog yet");
    assert_eq!(b.get("/live.mp4").body(), "Not tested beside Analog yet");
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
    let mut player = soon(&b, &by_link(1), "");
    b.all.write("data/tinkerglass/data/analog/flying", b"");
    let small = || status(&b, "GET /screen/live", &headers);
    let begun = Instant::now();
    while small() != "503" {
        assert!(begun.elapsed() < SOON);
    }
    studio.send(&key("one"));
    gets(&mut page, "one");
    gets(&mut player, "one");
    b.all.write("DCIM/a.MP4", b"0123456789");
    assert_eq!(b.get("/f/a.MP4").status(), "503", "nothing else is open");
    // locked again: at once
    fs::remove_file(b.all.path(BENCH)).unwrap();
    over(page);
    over(player);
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
    assert_eq!(b.get("/live.mp4").body(), "Whole goggles view is off");
    assert_eq!(status(&b, &format!("GET {}", by_link(1)), ""), "403");
    let link = |path: &str| b.ask(&format!("GET {path}"), OURS).body().to_string();
    assert!(link("/live/link-feed").ends_with(&feed));
    // the page takes what there is, and is told that it is not Home
    let headers = format!("{LOGIN}{OURS}");
    let mut page = open(&b, "/screen/film", &headers);
    b.all.write("data/tinkerglass/run/home/secret", b"");
    std::thread::sleep(3 * LOOK);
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
    fs::remove_file(b.all.path("data/tinkerglass/run/home/secret")).unwrap();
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
    assert_eq!(b.ask("GET /screen/feed", OURS).body(), "Video feed is off");
}

#[test]
fn an_open_feed_opens_no_whole_view() {
    let (b, _studio) = bench(Mode::Password);
    b.all.set_all(both(Mode::Password, Mode::Open));
    let source = b.all.feeds();
    let mut player = soon(&b, "/feed.mp4", "");
    let mut page = soon(&b, "/video/film", OURS);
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
    assert_eq!(b.as_guest("GET /video/film", OURS).body(), "No picture");
}

#[test]
fn login_data_hides_the_view_and_an_open_feed_goes_on() {
    let (b, studio) = bench(Mode::Password);
    b.all.set_all(both(Mode::Open, Mode::Open));
    let source = b.all.feeds();
    let mut page = soon(&b, "/video/film", OURS);
    studio.send(&key("whole"));
    gets(&mut page, "whole");
    b.all.write("data/tinkerglass/run/home/secret", b"");
    // the same page, or the one that asks again
    std::thread::sleep(std::time::Duration::from_millis(400));
    let mut again = soon(&b, "/video/film", OURS);
    send_feed(&source, "feed");
    gets(&mut again, "feed");
    b.all.set_all(both(Mode::Open, Mode::Off));
    assert!(b
        .as_guest("GET /video/film", OURS)
        .body()
        .contains("Login data"));
}
