//! Who comes in: over the USB cable and in a network that the user trusts everybody, else with the user name and password of the whole
//! device. And only pages of ours. All this is asked before anything else of a request counts.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use tg_plugin::login::Login;
use tg_plugin::name;

use crate::http::Request;

/// What the page is called over the USB cable. The goggles say so themselves there (`plugins/usbnet`), and nobody has it in a network.
pub const CABLE: &str = "goggles.local";
/// All that a browser may have that `adb` brings: what leads nowhere but to its own computer. `adb` carries that port of it to us, for
/// tools/web-page.sh and the Mac app, and another program may have port 80 for it.
const BY_ADB: [&str; 4] = [
    "127.0.0.1",
    "127.0.0.1:7333",
    "goggles.localhost",
    "goggles.localhost:7333",
];

/// So often somebody may be wrong without waiting.
const FREE: u32 = 3;
/// The first wait; each further mistake doubles it.
const WAIT: Duration = Duration::from_secs(2);
const LONGEST: Duration = Duration::from_secs(64);
/// A device that made no mistake for this long begins anew.
const FORGET: Duration = Duration::from_secs(600);
/// Devices that are remembered. In a home network there are fewer, and one that takes many addresses meets [`ALL_FREE`].
const PEERS: usize = 64;
/// So many mistakes of all together, by devices that were never in. Then they get one try in each [`WAIT`], together.
const ALL_FREE: u32 = 20;

/// Where a browser comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Way {
    Network,
    /// Over the USB cable, by `adb`: see [`BY_ADB`].
    Adb,
    /// Over the cable's own network, to this address of ours.
    Cable(Ipv4Addr),
}

impl Way {
    pub fn is_cable(self) -> bool {
        self != Way::Network
    }

