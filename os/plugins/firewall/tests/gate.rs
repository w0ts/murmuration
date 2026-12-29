//! The service on a kernel that cannot hold packets, as the goggles' is: no iptables, no IPv6. tests/kernel.sh runs it as
//! root in a container; a second container (outside.py) is the gateway and the internet.

mod bench;
#[path = "bench/net.rs"]
mod net;
#[path = "bench/speed.rs"]
mod speed;

use std::fs;
use std::net::UdpSocket;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

use bench::{Bench, ID};
use net::{output, Net};

const OTHER: &str = "203.0.113.11";
const FAR_HOST: &str = "api.example.com";

const TOOLS: [(&str, &str); 2] = [("ip", "ip"), ("sh", "sh")];
const HALVES: usize = 2;

fn routes() -> String {
    output("ip", &["route", "show", "table", "all"])
        + &output("ip", &["neigh", "show", "nud", "permanent"])
}
fn gates() -> usize {
    routes().matches(" via 198.18.").count()
}
fn way(add: bool) {
    let router = std::env::var("OUTSIDE").unwrap();
    output(
        "ip",
        &[
            "route",
            if add { "add" } else { "del" },
            "default",
            "via",
            &router,
        ],
    );
}
fn is_held(b: &Bench) -> bool {
    let detail = b.status().detail;
    gates() == HALVES && !detail.contains("Incomplete") && !detail.contains("No internet")
}
fn started(name: &str, settings: &[(&str, &str)]) -> Net {
    let mut n = Net::new(name, &TOOLS);
    // the goggles have the program, but nothing for it in the kernel
    let program = n.b.dir.join("system/bin/iptables");
    fs::write(
        &program,
        "#!/bin/sh\necho 'Table does not exist' >&2\nexit 3\n",
    )
    .unwrap();
    fs::set_permissions(program, fs::Permissions::from_mode(0o755)).unwrap();
    for (key, value) in settings {
        n.b.core.set(ID, key, value).unwrap();
    }
    n.b.on();
    n.b.until("the gate", is_held);
    n
}
fn labels(n: &Net) -> Vec<String> {
    n.b.page().rows.iter().map(|r| r.label.clone()).collect()
}

fn everything_passes_when_watching() {
    let mut n = started("g-watch", &[]);
    assert!(n.dji(&["tcp", &n.far(0, 8443)]) && n.dji(&["udp", &n.far(0, 9000)]));
    assert!(n.dji(&["name", &format!("{}:53", n.router), FAR_HOST, "4"]));
    let web = format!("GET /secret HTTP/1.1\r\nHost: {FAR_HOST}\r\n\r\n");
    assert!(n.dji(&["tcp", &n.far(0, 80), &web]));
    // longer than a packet, so the kernel cuts it
    let long = "x".repeat(400);
    assert!(n.dji(&["tcp", &n.far(0, 443), &long.repeat(20)]));
    n.turn();
    let all = labels(&n);
    println!("    {all:?}");
    for wanted in ["dji_a to api.example.com:80", "dji_a to 203.0.113.10:9000"] {
        assert!(all.iter().any(|l| l == wanted), "{wanted}");
    }
    // a name asked at the router is not held, so a program that ends at once may be gone: only then nobody knows it
    let mut unknown = all.iter().filter(|l| l.starts_with("unknown"));
    assert!(unknown.all(|l| l == "unknown to api.example.com"));
    let row =
        n.b.page()
            .rows
            .iter()
            .find(|r| r.label.ends_with(":80"))
            .unwrap()
            .clone();
    assert!(
        row.state.starts_with("1 call,") && !row.state.contains(" 0 B"),
        "{}",
        row.state
    );
    n.inner_works();
}

