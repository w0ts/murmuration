//! What a visitor gets: a receiver's picture, and nothing else.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;
use crate::feed::tests::{Goggles, CAMERA, MIXED, OTHER, OTHERS, PICTURE, SECOND};
use crate::serve::VISITORS;

const OURS: &str = "X-Goggles: 1\r\n";
const VIDEO: &str = "GET /video/live";
/// The display is asked every 60 ms, and this computer may be busy.
const ENDS: Duration = Duration::from_millis(400);

fn visited(g: &Goggles, change: impl FnOnce(&mut Config)) -> Bench {
    let all = Folder::new("visit");
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.card.folder = g.all.path("DCIM");
    config.card.root = Some(g.all.path(""));
    config.video = true;
    // so that only the display's own watch can be what ends a stream
    config.look = Duration::from_millis(300);
    config.idle = SOON;
    change(&mut config);
    Bench {
        server: started(config).unwrap(),
        all,
    }
}

/// The headers are read. Asked again as its page does, when there is none yet.
fn stream(b: &Bench, line: &str, headers: &str) -> TcpStream {
    let begun = Instant::now();
    loop {
        let (stream, head) = once(b, line, headers);
        if head.starts_with("HTTP/1.1 200") {
            return stream;
        }
        assert!(begun.elapsed() < SOON, "{head}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn once(b: &Bench, line: &str, headers: &str) -> (TcpStream, String) {
    let mut stream = b.begin(line, headers);
    let mut head = vec![];
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        stream.read_exact(&mut byte).unwrap();
        head.push(byte[0]);
    }
    (stream, String::from_utf8(head).unwrap())
}

/// The next record. `None`: it has ended.
fn next(stream: &mut impl Read) -> Option<(u8, Vec<u8>)> {
    let mut long = [0; 4];
    stream.read_exact(&mut long).ok()?;
    let mut all = vec![0; u32::from_le_bytes(long) as usize];
    stream.read_exact(&mut all).ok()?;
    Some((all[0], all.split_off(1)))
}

/// The next strip, and that there is nothing beside them but empty signs of life.
fn strip(stream: &mut TcpStream) -> Option<Vec<u8>> {
    loop {
        match next(stream)? {
            (b'P', data) => return Some(data),
            (b'T', text) => assert!(text.is_empty(), "{text:?}"),
            (kind, _) => panic!("{}", kind as char),
        }
    }
}

/// One whole picture. 360 rows, 48 in each strip.
fn picture(stream: &mut TcpStream) -> Vec<Vec<u8>> {
    (0..8).map(|_| strip(stream).unwrap()).collect()
}

#[test]
fn a_visitor_gets_nothing_but_the_page_and_the_video() {
    let g = Goggles::new("routes");
    let b = visited(&g, |_| {});
    let mine = ["/", "/video.js", "/regular.woff2", "/bold.woff2"];
    for path in mine {
        let got = b.as_guest(&format!("GET {path}"), "");
        assert_eq!(got.status(), "200", "{path}");
        assert!(!got.0.contains("WWW-Authenticate"));
        assert_eq!(b.as_guest(&format!("HEAD {path}"), "").1.len(), 0);
    }
    let page = b.as_guest("GET /", "").body();
    assert!(page.contains("/video.js") && page.contains("href=\"/login\""));
    let address = b.at().ip().to_string();
    let private = [
        "Mia", "attic", "4a1f", "MP4", "token", "R5", "5806", &*address,
    ];
    for text in [&page, &b.as_guest("GET /video.js", "").body()] {
        for word in private {
            assert!(!text.contains(word), "{word}");
        }
    }
    let icon = b.as_guest("GET /favicon.ico", "");
    assert!(icon.status() == "404" && !icon.0.contains("WWW-Authenticate"));
    let closed = [
        "/screen",
        "/screen/live",
        "/screen/film",
        "/screen.js",
        "/film.js",
        "/home.js",
        "/icons.js",
        "/play.js",
        "/private.js",
        "/settings",
        "/settings/ask",
        "/logs",
        "/mac-app",
        "/mac-app/Murmuration-Screen-Mirroring.zip",
        "/about",
        "/login",
        "/f/a.MP4",
        "/play/a.MP4",
        "/f/",
        "/small/0123456789abcdef",
        "/video",
        "/video/",
        "/video/live/",
        "/video/../screen",
        "//",
        "/index.html",
        "/%2e",
        "/VIDEO/LIVE",
        "/x",
    ];
    for path in closed {
        for method in ["GET", "HEAD"] {
            let got = b.as_guest(&format!("{method} {path}"), OURS);
            let is = got.status();
            // that address takes only a POST
            assert_eq!(
                is,
                if path == "/settings/ask" {
                    "405"
                } else {
                    "401"
                },
                "{path}"
            );
            let text = String::from_utf8_lossy(&got.1);
            assert!(private.iter().all(|word| !text.contains(word)), "{path}");
        }
    }
    for body in ["\npage", "\nkeys\nok", "\nset"] {
        let more = format!("{OURS}Content-Length: {}\r\n\r\n{body}", body.len());
        let host = b.at();
        let post = format!("POST /settings/ask HTTP/1.1\r\nHost: {host}\r\n{more}");
        assert_eq!(rest(b.send(&post)).status(), "401");
    }
    for path in ["/", "/video/live", "/screen"] {
        assert_eq!(b.as_guest(&format!("POST {path}"), OURS).status(), "405");
    }
}

#[test]
fn switched_off_all_is_as_before() {
    let g = Goggles::new("off");
    let b = visited(&g, |c| c.video = false);
    for path in ["/", "/video.js", "/video/live", "/login", "/screen/live"] {
        let got = b.as_guest(&format!("GET {path}"), OURS);
        assert_eq!(got.status(), "401", "{path}");
        assert!(got.body().contains("href=\"/\">Log in"));
    }
    for path in ["/video/live", "/x"] {
        assert_eq!(
            b.ask(&format!("GET {path}"), OURS).status(),
            "404",
            "{path}"
        );
    }
}

#[test]
fn with_the_login_it_is_the_whole_page() {
    let g = Goggles::new("inside");
    let b = visited(&g, |_| {});
    assert_eq!(b.as_guest("GET /login", "").status(), "401");
    assert!(b
        .as_guest("GET /login", "")
        .body()
        .contains("href=\"/login\">Log in"));
    let goes = b.get("/login");
    // a receiver runs with no video beside it: there is nothing to watch
    assert_eq!((goes.status(), goes.header("Location")), ("303", "/"));
    let without = visited(&g, |c| c.video = false);
    // but for the token, which is another one each time, and the page's address
    let page = |b: &Bench, path: &str| {
        let page = b.get(path).body();
        let from = page.find("data-token=\"").unwrap();
        [&page[..from], &page[from + 60..]].concat()
    };
    for path in ["/", "/settings", "/logs", "/screen"] {
        assert!(page(&b, path) == page(&without, path), "{path}");
    }
    let app = b.get("/mac-app");
    assert!(app.status() == "200" && app.body().contains("<h1>Murmuration Screen Mirroring</h1>"));
    let wrong = "Authorization: Basic bWlhOm1hZGUgdXA6Mg==\r\n";
    assert_eq!(b.as_guest("GET /", wrong).status(), "401");
    assert_eq!(b.as_guest(VIDEO, &format!("{wrong}{OURS}")).status(), "401");
}

#[test]
fn not_for_the_pages_of_others() {
    let g = Goggles::new("foreign");
    let b = visited(&g, |_| {});
    let port = b.at().port();
    let of = |path: &str, host: &str, more: &str| {
        let head = format!("GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\n{OURS}{more}\r\n");
        rest(b.send(&head)).status().to_string()
    };
    for path in ["/", "/video.js", "/video/live", "/login"] {
        assert_eq!(of(path, "evil.example", ""), "403", "{path}");
        let origin = "Origin: http://evil.example\r\n";
        assert_eq!(of(path, "127.0.0.1", origin), "403", "{path}");
    }
    assert_eq!(
        b.as_guest(VIDEO, "").status(),
        "401",
        "not our page's program"
    );
}

#[test]
fn the_receivers_picture_comes_and_nothing_with_it() {
    let g = Goggles::new("comes");
    // Home's page numbers and login data are for others
    g.put("data/tinkerglass/run/home/shown", "4711");
    g.put("data/tinkerglass/run/home/secret", "");
    // Home's menus over it: the whole screen has them, the video not
    let mut panel = tg_panel::Panel::open(&g.all.path("")).unwrap();
    let (video, whole) = (panel.video().unwrap(), panel.read().unwrap());
    g.menus(0);
    assert!(panel.video().unwrap() == video);
    assert!(panel.read().unwrap() != whole && whole != video);
    g.menus(200);
    let b = visited(&g, |_| {});
    assert_eq!(b.as_guest("HEAD /video/live", OURS).status(), "200");
    let mut video = stream(&b, VIDEO, OURS);
    let first = picture(&mut video);
    assert!(first == sent(&g, PICTURE));
    b.hears(Event::Watched(1));
    let mut whole = stream(&b, "GET /screen/live", &format!("{LOGIN}{OURS}"));
    while next(&mut whole).unwrap().0 != b'P' {}
    g.shows(SECOND);
    let second = picture(&mut video);
    assert!(first != second);
    g.shows(PICTURE);
    assert!(picture(&mut video) == first);
    drop((video, whole));
    // nobody is there: nothing is made
    b.hears(Event::Watched(0));
}

/// Small pictures and panels are the goggles view: the cable gets them, a guest of a trusted network does not.
#[test]
fn a_guest_gets_no_small_pictures() {
    let g = Goggles::new("still");
    let b = visited(&g, |c| {
        let folder = c.cable.as_ref().unwrap().parent().unwrap();
        fs::write(folder.join("wifi"), HOME).unwrap();
        let socket = wifi_in(folder);
        c.trusted = Some(Trusted {
            socket,
            network: Some(1),
        });
    });
    for path in ["/screen/live", "/screen/film", "/watch/goggles-view/film"] {
        let got = b.as_guest(&format!("GET {path}"), OURS);
        assert_eq!((got.status(), &*got.body()), ("503", "Password needed"));
    }
    let mut cable = super::link::cable(&b, "/screen/live", OURS);
    until(&mut cable, b'P');
    until(&mut cable, b'O');
}

/// All records of one kind that come until then: the row of each strip, and what is in it.
fn of_kind(stream: &mut impl Read, wanted: u8, until: Instant) -> Vec<(u16, Vec<u8>)> {
    let mut all = vec![];
    while Instant::now() < until {
        match next(stream) {
            Some((kind, data)) if kind == wanted => {
                all.push((u16::from_le_bytes([data[4], data[5]]), data[6..].to_vec()));
            }
            Some(_) => {}
            None => break,
        }
    }
    all
}

/// Home's panels are apart from the receiver's picture: small and often that one, and they only when they change
#[test]
fn beside_a_receiver_the_panels_come_by_themselves() {
    let g = Goggles::new("apart");
    let b = visited(&g, |_| {});
    let mut cable = super::link::cable(&b, "/screen/live", OURS);
    // the panel's 1280 x 720 are its quarter in the picture, and its half over it
    let first = until(&mut cable, b'P');
    assert_eq!(first[..4], [320u16, 180].map(u16::to_le_bytes).concat());
    let first = until(&mut cable, b'O');
    assert_eq!(first[..4], [640u16, 360].map(u16::to_le_bytes).concat());
    // the picture changes all the time, the panels do not
    let change = |g: &Goggles, n: u64| g.shows([PICTURE, SECOND][n as usize % 2]);
    of_kind(
        &mut cable,
        b'O',
        Instant::now() + Duration::from_millis(500),
    );
    let is_over = Arc::new(AtomicBool::new(false));
    let g = Arc::new(g);
    let (goes, ends) = (g.clone(), is_over.clone());
    let video = std::thread::spawn(move || {
        for n in 0.. {
            if ends.load(Ordering::Relaxed) {
                break;
            }
            change(&goes, n);
            std::thread::sleep(Duration::from_millis(30));
        }
    });
    let panels = of_kind(&mut cable, b'O', Instant::now() + Duration::from_secs(2));
    assert_eq!(panels.len(), 0);
    // a key press: the panel is there soon, though the picture goes on
    g.menus(90);
    g.draws_menus();
    let begun = Instant::now();
    until(&mut cable, b'O');
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "{:?}",
        begun.elapsed()
    );
    is_over.store(true, Ordering::Relaxed);
    video.join().unwrap();
    // the receiver is gone: all of it in one again, and nothing is left over it
    let radio = g.all.path("data/tinkerglass/run/analog/radio");
    fs::remove_file(radio).unwrap();
    let begun = Instant::now();
    loop {
        let whole = until(&mut cable, b'P');
        if whole[..2] == (1280u16 / 2).to_le_bytes() {
            break;
        }
        assert!(begun.elapsed() < SOON);
    }
    let cleared = until(&mut cable, b'O');
    assert_eq!(cleared.len(), 6, "nothing in it");
}