    /// Who typed [`CABLE`] gets the number for it, and nothing else: somebody in a Wi-Fi of the computer can answer to that name too,
    /// show a page under it, and then let the name lead to us.
    pub fn leads(self, request: &Request) -> Option<String> {
        let host = host_of(request);
        let port = host.strip_prefix(CABLE)?;
        let number = match (self, port) {
            (Way::Cable(number), "") => number,
            (Way::Adb, "" | ":7333") => Ipv4Addr::LOCALHOST,
            _ => return None,
        };
        let is_asked = request.body.is_none() && is_ours(request, &host);
        is_asked.then(|| format!("{number}{port}"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    In,
    /// Without a login: it was not asked who it is.
    Free,
    /// It did not say who it is. Browsers ask first.
    Ask,
    Wrong {
        /// For the log: not each time.
        is_told: bool,
    },
    /// Not looked at. Seconds until it may try again.
    Wait(u64),
    /// Another site's page asks, or our page was opened under a name that is not ours.
    Foreign,
}

pub struct Door {
    /// As a browser sends it. `None`: there is no password, and nobody comes in with one.
    login: Option<Vec<u8>>,
    user: String,
    /// What may be in the address line.
    hosts: Vec<String>,
    /// The same of the names. They can change while browsers are there.
    names: Vec<String>,
    port: u16,
    tries: Tries,
    /// Of links. Any site can lead a browser to a wrong one, which must not keep its user from logging in.
    links: Tries,
}

impl Door {
    /// `host`: what a router may call them. The names are not known yet.
    pub fn new(login: Option<&Login>, address: Ipv4Addr, port: u16, host: &str) -> Self {
        let host = host.to_ascii_lowercase();
        let names = [address.to_string(), host];
        Door {
            login: login.map(|l| base64(format!("{}:{}", l.user, l.password).as_bytes())),
            user: login.map_or(String::new(), |l| l.user.clone()),
            hosts: written(&names, port),
            names: vec![],
            port,
            tries: Tries::new(ALL_FREE),
            // nobody finds one, however many devices they have, and all together would keep out who has the right one
            links: Tries::new(u32::MAX),
        }
    }

    /// While there is no network: nobody comes in from one, under no name.
    pub fn without_network(login: Option<&Login>) -> Self {
        Door {
            hosts: vec![],
            ..Door::new(login, Ipv4Addr::UNSPECIFIED, 0, "")
        }
    }

    /// Without `.local`. Those before no longer count. The one for USB never does: anybody in a network can say that it has it.
    pub fn named(&mut self, names: &[String]) {
        let names = names.iter().filter(|n| !n.is_empty() && **n != name::USB);
        let names: Vec<_> = names.map(|n| format!("{n}.local")).collect();
        self.names = written(&names, self.port);
    }

    /// `is_trusted`: whether the network is one where nobody has to log in.
    pub fn ask(
        &mut self,
        request: &Request,
        peer: IpAddr,
        is_trusted: bool,
        now: Instant,
    ) -> Entry {
        let host = host_of(request);
        // else another site could give its own name our address, and read what the browser gets with the login
        let is_known = self.is_known(&host, Way::Network);
        self.enter(request, is_known, peer, is_trusted, now)
    }

    /// Over the USB cable: what we are called there we are nowhere else, see [`Way`]. Nobody has to log in: who may use `adb` may do
    /// everything already.
    pub fn ask_cable(&mut self, request: &Request, way: Way, peer: IpAddr, now: Instant) -> Entry {
        let is_known = way.is_cable() && self.is_known(&host_of(request), way);
        self.enter(request, is_known, peer, true, now)
    }

    fn is_known(&self, host: &String, way: Way) -> bool {
        match way {
            Way::Network => self.hosts.contains(host) || self.names.contains(host),
            Way::Adb => BY_ADB.contains(&&**host),
            Way::Cable(number) => *host == number.to_string(),
        }
    }

    fn enter(
        &mut self,
        request: &Request,
        is_known: bool,
        peer: IpAddr,
        is_trusted: bool,
        now: Instant,
    ) -> Entry {
        if !is_known || !is_ours(request, &host_of(request)) {
            return Entry::Foreign;
        }
        if is_trusted {
            // a browser that has the login goes on giving it
            let known = self.known_by(&request.login, peer, now) == Entry::In;
            return if known { Entry::In } else { Entry::Free };
        }
        self.known_by(&request.login, peer, now)
    }

    /// Somebody with a player's link: `opens` says whether it is the right one, which counts only when this device need not wait. A right
    /// one opens nothing else, so it does not make the device a known one.
    pub fn by_link(
        &mut self,
        request: &Request,
        way: Way,
        peer: IpAddr,
        now: Instant,
        opens: bool,
    ) -> Entry {
        let host = host_of(request);
        if !self.is_known(&host, way) || !is_ours(request, &host) {
            return Entry::Foreign;
        }
        if let Some(wait) = self.links.wait(peer, now) {
            return Entry::Wait(wait.as_secs() + 1);
        }
        if opens {
            return Entry::In;
        }
        Entry::Wrong {
            is_told: self.links.wrong(peer, now),
        }
    }

    /// Somebody who is in already gives the password once more, for a change that needs it. Its mistakes count as at the door, and make
    /// it wait: without a login nobody else keeps it from guessing.
    pub fn again(&mut self, password: &[u8], peer: IpAddr, now: Instant) -> Entry {
        let sent = [self.user.as_bytes(), b":", password].concat();
        self.judge(&base64(&sent), peer, now)
    }

    /// For how many seconds no login of this device is looked at.
    pub fn waits(&self, peer: IpAddr, now: Instant) -> Option<u64> {
        self.tries.wait(peer, now).map(|wait| wait.as_secs() + 1)
    }

    /// Whether the right login is in it, from a device that need not wait. A wrong one is no mistake yet: [`Door::ask`] counts it.
    pub fn has_login(&self, request: &Request, peer: IpAddr, now: Instant) -> bool {
        self.tries.wait(peer, now).is_none() && self.is_login(&request.login)
    }

    /// Whether this device had the right login once.
    pub fn knows(&self, peer: IpAddr) -> bool {
        self.tries
            .peers
            .iter()
            .any(|p| p.known && p.address == peer)
    }

    fn is_login(&self, sent: &[u8]) -> bool {
        self.login.as_ref().is_some_and(|ours| is_same(ours, sent))
    }

    /// No login at all is no mistake.
    fn known_by(&mut self, login: &[u8], peer: IpAddr, now: Instant) -> Entry {
        if login.is_empty() {
            return Entry::Ask;
        }
        self.judge(login, peer, now)
    }

    fn judge(&mut self, login: &[u8], peer: IpAddr, now: Instant) -> Entry {
        if let Some(wait) = self.tries.wait(peer, now) {
            return Entry::Wait(wait.as_secs() + 1);
        }
        if self.is_login(login) {
            self.tries.right(peer, now);
            Entry::In
        } else {
            Entry::Wrong {
                is_told: self.tries.wrong(peer, now),
            }
        }
    }
}

/// Not for a page of another site.
fn is_ours(request: &Request, host: &str) -> bool {
    let own = format!("http://{host}");
    request.origin.is_empty() || request.origin == own.as_bytes()
}

fn host_of(request: &Request) -> String {
    String::from_utf8_lossy(&request.host).to_ascii_lowercase()
}

/// As a browser writes them: the usual port is left out.
fn written(names: &[String], port: u16) -> Vec<String> {
    let with_port = names.iter().map(|name| format!("{name}:{port}"));
    let plain = names.iter().filter(|_| port == 80).cloned();
    with_port.chain(plain).collect()
}

/// Every letter is looked at, so the time it takes does not tell where the first wrong one is.
fn is_same(ours: &[u8], sent: &[u8]) -> bool {
    let letters = ours.iter().zip(sent);
    let wrong = letters.fold(0, |wrong, (a, b)| wrong | (a ^ b));
    std::hint::black_box(wrong) == 0 && ours.len() == sent.len()
}

/// RFC 4648. What is sent is compared in this form: there is one way to write it.
fn base64(bytes: &[u8]) -> Vec<u8> {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = vec![];
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(*three.get(i).unwrap_or(&0));
        let all = at(0) << 16 | at(1) << 8 | at(2);
        let letter = |i: usize| LETTERS[(all >> (18 - 6 * i) & 63) as usize];
        out.extend((0..=three.len()).map(letter));
        out.resize(out.len().next_multiple_of(4), b'=');
    }
    out
}

struct Tries {
    peers: Vec<Peer>,
    /// So many mistakes are free for all together.
    all_free: u32,
    /// Mistakes of devices that were never in.
    all: u32,
    all_next: Option<Instant>,
}

struct Peer {
    address: IpAddr,
    wrong: u32,
    last: Instant,
    next: Instant,
    /// It knew the password once: strangers do not keep it out.
    known: bool,
}

impl Tries {
    fn new(all_free: u32) -> Self {
        Tries {
            peers: vec![],
            all_free,
            all: 0,
            all_next: None,
        }
    }

    /// How long this one has to wait.
    fn wait(&self, address: IpAddr, now: Instant) -> Option<Duration> {
        let peer = self.peers.iter().find(|p| p.address == address);
        let known = peer.is_some_and(|p| p.known);
        let all = self.all_next.filter(|_| !known);
        let next = peer.map(|p| p.next).into_iter().chain(all).max()?;
        Some(next.saturating_duration_since(now)).filter(|d| !d.is_zero())
    }

    fn peer(&mut self, address: IpAddr, now: Instant) -> &mut Peer {
        let is_old = |p: &Peer| !p.known && now.saturating_duration_since(p.last) > FORGET;
        self.peers.retain(|p| !is_old(p));
        let at = self.peers.iter().position(|p| p.address == address);
        let at = at.unwrap_or_else(|| {
            if self.peers.len() >= PEERS {
                let oldest = (0..self.peers.len()).min_by_key(|i| {
                    let p = &self.peers[*i];
                    (p.known, p.last)
                });
                self.peers.remove(oldest.unwrap_or(0));
            }
            self.peers.push(Peer {
                address,
                wrong: 0,
                last: now,
                next: now,
                known: false,
            });
            self.peers.len() - 1
        });
        &mut self.peers[at]
    }

    fn right(&mut self, address: IpAddr, now: Instant) {
        let peer = self.peer(address, now);
        (peer.wrong, peer.last, peer.known) = (0, now, true);
        if self.all_next.is_none_or(|next| now > next + FORGET) {
            (self.all, self.all_next) = (0, None);
        }
    }

    /// True: worth a line in the log.
    fn wrong(&mut self, address: IpAddr, now: Instant) -> bool {
        let peer = self.peer(address, now);
        peer.wrong = peer.wrong.saturating_add(1);
        peer.last = now;
        let (wrong, known) = (peer.wrong, peer.known);
        if let Some(more) = wrong.checked_sub(FREE) {
            peer.next = now + LONGEST.min(WAIT * 2u32.pow(more.min(5)));
        }
        if !known {
            self.all = self.all.saturating_add(1);
            if self.all >= self.all_free {
                self.all_next = Some(now + WAIT);
            }
        }
        wrong.is_power_of_two()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIA: IpAddr = IpAddr::V4(Ipv4Addr::new(192, 168, 1, 7));

    fn door(port: u16) -> Door {
        let login = Login {
            user: "mia".into(),
            password: "made up:1".into(),
        };
        let mut door = Door::new(Some(&login), Ipv4Addr::new(192, 168, 1, 9), port, "attic");
        door.named(&["attic".into()]);
        door
    }
    fn request(host: &str, origin: &str, login: &str) -> Request {
        Request {
            host: host.into(),
            origin: origin.into(),
            login: login.into(),
            ..Request::default()
        }
    }
    fn right() -> Request {
        // printf 'mia:made up:1' | base64
        request("attic.local", "", "bWlhOm1hZGUgdXA6MQ==")
    }
    fn wrong() -> Request {
        request("attic.local", "", "bWlhOm1hZGUgdXA6Mg==")
    }

    #[test]
    fn as_browsers_write_it() {
        for (text, code) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(text.as_bytes()), code.as_bytes());
        }
    }

    #[test]
    fn only_the_right_login() {
        let mut door = door(80);
        let now = Instant::now();
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::In);
        let none = request("attic.local", "", "");
        assert_eq!(door.ask(&none, MIA, false, now), Entry::Ask);
        for bad in ["x", "bWlhOm1hZGUgdXA6MQ=", "bWlhOm1hZGUgdXA6MQ==="] {
            let got = door.ask(&request("attic.local", "", bad), MIA, false, now);
            assert!(matches!(got, Entry::Wrong { .. }), "{bad}");
            door.tries = Tries::new(ALL_FREE);
        }
    }

