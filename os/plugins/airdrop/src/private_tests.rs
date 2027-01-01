//! The page for watching: with a login every picture that is not off, without one the public page; and what logging out takes away.

use plugin_share::rules::Mode::{self, Off, Open, Password};

use super::link::{bench, by_link, gets, key, open, over, send_feed, soon, status, OURS};
use super::public::with_feed;
use super::*;
use crate::testing::word;

const OUT: &str = "Cookie: goggles-out=1\r\n";
const ASKED: &str = "Cookie: a=b; goggles-out=2\r\n";

fn cards(page: &str) -> (usize, usize) {
    (
        page.matches(">Public<").count(),
        page.matches(">Private<").count(),
    )
}

#[test]
fn every_picture_that_is_not_off_with_its_mark() {
    let all: [(Mode, Mode, usize, usize); 6] = [
        (Off, Off, 0, 0),
        (Password, Off, 0, 1),
        (Off, Open, 1, 0),
        (Password, Open, 1, 1),
        // the view is never open
        (Open, Password, 0, 2),
        (Password, Password, 0, 2),
    ];
    for (view, feed, public, private) in all {
        let (b, _source) = with_feed(view, feed);
        let page = b.get("/watch");
        assert_eq!(page.status(), "200");
        let page = page.body();
        assert_eq!(cards(&page), (public, private), "{view:?} {feed:?}");
        for (mode, name, file, number) in [
            (
                if view == Open { Password } else { view },
                "Goggles view",
                "\"/live.mp4\"",
                1,
            ),
            (feed, "Drone view", "\"/feed.mp4\"", 51),
        ] {
            assert_eq!(page.contains(name), mode != Off, "{name}");
            // a private one has its link, an open one its plain address
            assert_eq!(
                page.contains(&format!("\"/live/{}.mp4\"", word(number))),
                mode == Password,
                "{name}"
            );
            assert_eq!(page.contains(file), mode == Open, "{name}");
        }
        // for watching, not for changing
        assert!(!page.contains("streaming.js") && !page.contains("data-token"));
    }
}

/// Neither the page, nor its programs, nor an answer.
#[test]
fn without_a_login_there_is_no_private_picture() {
    let (b, _source) = with_feed(Password, Open);
    let texts = [
        "/",
        "/watch",
        "/public.js",
        "/share.js",
        "/video.js",
        "/film.js",
        "/icons.js",
        "/watch/drone-view",
    ];
    for path in texts {
        let got = b.as_guest(&format!("GET {path}"), "");
        assert_eq!(got.status(), "200", "{path}");
        let (page, words) = (format!("{}{}", got.0, got.body()), [word(1), word(51)]);
        for secret in [
            "Private",
            "Goggles view",
            "goggles-view",
            "live.mp4",
            "/live/",
            &words[0],
            &words[1],
        ] {
            assert!(!page.contains(secret), "{secret} in {path}");
        }
    }
    assert_eq!(
        b.as_guest("GET /", "").body(),
        b.as_guest("GET /watch", "").body()
    );
    let (b, _source) = with_feed(Password, Password);
    let (nothing, _other) = with_feed(Off, Off);
    for path in ["/", "/watch", "/watch/drone-view"] {
        let ask = |b: &Bench| b.as_guest(&format!("GET {path}"), "").body();
        assert_eq!(ask(&b), ask(&nothing), "{path}");
    }
}

#[test]
fn a_guest_of_a_trusted_network_is_offered_no_view() {
    let b = trusting("guest-watch", |_| {});
    std::thread::sleep(6 * LOOK);
    let page = b.as_guest("GET /watch", "").body();
    assert!(
        cards(&page) == (0, 0) && !page.contains("live.mp4") && !page.contains(&word(1)),
        "{page}"
    );
    assert!(!page.contains("id=\"out\""), "nobody has logged in");
    let page = over_cable(&b, "GET /watch", BY_ADB, "").body();
    assert!(page.contains(&word(1)) && !page.contains("id=\"out\""));
}