/// Analog draws into the picture that is on the panel already: the display says nothing of it. So many first strips came a second.
fn seen_in_one_place(name: &str, connect: impl FnOnce(&Bench) -> Box<dyn Read>) -> f32 {
    const TIME: Duration = Duration::from_secs(3);
    let g = Arc::new(Goggles::new(name));
    let b = visited(&g, |_| {});
    let mut stream = connect(&b);
    // a visitor gets the first one only when the receiver has put up a second one
    until(&mut stream, b'P');
    g.draws.store(false, Ordering::Relaxed);
    let is_over = Arc::new(AtomicBool::new(false));
    let (goes, ends) = (g.clone(), is_over.clone());
    let receiver = std::thread::spawn(move || {
        for n in 0u8.. {
            if ends.load(Ordering::Relaxed) {
                break;
            }
            goes.paint(PICTURE, 40 + n % 100);
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let all = of_kind(&mut stream, b'P', Instant::now() + TIME);
    is_over.store(true, Ordering::Relaxed);
    receiver.join().unwrap();
    all.iter().filter(|(top, _)| *top == 0).count() as f32 / TIME.as_secs_f32()
}

#[test]
fn a_receiver_that_draws_into_one_place_is_seen_moving() {
    let rate = seen_in_one_place("place", |b| {
        Box::new(super::link::cable(b, "/screen/live", OURS))
    });
    assert!(rate >= 4.0, "{rate} a second");
}

/// A visitor has less of the processor, but does not wait for the display's word either
#[test]
fn a_visitor_sees_it_moving_too() {
    let rate = seen_in_one_place("place-visit", |b| Box::new(stream(b, VIDEO, OURS)));
    assert!(rate >= 2.0, "{rate} a second");
}

/// Something moves in the panels all the time: they come twice a second, five times after a press of a button, and the picture goes on
#[test]
fn panels_that_always_move_leave_room() {
    let g = Arc::new(Goggles::new("moves"));
    g.all
        .write("sys/class/input/event0/device/name", b"gpio_keys\n");
    g.all.write("dev/input/event0", b"");
    let b = visited(&g, |_| {});
    let mut cable = super::link::cable(&b, "/screen/live", OURS);
    until(&mut cable, b'O');
    let is_over = Arc::new(AtomicBool::new(false));
    let (goes, ends) = (g.clone(), is_over.clone());
    let home = std::thread::spawn(move || {
        for n in (0..=255u8).cycle() {
            if ends.load(Ordering::Relaxed) {
                break;
            }
            goes.menus(100 + n % 100);
            goes.paint(PICTURE, 40 + n % 100);
            goes.draws_menus();
            std::thread::sleep(Duration::from_millis(20));
        }
    });
    let mut count = |presses: bool| {
        let (mut panels, mut pictures) = (0, 0);
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(3) {
            if presses {
                let mut event = [0; 24];
                event[16] = 1;
                let file = g.all.path("dev/input/event0");
                let mut file = fs::File::options().append(true).open(file).unwrap();
                file.write_all(&event).unwrap();
            }
            match next(&mut cable).unwrap() {
                (b'O', data) if data[4..6] == [0, 0] => panels += 1,
                (b'P', data) if data[4..6] == [0, 0] => pictures += 1,
                _ => {}
            }
        }
        (panels, pictures)
    };
    let (calm, pressed) = (count(false), count(true));
    is_over.store(true, Ordering::Relaxed);
    home.join().unwrap();
    assert!((3..=7).contains(&calm.0) && calm.1 >= 9, "{calm:?}");
    assert!(
        (9..=17).contains(&pressed.0) && pressed.1 >= 9,
        "{pressed:?}, {calm:?}"
    );
}

/// DJI's drone is armed and no receiver runs: the display says when something was drawn, so it is not looked at all the time
#[test]
fn with_djis_drone_armed_nothing_is_made_that_was_not_drawn() {
    let g = Goggles::new("armed");
    g.draws.store(false, Ordering::Relaxed);
    g.layer(OTHER);
    fs::remove_dir_all(g.all.path("data/tinkerglass/run/analog")).unwrap();
    g.dji("linked=1\narmed=1\nlost=0\nlosses=1");
    let b = visited(&g, |c| c.look = Duration::from_millis(100));
    let mut cable = super::link::cable(&b, "/screen/live", OURS);
    until(&mut cable, b'P');
    std::thread::sleep(Duration::from_millis(500));
    let (begun, mut light, mut first) = (Instant::now(), 0, 0);
    while begun.elapsed() < Duration::from_secs(4) {
        light = (light + 40) % 200;
        g.paint(PICTURE, 40 + light);
        let (kind, strip) = next(&mut cable).unwrap();
        first += usize::from(kind == b'P' && strip[4..6] == [0, 0]);
    }
    // it looks once a second all the same
    assert!((1..=6).contains(&first), "{first}");
}

/// The receiver's video, where the sharing service lets it go: nothing small beside it but what lies over it
#[test]
fn over_the_receivers_video_come_only_the_panels() {
    use crate::testing::{both, Studio};
    use plugin_share::rules::Mode;
    let g = Goggles::new("laid");
    let studio = Arc::new(Studio::default());
    let share = g.all.shares(g.all.path(""), studio);
    g.all.set_all(both(Mode::Password, Mode::Password));
    g.put(
        "proc/meminfo",
        "MemAvailable: 60000 kB
",
    );
    g.put(
        "sys/devices/platform/soc/f8100000.apb/f8046000.omc/temp0",
        "54000
",
    );
    g.put(
        "data/tinkerglass/run/share/bench",
        "this-start analog feed 160
",
    );
    // where Analog itself notes it
    fs::remove_dir_all(g.all.path("data/tinkerglass/run/analog")).unwrap();
    g.put("data/tinkerglass/data/analog/radio", "this-start\n");
    let source = g.all.feeds();
    let b = visited(&g, |c| {
        c.share = share;
        c.look = Duration::from_millis(30);
    });
    let mut cable = super::link::cable(&b, "/screen/film", OURS);
    let is_over = Arc::new(AtomicBool::new(false));
    let ends = is_over.clone();
    let video = std::thread::spawn(move || {
        while !ends.load(Ordering::Relaxed) {
            super::link::send_feed(&source, "feed");
            std::thread::sleep(Duration::from_millis(30));
        }
    });
    let said = until(&mut cable, b'S');
    assert_eq!(said[4], 2, "something comes over it");
    until(&mut cable, b'O');
    // the page is told, but not while its panels cannot be shown: nobody presses what he does not see
    let page = |stream: &mut UnixStream| String::from_utf8(until(stream, b'N')).unwrap();
    g.put("data/tinkerglass/run/home/shown", "7");
    assert_eq!(page(&mut cable), "7");
    g.put(MIXED, "");
    assert_eq!(until(&mut cable, b'O').len(), 6);
    assert_eq!(page(&mut cable), "");
    fs::remove_file(g.all.path(MIXED)).unwrap();
    assert!(until(&mut cable, b'O').len() > 6);
    assert_eq!(page(&mut cable), "7");
    // the panels are all there: from now on only the video, and a panel that is drawn anew
    let kinds = |stream: &mut UnixStream, time: u64| {
        let begun = Instant::now();
        let mut all = vec![];
        while begun.elapsed() < Duration::from_millis(time) {
            all.push(next(stream).unwrap().0);
        }
        all
    };
    kinds(&mut cable, 500);
    let rest = kinds(&mut cable, 1500);
    let text = String::from_utf8_lossy(&rest);
    assert!(text.contains('V') && !text.contains(['P', 'O']), "{text}");
    g.menus(90);
    g.draws_menus();
    let begun = Instant::now();
    until(&mut cable, b'O');
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "{:?}",
        begun.elapsed()
    );
    // also when its own drone flies
    g.put("data/tinkerglass/data/analog/flying", "");
    g.says("signal=3\n", "signal=3\narmed=1\n");
    kinds(&mut cable, 1500);
    g.menus(120);
    g.draws_menus();
    let begun = Instant::now();
    assert!(until(&mut cable, b'O').len() > 6);
    assert!(
        begun.elapsed() < Duration::from_millis(500),
        "{:?}",
        begun.elapsed()
    );
    // who wants only the receiver's picture gets nothing over it
    let mut alone = super::link::cable(&b, "/screen/feed", OURS);
    assert_eq!(until(&mut alone, b'S')[4], 1);
    let rest = kinds(&mut alone, 1000);
    assert!(rest.contains(&b'V') && !rest.contains(&b'O'));
    is_over.store(true, Ordering::Relaxed);
    video.join().unwrap();
}

/// The next one of this kind, without its letter.
fn until(stream: &mut impl Read, wanted: u8) -> Vec<u8> {
    let begun = Instant::now();
    while let Some((kind, data)) = next(stream) {
        if kind == wanted {
            return data;
        }
        assert!(begun.elapsed() < SOON, "no {}", wanted as char);
    }
    panic!("it has ended");
}

#[test]
fn nothing_comes_from_any_other_screen() {
    for (what, change) in OTHERS {
        let g = Goggles::new("never");
        change(&g);
        let b = visited(&g, |_| {});
        // first without the body: one that comes would go on for ever
        let head = b.as_guest("HEAD /video/live", OURS);
        assert_eq!(head.status(), "503", "{what}");
        let got = b.as_guest(VIDEO, OURS);
        assert_eq!((got.status(), &*got.body()), ("503", "No video"), "{what}");
    }
}

#[test]
fn every_change_ends_it_at_once() {
    for (what, change) in OTHERS {
        let g = Goggles::new("ends");
        // the display's own watch, not the regular look
        let b = visited(&g, |c| c.look = SOON);
        let mut video = stream(&b, VIDEO, OURS);
        let known = picture(&mut video);
        change(&g);
        g.paint(CAMERA, 235);
        g.shows(CAMERA);
        let begun = Instant::now();
        while let Some(last) = strip(&mut video) {
            assert!(known.contains(&last), "{what}");
        }
        assert!(begun.elapsed() < ENDS, "{what}: {:?}", begun.elapsed());
    }
}

#[test]
fn a_change_while_the_picture_is_read() {
    let g = Goggles::new("while");
    let b = visited(&g, |c| c.look = SOON);
    let mut video = stream(&b, VIDEO, OURS);
    picture(&mut video);
    g.holds_on();
    g.shows(SECOND);
    // it was sure, and has begun to read: now the camera gets the layer, and the same memory
    g.goes_on(|| {
        g.layer(OTHER);
        g.paint(SECOND, 235);
    });
    assert_eq!(strip(&mut video), None);
}

#[test]
fn a_change_at_any_moment() {
    let g = Goggles::new("moment");
    let b = visited(&g, |c| c.look = SOON);
    let camera = sent(&g, CAMERA);
    for turn in 0..12 {
        g.shows(PICTURE);
        g.layer(12);
        let mut video = stream(&b, VIDEO, OURS);
        picture(&mut video);
        // the receiver's own next picture is on its way meanwhile
        g.shows(SECOND);
        std::thread::sleep(Duration::from_millis(turn * 23));
        g.layer(OTHER);
        g.shows(CAMERA);
        while let Some(strip) = strip(&mut video) {
            assert!(!camera.contains(&strip), "turn {turn}");
        }
    }
}

/// The picture at this place, as it would be sent.
fn sent(g: &Goggles, at: u64) -> Vec<Vec<u8>> {
    let mut panel = tg_panel::Panel::open(&g.all.path("")).unwrap();
    g.shows(at);
    let picture = panel.video().unwrap();
    let jpeg = tg_panel::jpeg::Jpeg::new(75);
    let strips = picture.strips.iter().enumerate().map(|(i, strip)| {
        let rows = tg_panel::STRIP.min(picture.h - i * tg_panel::STRIP);
        let place = [picture.w, picture.h, i * tg_panel::STRIP].map(|n| (n as u16).to_le_bytes());
        [place.concat(), jpeg.file(strip, picture.w, rows)].concat()
    });
    strips.collect()
}

#[test]
fn an_armed_drone_ends_it_and_a_visitor_is_not_told() {
    let g = Goggles::new("armed");
    let b = visited(&g, |_| {});
    let mut video = stream(&b, VIDEO, OURS);
    picture(&mut video);
    for says in ["linked=0\narmed=1\nlost=0", "linked=1\narmed=0\nlost=0"] {
        g.dji(says);
        while strip(&mut video).is_some() {}
        let got = b.as_guest(VIDEO, OURS);
        assert_eq!((got.status(), &*got.body()), ("503", "No video"));
        g.dji("linked=0\narmed=0\nlost=0");
        video = stream(&b, VIDEO, OURS);
    }
}

#[test]
fn who_is_in_goes_before_visitors() {
    let g = Goggles::new("limit");
    let b = visited(&g, |_| {});
    let screen = || stream(&b, "GET /screen/live", &format!("{LOGIN}{OURS}"));
    let mut visitors: Vec<_> = (0..VISITORS).map(|_| stream(&b, VIDEO, OURS)).collect();
    let full = || b.as_guest(VIDEO, OURS).status().to_string();
    assert_eq!(full(), "503");
    // the third of all: nobody has to go
    let mut inside = vec![screen()];
    visitors.iter_mut().for_each(|v| drop(picture(v)));
    // one visitor for each more
    inside.push(screen());
    inside.push(screen());
    let ends = |v: &mut TcpStream| while strip(v).is_some() {};
    visitors.iter_mut().for_each(ends);
    assert_eq!(full(), "503");
    let more = b.ask("GET /screen/live", OURS);
    assert_eq!(more.status(), "503");
    assert!(more.body().starts_with("Viewer limit"));
    assert!(next(&mut inside[0]).is_some());
}

#[test]
fn a_visitor_is_not_pushed_out() {
    let g = Goggles::new("pushed");
    let b = visited(&g, |_| {});
    let mut visitors: Vec<_> = (0..VISITORS).map(|_| stream(&b, VIDEO, OURS)).collect();
    for video in &mut visitors {
        picture(video);
    }
    let _full = strangers(&b, 2 * PLACES);
    assert_eq!(b.get("/").status(), "200");
    // signs of life go on, as long as nothing moves in the picture
    for video in &mut visitors {
        for _ in 0..3 {
            assert!(next(video).is_some());
        }
    }
}

#[test]
fn the_end_of_the_server_is_the_end_of_the_video() {
    let g = Goggles::new("end");
    let mut b = visited(&g, |_| {});
    let mut video = stream(&b, VIDEO, OURS);
    picture(&mut video);
    // so ends every change of a setting, too
    b.server.end();
    while strip(&mut video).is_some() {}
}

#[test]
fn a_trusted_network_and_the_cable_have_the_whole_page() {
    let g = Goggles::new("trusted");
    let b = visited(&g, |_| {});
    let page = over_cable(&b, "GET /", BY_ADB, "");
    assert!(page.status() == "200" && page.body().contains("home.js"));
    let b = trusting("t-video", |c| c.video = true);
    assert!(b.as_guest("GET /", "").body().contains("home.js"));
    b.all.write("wifi", b"");
    assert!(b.as_guest("GET /", "").body().contains("video.js"));
}

#[test]
fn a_visitor_who_talks_or_comes_and_goes_does_not_keep_it_busy() {
    let g = Goggles::new("talks");
    let b = visited(&g, |_| {});
    let mut video = stream(&b, VIDEO, OURS);
    picture(&mut video);
    video.write_all(b"x").unwrap();
    while strip(&mut video).is_some() {}
    b.hears(Event::Watched(0));
    // it was only just ended, and is not begun at once
    assert!(once(&b, VIDEO, OURS).1.starts_with("HTTP/1.1 503"));
    picture(&mut stream(&b, VIDEO, OURS));
}