    /// A press asks for it before the door does.
    #[test]
    fn a_look_at_the_login_is_no_try() {
        let (mut door, now) = (door(80), Instant::now());
        for _ in 0..=ALL_FREE {
            assert!(!door.has_login(&wrong(), MIA, now));
            assert!(!door.has_login(&request("attic.local", "", ""), MIA, now));
        }
        assert!(door.has_login(&right(), MIA, now));
        for _ in 0..FREE {
            let got = door.ask(&wrong(), MIA, false, now);
            assert!(matches!(got, Entry::Wrong { .. }));
        }
        assert!(!door.has_login(&right(), MIA, now), "it has to wait");
    }

    #[test]
    fn only_under_our_names() {
        let now = Instant::now();
        let asks = |port, host: &str, origin: &str| {
            let request = Request {
                host: host.into(),
                origin: origin.into(),
                ..right()
            };
            door(port).ask(&request, MIA, false, now)
        };
        for host in ["192.168.1.9", "attic.local", "ATTIC", "attic.local:80"] {
            assert_eq!(asks(80, host, ""), Entry::In, "{host}");
        }
        for host in [
            "",
            "evil.example",
            "192.168.1.8",
            "attic.local:81",
            "attic.local.evil.example",
        ] {
            assert_eq!(asks(80, host, ""), Entry::Foreign, "{host}");
        }
        assert_eq!(asks(8080, "attic.local:8080", ""), Entry::In);
        assert_eq!(asks(8080, "attic.local", ""), Entry::Foreign);
        assert_eq!(asks(80, "attic.local", "http://attic.local"), Entry::In);
        for origin in [
            "null",
            "http://evil.example",
            "https://attic.local",
            "http://192.168.1.9",
        ] {
            assert_eq!(asks(80, "attic.local", origin), Entry::Foreign, "{origin}");
        }
    }

