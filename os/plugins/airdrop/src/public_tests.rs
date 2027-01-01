//! What somebody without a login gets, with nothing open, one picture, or both; and what the page "Streaming" is told.

use plugin_share::rules::Mode::{self, Off, Open, Password};

use super::link::{begin, bench, by_link, key, open, over, send_feed, soon, status, OURS};
use super::*;
use crate::serve::{Line, VIEWER};
use crate::testing::{both, word};

const VIEW: &str = "/watch/goggles-view";
const FEED: &str = "/watch/drone-view";
/// All that opens something while a picture is open, or could tell of one.
const PATHS: [&str; 26] = [
    "/",
    "/x",
    "/watch",
    "/watch/",
    "/watch/x",
    VIEW,
    FEED,
    "/watch/goggles-view/film",
    "/watch/drone-view/film",
    "/live.mp4",
    "/feed.mp4",
    "/public.js",
    "/share.js",
    "/video.js",
    "/film.js",
    "/icons.js",
    "/video/live",
    "/video/film",
    "/streaming",
    "/streaming.js",
    "/settings",
    "/settings/ask",
    "/screen/film",
    "/screen/feed",
    "/live/link",
    "/favicon.ico",
];

pub fn with(view: Mode, feed: Mode) -> Bench {
    let (b, _studio) = bench(Password);
    set(&b, view, feed);
    b
}

/// The same, and the drone's picture comes, too.
pub fn with_feed(view: Mode, feed: Mode) -> (Bench, plugin_share::source::Source) {
    let (b, _studio) = bench(Password);
    let source = b.all.feeds();
    source.ready();
    set(&b, view, feed);
    // it is asked now and then
    std::thread::sleep(6 * LOOK);
    (b, source)
}

/// And waits until it counts.
fn set(b: &Bench, view: Mode, feed: Mode) {
    b.all.set_all(both(view, feed));
    std::thread::sleep(6 * LOOK);
}

/// Everything that comes for this path, but for the server's own port.
fn whole(b: &Bench, path: &str) -> (String, String) {
    let got = b.as_guest(&format!("HEAD {path}"), OURS);
    let page = match got.status() {
        // it goes on for ever
        "200" if path.ends_with("/film") || path.ends_with(".mp4") => String::new(),
        _ => b.as_guest(&format!("GET {path}"), OURS).body(),
    };
    (got.0, page)
}

/// Who asks cannot tell a closed picture from one that does not exist.
#[test]
fn what_is_closed_is_as_if_it_were_not_there() {
    let all = |view, feed| {
        let b = with(view, feed);
        PATHS.map(|path| whole(&b, path))
    };
    let nothing = all(Off, Off);
    assert_eq!(nothing[0].1, nothing[1].1, "only the login");
    assert!(nothing
        .iter()
        .all(|(head, _)| head.contains(" 401 ") || head.contains(" 405 ")));
    for (view, feed) in [
        (Password, Off),
        (Off, Password),
        (Password, Password),
        // the view is never open
        (Open, Off),
        (Open, Password),
    ] {
        assert!(all(view, feed) == nothing, "{view:?} {feed:?}");
    }
    let open = all(Off, Open);
    assert!(open == all(Password, Open) && open == all(Open, Open));
    // nor while the other one is open
    let b = with(Password, Open);
    let unknown = whole(&b, "/x");
    for path in [VIEW, "/watch/goggles-view/film", "/live.mp4"] {
        assert!(whole(&b, path) == unknown, "{path}");
    }
}

