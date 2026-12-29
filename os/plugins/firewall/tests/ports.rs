//! DJI's ports, closed on one network with the kernel's XFRM. tests/kernel.sh runs it as root in a container; the second
//! container (outside.py) is somebody else on the same Wi-Fi.

mod bench;
#[path = "bench/net.rs"]
mod net;

use std::fs;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::thread;
use std::time::{Duration, Instant};

use bench::{Bench, ID};
use net::{output, Net};

const TOOLS: [(&str, &str); 2] = [("ip", "ip"), ("sh", "sh")];
const DJI: [&str; 6] = [
    "tcp 21", "tcp 1415", "udp 7400", "udp 7412", "udp 7419", "udp 9003",
];
/// Web page, and any other.
const OURS: [&str; 2] = ["tcp 47800", "udp 5000"];
const GROUP: Ipv4Addr = Ipv4Addr::new(239, 255, 0, 1);

fn listen() {
    for all in DJI.iter().chain(&OURS) {
        let (kind, port) = all.split_once(' ').unwrap();
        let port: u16 = port.parse().unwrap();
        if kind == "tcp" {
            let l = TcpListener::bind(("0.0.0.0", port)).unwrap();
            thread::spawn(move || {
                for mut s in l.incoming().flatten() {
                    // the other side may be gone already
                    s.read(&mut [0; 9])
                        .and_then(|_| s.write(b"y"))
                        .unwrap_or_default();
                }
            });
        } else {
            let s = UdpSocket::bind(("0.0.0.0", port)).unwrap();
            if port == 7400 {
                s.join_multicast_v4(&GROUP, &Ipv4Addr::UNSPECIFIED).unwrap();
            }
            thread::spawn(move || {
                let mut room = [0; 99];
                while let Ok((n, who)) = s.recv_from(&mut room) {
                    s.send_to(&room[..n], who).unwrap_or_default();
                }
            });
        }
    }
}

/// Seen from the other side of the network.
fn is_open(what: &str) -> bool {
    let s = UdpSocket::bind("0.0.0.0:0").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s.send_to(what.as_bytes(), (std::env::var("OUTSIDE").unwrap(), 9001))
        .unwrap();
    let mut room = [0; 9];
    let n = s.recv(&mut room).unwrap();
    &room[..n] == b"open"
}
fn are_open(all: &[&str], wanted: bool) {
    for one in all {
        assert_eq!(is_open(one), wanted, "{one}");
    }
}
/// How DJI's programs find each other: to all, over the network's device, and back into the same machine.
fn dji_talks_with_itself() {
    for to in [GROUP, Ipv4Addr::LOCALHOST] {
        let s = UdpSocket::bind("0.0.0.0:0").unwrap();
        s.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
        s.send_to(b"hello", (to, 7400)).unwrap();
        assert_eq!(s.recv(&mut [0; 9]).unwrap(), 5, "{to}");
    }
    let mut s = TcpStream::connect("127.0.0.1:21").unwrap();
    s.write_all(b"x").unwrap();
    assert_eq!(s.read(&mut [0; 9]).unwrap(), 1);
}
fn policies() -> usize {
    output("ip", &["xfrm", "policy"]).matches("src ").count()
}
fn wifi(b: &mut Bench, on: bool) {
    b.core.switch("net", on);
}
fn closed(b: &Bench) -> bool {
    b.page().note == "DJI ports blocked on this Wi-Fi"
}

fn only_djis_ports_only_with_our_wifi() {
    let mut n = Net::new("p-close", &TOOLS);
    n.b.on();
    wifi(&mut n.b, true);
    n.turn();
    // off by default
    assert_eq!(policies(), 0);
    are_open(&DJI, true);
    n.b.core.set(ID, "ports", "on").unwrap();
    n.b.until("closed", closed);
    are_open(&DJI, false);
    are_open(&OURS, true);
    dji_talks_with_itself();
    assert!(
        n.dji(&["tcp", &n.far(0, 443)]),
        "calls to the outside go on"
    );
    n.inner_works();
    // longer than a policy lasts
    let end = Instant::now() + Duration::from_secs(34);
    while Instant::now() < end {
        n.turn();
    }
    are_open(&DJI, false);
    wifi(&mut n.b, false);
    n.b.until("open", |b| b.page().note.is_empty());
    assert_eq!(policies(), 0);
    are_open(&DJI, true);
    wifi(&mut n.b, true);
    n.b.until("closed", closed);
    n.b.off();
    assert_eq!(policies(), 0);
    are_open(&DJI, true);
}