    #[test]
    fn over_the_cable_only_under_its_own_name() {
        let now = Instant::now();
        let asks = |host: &str, origin: &str| {
            let request = request(host, origin, "bWlhOm1hZGUgdXA6MQ==");
            let over_wifi = door(80).ask(&request, MIA, false, now);
            (door(80).ask_cable(&request, Way::Adb, MIA, now), over_wifi)
        };
        for (host, origin) in [
            ("127.0.0.1", ""),
            ("127.0.0.1:7333", ""),
            ("127.0.0.1", "http://127.0.0.1"),
            ("127.0.0.1:7333", "http://127.0.0.1:7333"),
            ("goggles.localhost:7333", ""),
            ("Goggles.localhost:7333", ""),
            ("goggles.localhost:7333", "http://goggles.localhost:7333"),
            ("goggles.localhost", ""),
            ("GOGGLES.localhost", ""),
            ("goggles.localhost", "http://goggles.localhost"),
        ] {
            assert_eq!(asks(host, origin), (Entry::In, Entry::Foreign), "{host}");
        }
        for (host, origin) in [
            ("", ""),
            ("goggles", ""),
            // they only lead to the number, see [`Way::leads`]
            ("goggles.local", ""),
            ("GOGGLES.local", ""),
            ("goggles.local:7333", ""),
            ("goggles.local", "http://goggles.local"),
            ("goggles.local:7333", "http://goggles.local:7333"),
            ("goggles.local:80", ""),
            ("goggles.local:7334", ""),
            ("goggles.local.", ""),
            ("goggles.local.evil.example", ""),
            ("goggles.local:7333.evil.example", ""),
            ("evil.goggles.local", ""),
            ("goggles-2.local", ""),
            // another port or another name is another page
            ("goggles.local", "http://goggles.local:7333"),
            ("goggles.local:7333", "http://goggles.local"),
            ("goggles.local", "https://goggles.local"),
            ("goggles.local", "http://goggles.localhost"),
            ("goggles.local", "http://attic.local"),
            ("goggles.local", "http://evil.example"),
            ("goggles.local", "null"),
            ("goggles.localhost", "http://goggles.local"),
            ("goggles.localhost:7334", ""),
            ("goggles.localhost:80", ""),
            ("goggles.localhost.", ""),
            ("goggles.localhost.evil.example", ""),
            ("evil.goggles.localhost", ""),
            ("localhost", ""),
            ("127.0.0.1:80", ""),
            ("127.0.0.1", "http://127.0.0.1:7333"),
            ("127.0.0.1:7333", "http://127.0.0.1"),
            ("127.0.0.1:7333", "http://127.0.0.1:3000"),
            ("127.0.0.1:7333", "http://localhost:7333"),
            ("127.0.0.1:7333", "http://goggles.local:7333"),
            ("[::1]", ""),
            ("goggles.localhost:7333", "http://goggles.localhost"),
            ("goggles.localhost", "http://goggles.localhost:7333"),
            ("goggles.localhost", "http://goggles.localhost:8080"),
            ("goggles.localhost", "https://goggles.localhost"),
            ("goggles.localhost", "http://localhost"),
            ("goggles.localhost", "null"),
            ("localhost:7333", ""),
            ("attic.local", ""),
            ("goggles.localhost:7333.evil.example", ""),
            ("goggles.localhost:7333", "http://evil.example"),
            ("goggles.localhost:7333", "http://localhost:7333"),
        ] {
            assert_eq!(asks(host, origin).0, Entry::Foreign, "{host} {origin}");
        }
        let none = request("127.0.0.1", "", "");
        assert_eq!(door(80).ask_cable(&none, Way::Adb, MIA, now), Entry::Free);
        // a browser may still send an old one
        let old = request("127.0.0.1", "", "x");
        assert_eq!(door(80).ask_cable(&old, Way::Adb, MIA, now), Entry::Free);
    }

