//! "Set clock", with time servers of the test and a made-up program that sets nothing. As in `network.rs` nothing touches the Wi-Fi of
//! this computer, nor its clock.

use std::fs;
use std::net::UdpSocket;
use std::os::unix::fs::PermissionsExt;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use crate::bench::Bench;
use crate::joins;
use crate::radio::{fake, log, new, up};

/// 15 Jan 2027, far from the clock of whoever runs this.
const UTC: i64 = 1_800_000_000_000;
const TO_UNIX_S: i64 = 2_208_988_800;
const SET: &str = "clock.set";
const FREE: &str = "linked=0\narmed=0\nlost=0";

/// Says that it is `utc`, to each who asks. `None`: it is silent. What it was asked comes back.
fn server(utc: Option<i64>) -> (u16, Receiver<Vec<u8>>) {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    let port = socket.local_addr().unwrap().port();
    let (tell, asked) = mpsc::channel();
    thread::spawn(move || {
        let mut request = [0; 512];
        while let Ok((n, from)) = socket.recv_from(&mut request) {
            if tell.send(request[..n].to_vec()).is_err() {
                return;
            }
            let Some(utc) = utc else { continue };
            let time = u64::try_from(utc / 1000 + TO_UNIX_S).unwrap() << 32;
            let mut all = [0; 48];
            (all[0], all[1]) = (0x24, 3);
            all[24..32].copy_from_slice(&request[40..48]);
            all[32..40].copy_from_slice(&time.to_be_bytes());
            all[40..].copy_from_slice(&time.to_be_bytes());
            socket.send_to(&all, from).unwrap();
        }
    });
    (port, asked)
}

fn says(b: &Bench, file: &str, text: &str) {
    fs::write(b.dir.join("new"), format!("boot=abc\n{text}")).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("run/radio").join(file)).unwrap();
}
fn dji(b: &Bench, text: &str) {
    says(b, "dji", &format!("pid=5\n{text}\nat=100000\n"));
}

/// Joined, with a router, these two servers, and a program that ends with `code`.
fn joined(name: &str, ports: [u16; 2], code: i32) -> Bench {
    let mut b = joins(name);
    fake(&b, "lease", "192.168.1.50 24 3600 192.168.1.1");
    fs::write(b.dir.join("time"), format!("{} {}", ports[0], ports[1])).unwrap();
    let bin = b.dir.join("vendor/tinkerglass/current/core/bin");
    fs::create_dir_all(&bin).unwrap();
    let hub = bin.join("tinkerglass_hub");
    let asked = b.dir.join("hub");
    fs::write(
        &hub,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\nexit {code}\n",
            asked.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&hub, fs::Permissions::from_mode(0o755)).unwrap();
    dji(&b, FREE);
    up(&mut b);
    b
}
fn row(b: &Bench, id: &str) -> Option<tg_plugin::Row> {
    let page = b.core.view().next().unwrap().page.clone();
    page.rows.into_iter().find(|r| r.id == id)
}
/// Presses it, and waits for this in the row below.
fn press(b: &mut Bench, state: &str) {
    b.until("the button", |b| row(b, SET).is_some());
    b.core.press("network", SET);
    b.until(state, |b| {
        row(b, "clock.last").is_some_and(|r| r.state == state)
    });
}
fn hub(b: &Bench) -> String {
    fs::read_to_string(b.dir.join("hub")).unwrap_or_default()
}
fn routes(b: &Bench) -> Vec<String> {
    let all = log(b).into_iter();
    all.filter(|l| l.starts_with("ip route")).collect()
}

#[test]
fn two_servers_that_agree_set_it() {
    let ((one, first), (two, second)) = (server(Some(UTC)), server(Some(UTC + 900)));
    let mut b = joined("c-sets", [one, two], 0);
    b.until("the button", |b| row(b, SET).is_some());
    let button = row(&b, SET).unwrap();
    assert_eq!(
        (&*button.label, &*button.state, &*button.value),
        ("Set clock", "time.cloudflare.com", ""),
        "to Home a row with a value is no button"
    );
    assert!(row(&b, "clock.now").unwrap().value.contains(':'));
    let last = row(&b, "clock.last").unwrap();
    assert_eq!((&*last.state, &*last.value), ("", "Never"));
    // never by itself
    thread::sleep(Duration::from_millis(300));
    assert!(first.try_recv().is_err() && routes(&b).is_empty() && hub(&b).is_empty());

    b.core.press("network", SET);
    b.until("set", |b| {
        row(b, "clock.last").is_some_and(|r| r.value != "Never" && r.state.is_empty())
    });
    let said = hub(&b);
    let words: Vec<&str> = said.split_whitespace().collect();
    let ["--set-clock", utc, "keep", at] = words[..] else {
        panic!("{said}")
    };
    let utc: i64 = utc.parse().unwrap();
    assert!((UTC..UTC + 3000).contains(&utc), "{utc}");
    assert!(at.parse::<i64>().unwrap() > 0);
    // nothing about the goggles
    for asked in [first.recv().unwrap(), second.recv().unwrap()] {
        assert_eq!((asked.len(), asked[0]), (48, 0x23));
        assert!(asked[1..40].iter().all(|b| *b == 0), "{asked:?}");
    }
    // each way is taken back
    let ways = ["replace", "del", "replace", "del"]
        .map(|what| format!("ip route {what} 127.0.0.1/32 via 192.168.1.1 dev wlan0"));
    assert_eq!(routes(&b), ways);
    // it is still known after a restart
    b.off("network");
    up(&mut b);
    b.until("the button", |b| row(b, SET).is_some());
    assert_ne!(row(&b, "clock.last").unwrap().value, "Never");
}

