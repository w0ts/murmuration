//! What a visitor gets: a receiver's picture, and nothing else.

use super::*;
use crate::feed::tests::{Goggles, CAMERA, OTHER, OTHERS, PICTURE, SECOND};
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
        server: Server::start(config).unwrap(),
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
fn next(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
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
    let address = b.server.address.ip().to_string();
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
        let host = b.server.address;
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
    for path in ["/video.js", "/video/live", "/login"] {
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
    let port = b.server.address.port();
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
    let page = over_cable(&b, "GET /", CABLE, "");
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