    #[test]
    fn in_a_trusted_network_without_a_login_but_only_our_own_pages() {
        let now = Instant::now();
        let asks = |host: &str, origin: &str, is_trusted: bool| {
            door(80).ask(&request(host, origin, ""), MIA, is_trusted, now)
        };
        for host in ["attic.local", "192.168.1.9"] {
            assert_eq!(asks(host, "", true), Entry::Free);
            assert_eq!(asks(host, "", false), Entry::Ask);
        }
        for (host, origin) in [
            ("evil.example", ""),
            ("evil.example", "http://evil.example"),
            ("", ""),
            (CABLE, ""),
            ("attic.local", "http://evil.example"),
            ("attic.local", "http://192.168.1.9"),
            ("attic.local", "null"),
        ] {
            assert_eq!(asks(host, origin, true), Entry::Foreign, "{host} {origin}");
        }
        let with = |login: &str| door(80).ask(&request("attic.local", "", login), MIA, true, now);
        assert_eq!(with("bWlhOm1hZGUgdXA6MQ=="), Entry::In, "it may see more");
        assert_eq!(with("x"), Entry::Free);
        // who came in so cannot try one password after the other
        let mut door = door(80);
        let tries = (0..20).map(|_| door.again(b"no", MIA, now));
        assert!(tries
            .last()
            .is_some_and(|last| matches!(last, Entry::Wait(_))));
        assert!(matches!(door.again(b"made up:1", MIA, now), Entry::Wait(_)));
        // the network is not even asked for those
        let evil = request("evil.example", "", "");
        assert_eq!(door.ask(&evil, MIA, true, now), Entry::Foreign);
    }