#[test]
fn an_answer_that_is_not_sure_sets_nothing() {
    const YEAR: i64 = 365 * 86_400_000;
    for (name, one, two, state) in [
        (
            "c-years",
            Some(UTC),
            Some(UTC + 2 * YEAR),
            "Time not certain",
        ),
        (
            "c-old",
            Some(UTC - 10 * YEAR),
            Some(UTC - 10 * YEAR),
            "Time not certain",
        ),
        ("c-alone", Some(UTC), None, "Time not certain"),
        ("c-none", None, None, "No internet"),
    ] {
        let ((one, _a), (two, _b)) = (server(one), server(two));
        let mut b = joined(name, [one, two], 0);
        press(&mut b, state);
        assert_eq!(hub(&b), "", "{name}");
        let (last, all) = (row(&b, "clock.last").unwrap(), routes(&b));
        assert_eq!(last.value, "Never", "{name}");
        assert!(all.last().unwrap().contains(" del "), "{name}: {all:?}");
    }
}

#[test]
fn without_a_way_out_there_is_no_internet() {
    // nobody listens there
    let mut b = joined("c-closed", [9, 9], 0);
    press(&mut b, "No internet");
    b.off("network");
    fake(&b, "lease", "192.168.1.50 24 3600");
    up(&mut b);
    let before = routes(&b).len();
    press(&mut b, "No internet");
    assert_eq!(routes(&b).len(), before, "no router");
}

#[test]
fn never_while_it_records_receives_or_flies() {
    let ((one, first), (two, _second)) = (server(Some(UTC)), server(Some(UTC)));
    let mut b = joined("c-busy", [one, two], 0);
    let recording = "source=analog\non=1\nsince=1\n";
    says(&b, "recording", recording);
    press(&mut b, "Recording active");
    says(&b, "recording", &recording.replace("on=1", "on=0"));
    says(&b, "want", "seq=1\nsource=analog\nup=0\n");
    press(&mut b, "Drone or receiver active");
    says(&b, "want", "seq=1\nsource=none\nup=0\n");
    dji(&b, "linked=-1\narmed=-1\nlost=0");
    press(&mut b, "DJI link not known");
    dji(&b, "linked=1\narmed=0\nlost=0\nlosses=0");
    press(&mut b, "Drone or receiver active");
    assert!(first.try_recv().is_err() && routes(&b).is_empty() && hub(&b).is_empty());
    dji(&b, FREE);
    press(&mut b, "");
    assert!(hub(&b).starts_with("--set-clock "));
}

#[test]
fn a_receiver_that_begins_while_the_goggles_are_told_ends_it() {
    let ((one, _a), (two, _b)) = (server(Some(UTC)), server(Some(UTC)));
    let mut b = joined("c-late", [one, two], 0);
    let set = b.dir.join("hub-set");
    let file = "vendor/tinkerglass/current/core/bin/tinkerglass_hub";
    let (begins, sets) = (b.dir.join("hub"), set.display());
    let text = format!(
        "#!/bin/sh\necho \"$@\" >> {}\nsleep 3\ntouch {sets}\n",
        begins.display()
    );
    fs::write(b.dir.join(file), text).unwrap();
    b.until("the button", |b| row(b, SET).is_some());
    b.core.press("network", SET);
    b.until("the goggles are told", |b| !hub(b).is_empty());
    says(&b, "want", "seq=1\nsource=analog\nup=0\n");
    b.until("ended", |b| {
        row(b, "clock.last").is_some_and(|r| r.state == "Drone or receiver active")
    });
    thread::sleep(Duration::from_secs(4));
    assert!(!set.exists());
    assert_eq!(row(&b, "clock.last").unwrap().value, "Never");
}

#[test]
fn what_the_goggles_say_to_it() {
    for (name, code, state) in [
        ("c-refused", 3, "Clock not set"),
        ("c-other", 4, "Not confirmed"),
    ] {
        let ((one, _a), (two, _b)) = (server(Some(UTC)), server(Some(UTC)));
        let mut b = joined(name, [one, two], code);
        press(&mut b, state);
        assert_eq!(row(&b, "clock.last").unwrap().value, "Never");
    }
}

#[test]
fn off_while_it_asks_is_at_once_and_leaves_no_way() {
    let ((one, asked), (two, _b)) = (server(None), server(None));
    let mut b = joined("c-off", [one, two], 0);
    press(&mut b, "Asking");
    asked.recv_timeout(Duration::from_secs(5)).unwrap();
    let began = std::time::Instant::now();
    b.off("network");
    assert!(began.elapsed() < Duration::from_secs(2));
    assert!(routes(&b).last().unwrap().contains(" del "));
}

#[test]
fn a_hotspot_has_no_internet_to_ask() {
    let mut b = new("c-hotspot");
    dji(&b, FREE);
    up(&mut b);
    b.until("its page", |b| row(b, "channel").is_some());
    assert_eq!(row(&b, SET), None);
}