#[test]
fn a_card_for_each_open_picture_and_nothing_else() {
    for (view, feed) in [(Password, Open), (Open, Open)] {
        let (b, _source) = with_feed(view, feed);
        let page = b.as_guest("GET /", "");
        assert_eq!(page.status(), "200");
        let page = page.body();
        for (is_open, all) in [
            (false, ["Goggles view", VIEW, "\"/live.mp4\""]),
            (true, ["Drone view", FEED, "\"/feed.mp4\""]),
        ] {
            for one in all {
                assert_eq!(page.contains(one), is_open, "{one}");
            }
        }
        assert!(page.contains("href=\"/login\""));
        for secret in [
            "Mia",
            "attic",
            "goggles-4a1f",
            "127.0.0.1",
            "Settings",
            "Recordings",
            "Logs",
            "Version",
            "token",
            "Wi-Fi",
            "http:",
            &word(1),
            &word(51),
        ] {
            assert!(!page.contains(secret), "{secret}");
        }
    }
}

#[test]
fn without_a_login_these_paths_answer_and_no_other() {
    let b = with(Open, Open);
    let answers = |path: &&str| b.as_guest(&format!("HEAD {path}"), OURS).status() != "401";
    let open: Vec<_> = PATHS.into_iter().filter(answers).collect();
    assert_eq!(
        open,
        [
            "/",
            "/watch",
            FEED,
            "/watch/drone-view/film",
            "/feed.mp4",
            "/public.js",
            "/share.js",
            "/video.js",
            "/film.js",
            "/icons.js",
            // it takes only a POST
            "/settings/ask",
            "/favicon.ico",
        ]
    );
    assert_eq!(status(&b, "HEAD /settings/ask", OURS), "405");
    let post = |body: &str| {
        let more = format!("{OURS}Content-Length: {}\r\n\r\n{body}", body.len());
        let head = format!("POST /settings/ask HTTP/1.1\r\nHost: {}\r\n{more}", b.at());
        rest(b.send(&head)).status().to_string()
    };
    assert_eq!([post("\nstreams"), post("\nend\n1")], ["401", "401"]);
    // another site's page
    assert_eq!(status(&b, "GET /watch/drone-view/film", ""), "401");
}

#[test]
fn each_page_shows_its_own_picture() {
    let (b, studio) = bench(Password);
    let source = b.all.feeds();
    set(&b, Password, Open);
    let known = format!("{LOGIN}{OURS}");
    let mut view = soon(&b, "/watch/goggles-view/film", &known);
    let mut feed = soon(&b, "/watch/drone-view/film", OURS);
    studio.send(&key("whole"));
    send_feed(&source, "alone");
    let got = [
        link::gets(&mut view, "whole"),
        link::gets(&mut feed, "alone"),
    ];
    let has = |all: &[u8], what: &[u8]| all.windows(what.len()).any(|w| w == what);
    assert!(!has(&got[0], b"alone") && !has(&got[1], b"whole"));
    assert!(b
        .as_guest(&format!("GET {FEED}"), "")
        .body()
        .contains("data-film=\"/watch/drone-view/film\""));
    // closed: who watches goes, and the other one stays
    set(&b, Off, Open);
    over(view);
    send_feed(&source, "still");
    link::gets(&mut feed, "still");
}

/// Neither which receiver runs nor whose drone is there.
#[test]
fn why_there_is_no_video_is_not_for_everybody() {
    let b = with(Password, Open);
    for (file, text) in [
        ("data/tinkerglass/run/fpvos/radio", "this-start\n"),
        (
            "data/tinkerglass/run/radio/dji",
            "boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nlosses=1\n",
        ),
    ] {
        b.all.write(file, text.as_bytes());
        std::thread::sleep(6 * LOOK);
        for path in [
            "/feed.mp4",
            "/watch/drone-view/film",
            &format!("/live/{}.mp4", word(51)),
        ] {
            let got = b.as_guest(&format!("GET {path}"), OURS);
            assert_eq!(
                (got.status(), got.body().trim()),
                ("503", "No video"),
                "{path}"
            );
        }
    }
}

#[test]
fn a_wrong_or_old_link_says_the_same_whatever_is_open() {
    let ask = |view, feed| {
        let b = with(view, feed);
        [by_link(7), "/live/x.mp4".into()].map(|path| b.as_guest(&format!("GET {path}"), "").body())
    };
    let first = ask(Off, Off);
    assert!(first[0].starts_with("Wrong or old link"));
    for (view, feed) in [(Password, Off), (Open, Open), (Off, Password)] {
        assert_eq!(ask(view, feed), first);
    }
}