fn the_switch_blocks_dji_only() {
    let mut n = started("g-switch", &[("block_dji", "on")]);
    let far_dns = n.far(0, 53);
    assert!(!n.dji(&["tcp", &n.far(0, 443)]) && !n.dji(&["udp", &n.far(0, 9000)]));
    assert!(!n.dji(&["name", &far_dns, FAR_HOST, "4"]));
    assert!(n.run("ours/service", &["tcp", &n.far(0, 443)]));
    assert!(n.run("ours/service", &["udp", &n.far(0, 9000)]));
    assert!(n.run("ours/service", &["name", &far_dns, FAR_HOST, "4"]));
    // a router's own address is inside: names asked there are only noted
    assert!(n.dji(&["name", &format!("{}:53", n.router), "seen.example.com", "4"]));
    n.inner_works();
    n.b.until("the status", |b| b.status().detail == "3 tries today");
    n.b.until("the name", |b| {
        let rows = b.page().rows;
        rows.iter()
            .any(|r| r.label.ends_with(" to seen.example.com"))
    });
    n.b.core.set(ID, "block_dji", "off").unwrap();
    n.turn();
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
}

fn rules_and_questions() {
    let mut n = started("g-rules", &[("block_dji", "on")]);
    n.b.core
        .set(ID, "add", "allow dji_a api.example.com")
        .unwrap();
    n.b.core
        .set(ID, "add", &format!("allow dji_b {OTHER}:443"))
        .unwrap();
    n.turn();
    assert!(n.dji(&["name", &format!("{}:53", n.router), FAR_HOST, "4"]));
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
    assert!(!n.dji(&["tcp", &format!("{OTHER}:443")]));
    assert!(n.run("theirs/dji_b", &["tcp", &format!("{OTHER}:443")]));
    assert!(!n.run("theirs/dji_b", &["tcp", &format!("{OTHER}:80")]));
    n.b.core.set(ID, "block_dji", "off").unwrap();
    n.b.core.set(ID, "other", "ask").unwrap();
    n.turn();
    assert!(!n.run("theirs/dji_b", &["udp", &n.far(0, 9000)]));
    n.b.until("a question", |b| b.status().text == "1 question");
    let once = n.b.page().rows[1].id.clone();
    n.b.core.press(ID, &once);
    n.b.until("no question", |b| b.status().text == "Monitoring");
    assert!(n.run("theirs/dji_b", &["udp", &n.far(0, 9000)]));
}

fn without_a_way_there_is_no_gate() {
    way(false);
    let before = routes();
    let mut n = Net::new("g-way", &TOOLS);
    n.b.core.set(ID, "block_dji", "on").unwrap();
    n.b.on();
    n.b.until("no way", |b| b.status().detail.ends_with(". No internet"));
    assert_eq!(routes(), before);
    // DJI's Wi-Fi gets a way, as its own script does it: how long until it is held?
    let start = Instant::now();
    way(true);
    while gates() < HALVES {
        assert!(start.elapsed() < Duration::from_secs(5), "no gate");
    }
    println!("    held {:?} after the way was there", start.elapsed());
    n.b.until("the gate", is_held);
    assert!(!n.dji(&["tcp", &n.far(0, 443)]));
    // and loses it
    way(false);
    n.b.until("no way again", |b| {
        b.status().detail.ends_with(". No internet")
    });
    assert_eq!(routes(), before);
    way(true);
    n.b.until("the gate again", is_held);
    n.b.off();
}

