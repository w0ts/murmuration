//! A guest: in a trusted network, without a login. The drone's video is for him when it is shared, the goggles view with its menus never.

use plugin_share::rules::Mode::{Off, Open, Password};
use plugin_share::source::Source;

use super::link::{begin, by_link, cable, gets, key, open, over, send_feed, soon, status, OURS};
use super::*;
use crate::testing::both;

fn bench(name: &str, change: impl FnOnce(&mut Config)) -> (Bench, Arc<Studio>, Source) {
    let (studio, all) = (Arc::new(Studio::default()), Folder::new(name));
    quiet(&all);
    all.write("wifi", HOME.as_bytes());
    let mut config = config(&all, Ipv4Addr::LOCALHOST);
    config.share = all.shares(all.path(""), studio.clone());
    config.card.root = Some(all.path(""));
    config.trusted = Some(Trusted {
        socket: wifi(&all),
        network: Some(1),
    });
    change(&mut config);
    let source = all.feeds();
    source.ready();
    all.set_all(both(Password, Password));
    let server = started(config).unwrap();
    std::thread::sleep(6 * LOOK);
    (Bench { server, all }, studio, source)
}

#[test]
fn a_guest_gets_the_drone_view_where_the_goggles_view_would_be() {
    let (b, studio, source) = bench("guest", |_| {});
    let known = format!("{LOGIN}{OURS}");
    let mut own = soon(&b, "/screen/film", &known);
    let mut guest = soon(&b, "/screen/film", OURS);
    studio.send(&key("menus"));
    send_feed(&source, "drone");
    gets(&mut own, "menus");
    let got = gets(&mut guest, "drone");
    assert!(!got.windows(5).any(|w| w == b"menus"));
    // nor by another way
    for path in ["/watch/goggles-view/film", "/screen/live"] {
        let got = b.as_guest(&format!("GET {path}"), OURS);
        assert_eq!((got.status(), &*got.body()), ("503", "Password needed"));
    }
    for path in ["/live.mp4".into(), by_link(1)] {
        assert_eq!(status(&b, &format!("GET {path}"), ""), "401", "{path}");
        drop(open(&b, &path, LOGIN));
    }
    // there is nothing to choose for him
    let button = "id=\"feed\"";
    assert!(!b.as_guest("GET /screen", "").body().contains(button));
    assert!(b.get("/screen").body().contains(button));
    // without the drone view he is not led to the other one, and coming again helps nothing
    b.all.set_all(both(Open, Off));
    over(guest);
    let head = begin(&b, "/screen/film", OURS).1;
    assert!(head.starts_with("HTTP/1.1 503"), "{head}");
    let got = b.as_guest("GET /screen/film", OURS);
    assert_eq!(got.body(), "Password needed");
    studio.send(&key("still"));
    gets(&mut own, "still");
}

/// Then there is no network at all: whoever has the cable sees all, and reads why nobody else does.
#[test]
fn without_a_password_only_the_cable_gets_in() {
    let (b, studio, _source) = bench("none", |c| (c.login, c.address) = (None, None));
    let mut own = cable(&b, "/screen/film", OURS);
    studio.send(&key("menus"));
    gets(&mut own, "menus");
    let page = over_cable(&b, "GET /streaming", BY_ADB, "").body();
    let token = page.split("data-token=\"").nth(1).unwrap();
    let token = token.split('"').next().unwrap();
    let asks = format!("{OURS}X-Goggles: {token}\r\nContent-Length: 8\r\n");
    let mut stream = UnixStream::connect(b.all.path("usb.sock")).unwrap();
    let head = format!("POST /settings/ask HTTP/1.1\r\nHost: {BY_ADB}\r\n{asks}\r\n\nstreams");
    stream.write_all(head.as_bytes()).unwrap();
    let mut said = String::new();
    stream.read_to_string(&mut said).unwrap();
    assert!(said.contains("\"password\":false"), "{said}");
    assert!(b.server.address.is_none());
}