/// The links are the sharing service's: another word after a restart, or the same when it lasts.
#[test]
fn after_a_restart_only_the_link_of_now_opens() {
    let (mut b, _studio) = bench(Password);
    let lasting = open(&b, &by_link(1), LOGIN);
    b.server.end();
    over(lasting);
    let again = |b: &mut Bench| {
        let mut config = config(&b.all, Ipv4Addr::LOCALHOST);
        config.card.root = Some(b.all.path(""));
        config.share = b.all.shares(b.all.path(""), Arc::new(Studio::default()));
        b.server = started(config).unwrap();
    };
    again(&mut b);
    drop(soon(&b, &by_link(1), LOGIN));
    again(&mut b);
    b.all.set(Password, 2);
    drop(soon(&b, &by_link(2), LOGIN));
    assert_eq!(status(&b, &format!("GET {}", by_link(1)), ""), "403");
}

/// Nobody logs in over USB: there it is the whole page, whatever is open.
#[test]
fn over_usb_everything_is_there() {
    let b = with(Open, Off);
    let page = over_cable(&b, "GET /", BY_ADB, "");
    assert!(page.status() == "200" && page.body().contains("href=\"/streaming\""));
    let page = over_cable(&b, "GET /streaming", BY_ADB, "");
    assert!(page.body().contains("/streaming.js") && page.body().contains("data-token"));
    assert_eq!(b.get("/streaming").status(), "200");
}

// ---- the page "Streaming" ----

fn token(page: &str) -> &str {
    let from = page.split("data-token=\"").nth(1).unwrap();
    from.split('"').next().unwrap()
}

fn tell(b: &Bench, token: &str, body: &str) -> Got {
    let head = format!(
        "POST /settings/ask HTTP/1.1\r\nHost: {}\r\n{LOGIN}X-Goggles: {token}\r\nContent-Length: {}\r\n\r\n{body}",
        b.at(),
        body.len()
    );
    rest(b.send(&head))
}

/// What Home is told, once it is so.
fn shared(b: &Bench, is_so: impl Fn(&[Line]) -> bool) -> Vec<Line> {
    loop {
        match b.server.events.recv_timeout(SOON).unwrap() {
            Event::Shared(all) if is_so(&all) => return all,
            _ => {}
        }
    }
}

/// The goggles' page "Streaming" ends a viewer, too.
#[test]
fn the_goggles_end_a_viewer() {
    let (b, studio) = bench(Password);
    let page = soon(&b, "/watch/goggles-view/film", &format!("{LOGIN}{OURS}"));
    studio.send(&key("one"));
    let is_there = |all: &[Line]| all.iter().any(|l| l.id.starts_with(VIEWER));
    let all = shared(&b, is_there);
    let n = all.iter().find_map(|l| l.id.strip_prefix(VIEWER)).unwrap();
    b.server.ends(n.parse().unwrap());
    over(page);
    shared(&b, |all| !is_there(all));
}