/// Somebody on the Wi-Fi with an address of no network of ours, who sends to the goggles' address at the cable.
fn a_stranger_does_not_come_in_by_the_cables_address() {
    let ip = |line: &str| output("ip", &line.split(' ').collect::<Vec<_>>());
    ip("link add cable0 type veth peer name cable1");
    ip("link set cable1 up");
    ip("link set cable0 up");
    ip("addr add 192.168.60.1/24 dev cable0");
    let all = ["tcp 21", "udp 7412"].map(|p| format!("{p} 192.168.60.1 10.9.9.9"));
    let all = all.each_ref().map(String::as_str);
    are_open(&all, true);
    let mut n = Net::new("p-cable", &TOOLS);
    n.b.core.set(ID, "ports", "on").unwrap();
    wifi(&mut n.b, true);
    n.b.on();
    n.b.until("closed", closed);
    are_open(&all, false);
    are_open(&DJI, false);
    dji_talks_with_itself();
    n.b.off();
    assert_eq!(policies(), 0);
    are_open(&all, true);
    ip("link del cable0");
}

/// An aircraft's link may be one: it cannot wait for us.
fn a_new_network_is_never_shut() {
    let mut n = Net::new("p-new", &TOOLS);
    n.b.core.set(ID, "ports", "on").unwrap();
    wifi(&mut n.b, true);
    n.b.on();
    n.b.until("closed", closed);
    let script = std::env::var("TEST_FOLDER").unwrap() + "/newcomer.py";
    for _ in 0..3 {
        let said = output("python3", &[&script]);
        println!("    {}", said.trim());
        assert_eq!(said.matches("open").count(), 2, "{said}");
        n.turn();
    }
    are_open(&DJI, false);
}

fn it_ends_by_itself() {
    let mut n = Net::new("p-end", &TOOLS);
    n.b.core.set(ID, "ports", "on").unwrap();
    wifi(&mut n.b, true);
    let gone = |n: &mut Net| {
        let start = Instant::now();
        while policies() > 0 {
            assert!(start.elapsed() < Duration::from_secs(50), "they stay");
            n.turn();
        }
        println!("    gone after {:.0?}", start.elapsed());
        are_open(&DJI, true);
    };
    n.b.on();
    n.b.until("closed", closed);
    output("pkill", &["-9", "-f", "firewall-apart"]);
    gone(&mut n);
}

fn never_while_armed() {
    let mut n = Net::new("p-armed", &TOOLS);
    let flying = n.b.dir.join("run/radio/flying");
    fs::write(&flying, "").unwrap();
    n.b.core.set(ID, "ports", "on").unwrap();
    wifi(&mut n.b, true);
    n.b.on();
    n.b.until("it says so", |b| b.status().text == "DJI ports open");
    assert_eq!(
        (policies(), n.b.status().detail.as_str()),
        (0, "Drone armed")
    );
    fs::remove_file(flying).unwrap();
    n.b.until("closed", closed);
}

/// In a container without the right to change the network: the kernel answers no, as one without this part does.
fn a_kernel_that_refuses_is_told_plainly() {
    let mut n = Net::new("p-refused", &TOOLS);
    n.b.core.set(ID, "ports", "on").unwrap();
    wifi(&mut n.b, true);
    n.b.on();
    n.b.until("it says so", |b| b.status().text == "DJI ports open");
    let why = "Not blocked. DJI ports reachable on this Wi-Fi";
    assert_eq!(n.b.status().detail, why);
    let note = format!("DJI ports open. {why}");
    n.b.until("the page, too", |b| b.page().note == note);
    n.b.core.set(ID, "ports", "off").unwrap();
    n.b.until("no word of it", |b| b.page().note.is_empty());
}

fn main() {
    if std::env::var_os("CALLER").is_none() {
        listen();
    }
    if std::env::var_os("NO_RIGHTS").is_some() {
        return net::run(&[(
            "a_kernel_that_refuses_is_told_plainly",
            a_kernel_that_refuses_is_told_plainly,
        )]);
    }
    net::run(&[
        (
            "only_djis_ports_only_with_our_wifi",
            only_djis_ports_only_with_our_wifi,
        ),
        (
            "a_stranger_does_not_come_in_by_the_cables_address",
            a_stranger_does_not_come_in_by_the_cables_address,
        ),
        ("a_new_network_is_never_shut", a_new_network_is_never_shut),
        ("it_ends_by_itself", it_ends_by_itself),
        ("never_while_armed", never_while_armed),
    ]);
}
