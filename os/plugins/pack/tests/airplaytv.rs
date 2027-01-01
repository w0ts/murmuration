//! The goggles' picture on a TV, below the core. What a whole TV does is tested in the plugin itself.

mod bench;

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::thread;
use std::time::Duration;

use bench::Bench;
use tg_core::Phase;
use tg_plugin::Tone;

fn goggles(dir: &Path) {
    let free = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    fs::write(dir.join("group"), port.to_string()).unwrap();
}

fn name(parts: &[&str]) -> Vec<u8> {
    let mut all: Vec<u8> = vec![];
    for part in parts {
        all.push(part.len() as u8);
        all.extend(part.as_bytes());
    }
    all.push(0);
    all
}

fn record(name: &[u8], kind: u16, data: &[u8]) -> Vec<u8> {
    let head = [kind.to_be_bytes(), [0, 1], [0, 0], [0, 120]].concat();
    let long = (data.len() as u16).to_be_bytes();
    [name, &head, &long, data].concat()
}

/// As a TV tells the network about itself.
fn announcement(port: u16) -> Vec<u8> {
    let kind = name(&["_airplay", "_tcp", "local"]);
    let tv = name(&["Sofa", "_airplay", "_tcp", "local"]);
    let host = name(&["sofa", "local"]);
    let mut text: Vec<u8> = vec![];
    for one in ["deviceid=AA:01", "features=0x80,0x4000"] {
        text.push(one.len() as u8);
        text.extend(one.as_bytes());
    }
    [
        vec![0, 0, 0x84, 0, 0, 0, 0, 4, 0, 0, 0, 0],
        record(&kind, 12, &tv),
        record(&tv, 33, &[&[0; 4], &port.to_be_bytes()[..], &host].concat()),
        record(&tv, 16, &text),
        record(&host, 1, &Ipv4Addr::LOCALHOST.octets()),
    ]
    .concat()
}

/// It shows a code, and says that whatever is typed is wrong.
fn answer(stream: TcpStream) -> Option<()> {
    let mut from = BufReader::new(stream.try_clone().ok()?);
    let mut to = stream;
    loop {
        let (mut long, mut line) = (0, String::new());
        while line != "\r\n" {
            line.clear();
            if from.read_line(&mut line).ok()? == 0 {
                return None;
            }
            if let Some((_, value)) = line.split_once("Content-Length:") {
                long = value.trim().parse().ok()?;
            }
        }
        let mut body = vec![0; long];
        from.read_exact(&mut body).ok()?;
        // a pairing's message: its first step, or the one with the code
        let body = match body.windows(3).find(|w| w[..2] == [6, 1]) {
            Some([.., 1]) => [
                &[6, 1, 2, 2, 16][..],
                &[7; 16],
                &[3, 255],
                &[5; 255],
                &[3, 129],
                &[5; 129],
            ]
            .concat(),
            Some(_) => vec![6, 1, 4, 7, 1, 2],
            None => vec![],
        };
        let head = format!("RTSP/1.0 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
        to.write_all(&[head.as_bytes(), &body].concat()).ok()?;
    }
}

#[test]
fn a_tv_is_found_and_asks_for_its_code() {
    let mut b = Bench::new("tv-core", &["net", "airplaytv", "share"], goggles);
    b.on("airplaytv");
    let page = |b: &Bench| {
        b.core
            .view()
            .find(|v| v.id == "airplaytv")
            .unwrap()
            .page
            .clone()
    };
    // the state and the page are two messages, the page comes second
    b.until("ready", |b| {
        b.status("airplaytv").text == "Ready" && page(b).note.starts_with("No devices found")
    });
    let empty = page(&b);
    assert_eq!(empty.rows[1].value, "Anyone on the Same Network");
    // not a word from anybody: it may be the network, too
    b.until("nobody heard", |b| {
        b.status("airplaytv").text == "No devices found"
            && page(b).note.starts_with("No devices found. Wi-Fi may")
    });
    assert_eq!(
        b.status("airplaytv").tone,
        Tone::Quiet,
        "Home would announce it"
    );
    assert_eq!(page(&b).rows, empty.rows);
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer(stream));
        }
    });
    let group = fs::read_to_string(b.dir.join("group")).unwrap();
    let group = format!("127.0.0.1:{group}");
    let tv = UdpSocket::bind("127.0.0.1:0").unwrap();
    let rows = |b: &Bench| {
        b.core
            .view()
            .find(|v| v.id == "airplaytv")
            .unwrap()
            .page
            .rows
            .clone()
    };
    b.until("in the list", |b| {
        tv.send_to(&announcement(port), &group).unwrap();
        rows(b)[0].label == "Sofa"
    });
    // it became ours meanwhile: nobody is called. The last announcement is through by then
    thread::sleep(Duration::from_millis(500));
    let sofa = rows(&b)[0].id.clone();
    fs::write(b.dir.join("ours"), "").unwrap();
    assert!(b.core.press("airplaytv", &sofa));
    b.until("refused", |b| b.dir.join("refused").exists());
    assert_eq!(b.status("airplaytv").text, "Ready");
    assert!(b.core.press("airplaytv", &sofa));
    b.until("a code", |b| b.status("airplaytv").text == "Enter code");
    b.core.set("airplaytv", "code", "1234").unwrap();
    b.until("told", |b| {
        b.status("airplaytv").detail.contains("Wrong code")
    });
    assert_eq!(b.phase("airplaytv"), Phase::On);
    b.off("airplaytv");
}

#[test]
fn keys_that_cannot_be_read_are_told() {
    let in_the_way = |dir: &Path| {
        goggles(dir);
        fs::write(dir.join("kept"), "").unwrap();
    };
    let mut b = Bench::new("tv-kept", &["net", "airplaytv", "share"], in_the_way);
    b.core.switch("airplaytv", true);
    let why = std::io::Error::from_raw_os_error(17);
    b.fails("airplaytv", &format!("Paired devices not readable: {why}"));
}