    /// Whoever says in the network that it is `goggles.local`, and whatever the goggles are told that they are called.
    #[test]
    fn the_name_of_the_cable_opens_nothing_in_a_network() {
        let now = Instant::now();
        let mut door = door(80);
        for names in [&["attic"][..], &["goggles", "attic"], &["goggles"]] {
            let names: Vec<_> = names.iter().map(|n| n.to_string()).collect();
            door.named(&names);
            for host in ["goggles.local", "goggles.local:80", "goggles.local:7333"] {
                let with_login = request(host, "", "bWlhOm1hZGUgdXA6MQ==");
                for is_trusted in [false, true] {
                    let got = door.ask(&with_login, MIA, is_trusted, now);
                    assert_eq!(got, Entry::Foreign, "{host} {names:?}");
                }
                let link = door.by_link(&with_login, Way::Network, MIA, now, true);
                assert_eq!(link, Entry::Foreign, "{host} {names:?}");
            }
        }
        for (host, is) in [
            ("127.0.0.1", Entry::In),
            ("127.0.0.1:7333", Entry::Foreign),
            ("goggles.local", Entry::Foreign),
            ("attic.local", Entry::Foreign),
        ] {
            let link = request(host, "http://127.0.0.1", "");
            assert_eq!(door.by_link(&link, Way::Adb, MIA, now, true), is, "{host}");
        }
    }

