//! The Mac app: from the goggles' own memory, not from the card.

use super::*;

const APP: &str = "/mac-app/Murmuration-Screen-Mirroring.zip";

#[test]
fn the_app_comes_whole_and_as_a_file() {
    let b = Bench::new("app");
    assert_eq!(b.get(APP).status(), "404");
    assert!(b.get("/mac-app").body().contains("Not in this version"));
    // longer than one piece
    let bytes: Vec<u8> = (0..713_766u32).map(|n| (n % 251) as u8).collect();
    b.all.write("app.zip", &bytes);
    assert!(b
        .get("/mac-app")
        .body()
        .contains("download>Download</a> 0.8 MB"));
    let got = b.get(APP);
    assert_eq!(got.status(), "200");
    assert_eq!(got.header("Content-Length"), "713766");
    assert_eq!(got.header("Content-Type"), "application/zip");
    let name = "attachment; filename=\"Murmuration-Screen-Mirroring.zip\"";
    assert_eq!(got.header("Content-Disposition"), name);
    assert!(got.1 == bytes);
    let head = b.ask(&format!("HEAD {APP}"), "");
    assert_eq!((head.header("Content-Length"), head.1.len()), ("713766", 0));
    // for who may see the page, and nobody else
    assert_eq!(b.as_guest(&format!("GET {APP}"), "").status(), "401");
}

#[test]
fn it_needs_no_card() {
    let b = Bench::new("app-nocard");
    b.all.file("app.zip", BIG, 1_000_000_000);
    let running = b.begin(&format!("GET {APP}"), LOGIN);
    let from_card = b.begin("GET /f/big.MP4", LOGIN);
    b.hears(Event::Log(format!("GET big.MP4 0+{BIG}/{BIG} 127.0.0.1")));
    fs::rename(b.all.path("DCIM"), b.all.path("gone")).unwrap();
    b.hears(Event::Log("downloads stopped: 1. no card".into()));
    assert!((rest(from_card).1.len() as u64) < BIG);
    assert_eq!(rest(running).1.len() as u64, BIG);
}

#[test]
fn it_waits_while_a_drone_is_there() {
    let b = trusting("app-air", |_| {});
    b.all.write("app.zip", b"app");
    assert_eq!(b.get(APP).status(), "200");
    let linked = b"boot=this-start\npid=5\nlinked=1\narmed=0\nlost=0\nat=100000\n";
    b.all.write("data/tinkerglass/run/radio/dji", linked);
    let end = Instant::now() + SOON;
    while b.get(APP).status() == "200" {
        assert!(Instant::now() < end);
        std::thread::sleep(LOOK);
    }
    assert_eq!(b.get(APP).status(), "503");
    assert_eq!(b.get("/mac-app").status(), "200");
}