#[test]
fn it_lists_who_watches_and_ends_one() {
    let (b, studio) = bench(Password);
    let source = b.all.feeds();
    set(&b, Password, Password);
    let known = format!("{LOGIN}{OURS}");
    let token = token(&b.get("/streaming").body()).to_string();
    let now = || tell(&b, &token, "\nstreams").body();
    assert!(now().contains("\"may_end\":true"));
    let mut player = soon(&b, &format!("/live/{}.mp4", word(51)), "");
    let page = soon(&b, "/watch/goggles-view/film", &known);
    studio.send(&key("one"));
    send_feed(&source, "two");
    link::gets(&mut player, "two");
    let said = now();
    assert!(
        said.contains("\"id\":\"view\",\"mode\":\"With password\"")
            && said.contains("\"id\":\"feed\",\"mode\":\"With password\""),
        "{said}"
    );
    assert!(
        said.contains(&format!("\"link\":\"/live/{}.mp4\"", word(51))),
        "{said}"
    );
    assert_eq!(said.matches("\"from\":\"127.0.0.1\"").count(), 2, "{said}");
    let of = |said: &str, kind: &str| {
        let at = said.find(&format!("\"kind\":\"{kind}\""))?;
        let n = said[..at].rsplit("\"n\":").next()?.split(',').next()?;
        n.parse::<u32>().ok()
    };
    let n = of(&said, "Browser").unwrap();
    assert!(
        of(&said, "Player").is_some_and(|other| other != n),
        "{said}"
    );
    // Home gets the same, for its page
    let lines = shared(&b, |all| all.iter().any(|l| l.id == format!("viewer.{n}")));
    let told = |id: &str| lines.iter().find(|l| l.id == id).unwrap();
    assert_eq!(told("state-view").state, "1 viewer");
    let mine = told(&format!("viewer.{n}"));
    assert_eq!(
        (mine.label, &*mine.state, &*mine.value),
        ("Browser", "Goggles view, 127.0.0.1", "< 1 min")
    );
    // not without the word that is in our pages
    assert_eq!(tell(&b, "", &format!("\nend\n{n}")).status(), "409");
    assert_eq!(tell(&b, &token, "\nend\nx").status(), "400");
    assert_eq!(tell(&b, &token, &format!("\nend\n{n}")).status(), "200");
    over(page);
    let said = now();
    assert!(
        of(&said, "Browser").is_none() && of(&said, "Player").is_some(),
        "{said}"
    );
    // its page asks again by itself, and is told; another picture is not meant
    let ended = begin(&b, "/watch/goggles-view/film", &known).1;
    assert!(ended.starts_with("HTTP/1.1 503"), "{ended}");
    assert_eq!(
        b.as_guest("GET /watch/goggles-view/film", &known).body(),
        "Ended"
    );
    send_feed(&source, "six");
    link::gets(&mut player, "six");
}

/// A guest of a trusted network would keep a link when it goes.
#[test]
fn a_guest_gets_no_link() {
    let b = trusting("guest-streams", |_| {});
    let page = b.as_guest("GET /streaming", "").body();
    let body = "\nstreams";
    let head = format!(
        "POST /settings/ask HTTP/1.1\r\nHost: {}\r\nX-Goggles: {}\r\nContent-Length: {}\r\n\r\n{body}",
        b.at(),
        token(&page),
        body.len()
    );
    let said = rest(b.send(&head)).body();
    assert!(
        said.contains("\"state\":\"Password needed\"") && !said.contains("abcdefghjk"),
        "{said}"
    );
}