#[test]
fn logged_out_the_private_pictures_stop_and_the_page_is_the_public_one() {
    let (b, studio) = bench(Password);
    let source = b.all.feeds();
    b.all.set_all(crate::testing::both(Password, Open));
    std::thread::sleep(6 * LOOK);
    assert!(b.get("/watch").body().contains("id=\"out\""));
    let ours = format!("{LOGIN}{OURS}");
    let mut private = soon(&b, "/watch/goggles-view/film", &ours);
    let screen = open(&b, "/screen/film", &ours);
    let feed = format!("/live/{}.mp4", word(51));
    let mut player = soon(&b, &feed, "");
    let linked = open(&b, &by_link(1), LOGIN);
    let mut public = soon(&b, "/watch/drone-view/film", OURS);
    let with_login = open(&b, "/live.mp4", LOGIN);
    studio.send(&key("one"));
    gets(&mut private, "one");
    // another site's page does not do it, nor who is not in
    assert_eq!(b.get("/logout").status(), "404");
    assert_eq!(b.as_guest("GET /logout", OURS).status(), "401");
    let out = b.ask("GET /logout", OURS);
    assert!(out.status() == "200" && out.header("Set-Cookie").starts_with("goggles-out=1;"));
    over(private);
    over(screen);
    over(with_login);
    over(linked);
    // it comes back by itself, with the same login
    for path in ["/live.mp4".into(), by_link(1)] {
        assert_eq!(status(&b, &format!("GET {path}"), LOGIN), "503");
    }
    // a link behind the same address is no login: it has nothing to do with it
    drop(open(&b, &feed, ""));
    // the browser goes on sending the login: it counts no more
    for path in [
        "/watch/goggles-view",
        "/watch/goggles-view/film",
        "/screen",
        "/settings",
        "/live/link",
        "/live.mp4",
        "/logout",
    ] {
        let got = b.ask(&format!("GET {path}"), &format!("{OURS}{OUT}"));
        assert_eq!(got.status(), "403", "{path}");
        // else the browser would ask for a login that nobody wanted
        assert!(
            !got.0.contains("WWW-Authenticate") && got.body().contains("href=\"/login\""),
            "{path}"
        );
    }
    let page = b.ask("GET /watch", OUT).body();
    assert_eq!(page, b.as_guest("GET /", "").body());
    // links and open pictures are not the browser's login
    send_feed(&source, "still");
    gets(&mut player, "still");
    gets(&mut public, "still");
}

/// The login that the browser still has must not be enough: it is refused once, and forgotten by the browser.
#[test]
fn after_logging_out_the_login_is_asked_again() {
    let (b, _source) = with_feed(Password, Off);
    let first = b.ask("GET /login", OUT);
    assert!(first.status() == "401" && first.0.contains("WWW-Authenticate: Basic"));
    assert!(first.header("Set-Cookie").starts_with("goggles-out=2;"));
    // it was no wrong one
    for _ in 0..4 {
        assert_eq!(b.ask("GET /login", OUT).status(), "401");
    }
    assert_eq!(b.ask("GET /watch", ASKED).status(), "403");
    assert_eq!(b.as_guest("GET /login", ASKED).status(), "401");
    let wrong = "Authorization: Basic bWlhOm1hZGUgdXA6Mg==\r\n";
    assert_eq!(
        b.as_guest("GET /login", &format!("{wrong}{ASKED}"))
            .status(),
        "401"
    );
    let again = b.ask("GET /login", ASKED);
    assert_eq!(
        (again.status(), again.header("Location")),
        ("303", "/watch")
    );
    assert!(again.header("Set-Cookie").contains("Max-Age=0"));
    assert_eq!(b.get("/watch").status(), "200");
}

/// Where nobody has to log in, there is nothing to log out of.
#[test]
fn the_cookie_opens_nothing_and_closes_no_trusted_network() {
    let (b, _source) = with_feed(Password, Password);
    for cookie in [
        "goggles-out=0",
        "goggles-out=2",
        "goggles-out=1",
        "goggles-out=",
    ] {
        let got = b.as_guest("GET /watch", &format!("Cookie: {cookie}\r\n"));
        assert!(["401", "403"].contains(&got.status()), "{cookie}");
    }
    assert_eq!(over_cable(&b, "GET /watch", BY_ADB, OUT).status(), "200");
}