    #[test]
    fn only_under_the_names_that_are_ours() {
        let now = Instant::now();
        let mut door = door(80);
        let mut asks = |first: &str, host: &str, origin: &str| {
            door.named(&[first.into(), "attic".into()]);
            let request = Request {
                host: host.into(),
                origin: origin.into(),
                ..right()
            };
            door.ask(&request, MIA, false, now) == Entry::In
        };
        assert!(!asks("", "mia.local", ""));
        assert!(!asks("", ".local", ""));
        for host in ["mia.local", "Mia.local:80", "attic.local", "192.168.1.9"] {
            assert!(asks("mia", host, ""), "{host}");
        }
        for host in [
            "mia",
            "mia-2.local",
            "mia.local:81",
            "mia.local.evil.example",
            "mia.evil.example",
        ] {
            assert!(!asks("mia", host, ""), "{host}");
        }
        assert!(asks("mia", "mia.local", "http://mia.local"));
        for origin in [
            "http://attic.local",
            "http://mia-2.local",
            "http://evil.example",
        ] {
            assert!(!asks("mia", "mia.local", origin), "{origin}");
        }
        // nobody else's, and none in doubt
        door.named(&[]);
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::Foreign);
        let mut asks = |first: &str, host: &str, origin: &str| {
            door.named(&[first.into()]);
            door.ask(
                &request(host, origin, "bWlhOm1hZGUgdXA6MQ=="),
                MIA,
                false,
                now,
            ) == Entry::In
        };
        // another one has it
        assert!(asks("mia-2", "mia-2.local", ""));
        assert!(!asks("mia-2", "mia.local", ""));
    }

    #[test]
    fn who_is_wrong_waits_longer_each_time() {
        let mut door = door(80);
        let mut now = Instant::now();
        for _ in 0..FREE {
            let got = door.ask(&wrong(), MIA, false, now);
            assert!(matches!(got, Entry::Wrong { .. }));
        }
        // also with the right one: else guessing on would tell
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::Wait(3));
        let mut waits = vec![];
        for _ in 0..7 {
            let wait = door.tries.wait(MIA, now).unwrap();
            waits.push(wait.as_secs());
            now += wait;
            let got = door.ask(&wrong(), MIA, false, now);
            assert!(matches!(got, Entry::Wrong { .. }));
        }
        assert_eq!(waits, [2, 4, 8, 16, 32, 64, 64]);
        now += LONGEST;
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::In);
        let got = door.ask(&wrong(), MIA, false, now);
        assert!(matches!(got, Entry::Wrong { .. }));
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::In);
    }

    #[test]
    fn many_addresses_do_not_help_and_do_not_lock_out() {
        let mut door = door(80);
        let start = Instant::now();
        assert_eq!(door.ask(&right(), MIA, false, start), Entry::In);
        let mut looked_at = 0;
        // ten tries a second for 100 seconds, each from another address
        for n in 0..1000u32 {
            let from = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + n));
            let now = start + Duration::from_millis(100) * n;
            let got = door.ask(&wrong(), from, false, now);
            looked_at += u32::from(matches!(got, Entry::Wrong { .. }));
            assert!(door.tries.peers.len() <= PEERS);
        }
        assert!((60..=71).contains(&looked_at), "{looked_at}");
        let now = start + Duration::from_secs(100);
        assert_eq!(
            door.ask(&right(), MIA, false, now),
            Entry::In,
            "it was in before"
        );
    }

    #[test]
    fn wrong_links_keep_nobody_from_logging_in_and_strangers_nobody_from_a_link() {
        let (mut door, now) = (door(80), Instant::now());
        let link = request("attic.local", "", "");
        for _ in 0..FREE {
            let got = door.by_link(&link, Way::Network, MIA, now, false);
            assert!(matches!(got, Entry::Wrong { .. }));
        }
        assert_eq!(
            door.by_link(&link, Way::Network, MIA, now, true),
            Entry::Wait(3)
        );
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::In);
        for n in 0..=255 {
            let from = Ipv4Addr::new(192, 168, 2, n).into();
            door.by_link(&link, Way::Network, from, now, false);
        }
        let other = Ipv4Addr::new(192, 168, 1, 8).into();
        assert_eq!(
            door.by_link(&link, Way::Network, other, now, true),
            Entry::In
        );
        assert!(!door.knows(other));
    }
}