/// Nor does it end somebody without the password typed for it, or choose a TV: Home is told that it is a guest. Over the cable everything
/// goes.
#[test]
fn a_guest_ends_nobody_and_is_a_guest_for_home() {
    let b = trusting("e", |_| {});
    let token = token(&b.as_guest("GET /streaming", "").body()).to_string();
    let words = |login: &str, body: &str| {
        format!(
            "POST /settings/ask HTTP/1.1\r\nHost: {}\r\n{login}X-Goggles: {token}\r\nContent-Length: {}\r\n\r\n{body}",
            b.at(),
            body.len()
        )
    };
    let guest = |body: &str| rest(b.send(&words("", body)));
    let known = |body: &str| rest(b.send(&words(LOGIN, body)));
    let page = soon(&b, "/watch/goggles-view/film", &format!("{LOGIN}{OURS}"));
    let said = known("\nstreams").body();
    assert!(said.contains("\"may_end\":true"), "{said}");
    let n = said.split("\"n\":").nth(1).unwrap().split(',').next();
    let n = n.unwrap();
    let end = format!("\nend\n{n}");
    let is_there = || known("\nstreams").body().contains("\"kind\":\"Browser\"");
    // how many, and what: not from where. Nor with the password, which is for one change
    for asks in ["\nstreams", "made up:1\nstreams"] {
        let said = guest(asks).body();
        assert!(
            said.contains("\"may_end\":false") && said.contains("\"viewers\":1"),
            "{said}"
        );
        assert!(
            said.contains("\"kind\":\"Browser\"") && said.contains("\"picture\":\"Goggles view\""),
            "{said}"
        );
        assert!(
            !said.contains("\"from\"") && !said.contains("127.0.0.1"),
            "{said}"
        );
    }
    assert!(known("\nstreams").body().contains("\"from\":\"127.0.0.1\""));
    let refused = guest(&end);
    assert_eq!(
        (refused.status(), &*refused.body()),
        ("409", "Log in to change")
    );
    for (password, why) in [
        ("made up:2\n", "Wrong password"),
        ("made up:1\nkept\n", "Password required"),
    ] {
        assert_eq!(guest(&format!("{password}end\n{n}")).body(), why);
    }
    assert!(is_there());
    assert_eq!(known(&end).status(), "200");
    assert!(!is_there());
    over(page);

    // with it he does, and the answer is a guest's
    let page = soon(&b, "/watch/goggles-view/film", &format!("{LOGIN}{OURS}"));
    let said = known("\nstreams").body();
    let n = said.split("\"n\":").nth(1).unwrap().split(',').next();
    let other = soon(&b, "/watch/goggles-view/film", &format!("{LOGIN}{OURS}"));
    let said = guest(&format!("made up:1\nend\n{}", n.unwrap())).body();
    assert!(
        said.contains("\"may_end\":false") && said.contains("\"viewers\":1"),
        "{said}"
    );
    assert!(
        !said.contains("\"from\"") && !said.contains("127.0.0.1"),
        "{said}"
    );
    over(page);
    drop(other);

    let asks = "\nservice\nairplaytv";
    let door = b.all.path("data/tinkerglass/run/home/web.sock");
    let told = |ask: &dyn Fn()| {
        let asked = home(&b.all, "{}");
        ask();
        std::fs::remove_file(&door).unwrap();
        asked.join().unwrap()
    };
    let of_guest = told(&|| assert_eq!(guest(asks).status(), "200"));
    assert_eq!(of_guest, "change\nguest\nservice\nairplaytv");
    let of_known = told(&|| assert_eq!(known(asks).status(), "200"));
    assert_eq!(of_known, "sure\nservice\nairplaytv");
}

/// Each small piece goes out at once.
#[test]
fn a_viewer_does_not_wait_for_the_end_of_a_packet() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    assert!(!stream.nodelay().unwrap());
    crate::serve::at_once(&stream).unwrap();
    assert!(stream.nodelay().unwrap());
}

/// Open or not: nobody is offered a picture that does not come. The page "Streaming" says why, in a word or two.
#[test]
fn a_picture_that_is_not_there_is_not_offered() {
    let b = with(Password, Open);
    let source = b.all.feeds();
    source.end("Starting: measures the receiver first");
    std::thread::sleep(6 * LOOK);
    let public = || b.as_guest("GET /", "").body();
    let private = || b.get("/watch").body();
    for page in [public(), private()] {
        assert!(
            !page.contains("Drone view") && !page.contains("Starting"),
            "{page}"
        );
    }
    assert!(private().contains("Goggles view"));
    let token = token(&b.get("/streaming").body()).to_string();
    let said = tell(&b, &token, "\nstreams").body();
    assert!(said.contains("\"state\":\"Starting\""), "{said}");
    source.ready();
    std::thread::sleep(12 * LOOK);
    assert!(public().contains("Drone view") && private().contains("Drone view"));
    // no picture at all: no words either, and the way to log in
    b.all.write(
        "data/tinkerglass/run/radio/dji",
        b"boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nlosses=1\n",
    );
    std::thread::sleep(6 * LOOK);
    let page = public();
    assert!(
        !page.contains("<section") && !page.contains("No video") && page.contains("Log in"),
        "{page}"
    );
}