fn it_fails_open() {
    let before = routes();
    let blocking = |n: &mut Net| {
        n.b.on();
        n.b.until("the gate", is_held);
        assert!(!n.dji(&["tcp", &n.far(0, 443)]));
    };
    let gone = |n: &mut Net| {
        let end = Instant::now() + Duration::from_secs(2);
        while gates() > 0 {
            assert!(Instant::now() < end, "the gate stays");
        }
        assert_eq!(routes(), before);
        assert!(n.dji(&["tcp", &n.far(0, 443)]));
    };
    let mut n = started("g-open", &[("block_dji", "on")]);
    n.b.off();
    gone(&mut n);
    for (signal, what) in [("-9", "it crashed"), ("-STOP", "it hung")] {
        blocking(&mut n);
        output("pkill", &[signal, "-f", "firewall-apart"]);
        n.b.until(what, |b| matches!(b.phase(), tg_core::Phase::Failed(_)));
        gone(&mut n);
    }
    // an aircraft arms: the choice waits, and off is off
    blocking(&mut n);
    let flying = n.b.dir.join("run/radio/flying");
    fs::write(&flying, "").unwrap();
    n.b.core.set(ID, "block_dji", "off").unwrap();
    n.b.until("it waits", |b| b.page().note == "Applied after landing");
    n.b.off();
    gone(&mut n);
    // and no gate comes while it is armed
    n.b.on();
    n.turn();
    assert_eq!(routes(), before);
    fs::remove_file(flying).unwrap();
    // the guard and the service both ended by force: the next start clears up
    n.b.core.set(ID, "block_dji", "on").unwrap();
    n.b.until("the gate", is_held);
    output("pkill", &["-9", "-f", "read x"]);
    output("pkill", &["-9", "-f", "firewall-apart"]);
    n.b.until("it crashed", |b| {
        matches!(b.phase(), tg_core::Phase::Failed(_))
    });
    assert_eq!(gates(), HALVES);
    blocking(&mut n);
    n.b.off();
    gone(&mut n);
}

fn put(n: &Net, name: &str, text: Option<&str>) {
    let file = n.b.dir.join("system/bin").join(name);
    fs::remove_file(&file).unwrap();
    match text {
        Some(text) => {
            fs::write(&file, format!("#!/bin/sh\n{text}\n")).unwrap();
            fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        }
        None => {
            let real = output("which", &[name]);
            std::os::unix::fs::symlink(real.trim(), file).unwrap();
        }
    }
}

/// The core ends everything after 4 s.
fn a_stop_has_an_end_whatever_hangs() {
    let before = routes();
    let mut n = started("g-stop", &[("ports", "on")]);
    n.b.core.switch("net", true);
    n.b.until("closed", |b| {
        b.page().note == "DJI ports blocked on this Wi-Fi"
    });
    let stop = |n: &mut Net, what: &str| {
        let start = Instant::now();
        n.b.off();
        println!("    {what}: stopped after {:.1?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(4), "{what}");
    };
    put(&n, "ip", Some("exec sleep 99"));
    stop(&mut n, "every ip hangs");
    assert_eq!(gates(), HALVES, "nothing could take them away");
    put(&n, "ip", None);
    put(&n, "sh", Some("sleep 99 & sleep 99"));
    n.b.on();
    n.b.until("the gate", is_held);
    stop(&mut n, "the guard hangs");
    assert_eq!(routes(), before);
    assert!(n.dji(&["tcp", &n.far(0, 443)]));
}

/// A connection from before the gate, and one with much in both directions.
fn an_open_connection_is_caught_too() {
    let mut n = Net::new("g-old", &TOOLS);
    let socket = UdpSocket::bind("0.0.0.0:0").unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    socket.connect(n.far(0, 9000)).unwrap();
    let asks = || {
        socket
            .send(b"x")
            .and_then(|_| socket.recv(&mut [0; 4]))
            .is_ok()
    };
    assert!(asks());
    n.b.core.set(ID, "block_dji", "on").unwrap();
    n.b.on();
    n.b.until("the gate", is_held);
    assert!(!asks());
}

fn with_and_without() {
    let n = Net::new("g-speed", &TOOLS);
    speed::speed("without", &n);
    drop(n);
    speed::speed("with", &started("g-speed2", &[]));
}

fn main() {
    net::run(&[
        (
            "everything_passes_when_watching",
            everything_passes_when_watching,
        ),
        ("the_switch_blocks_dji_only", the_switch_blocks_dji_only),
        ("rules_and_questions", rules_and_questions),
        (
            "without_a_way_there_is_no_gate",
            without_a_way_there_is_no_gate,
        ),
        ("it_fails_open", it_fails_open),
        (
            "a_stop_has_an_end_whatever_hangs",
            a_stop_has_an_end_whatever_hangs,
        ),
        (
            "an_open_connection_is_caught_too",
            an_open_connection_is_caught_too,
        ),
        ("speed", with_and_without),
    ]);
}
