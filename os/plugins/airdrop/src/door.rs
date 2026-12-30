//! Who comes in: over the USB cable and in a network that the user trusts everybody, else with the user name and password of the whole
//! device. And only pages of ours. All this is asked before anything else of a request counts.

use std::net::{IpAddr, Ipv4Addr};
use std::time::{Duration, Instant};

use tg_plugin::login::Login;

use crate::http::Request;

/// What the page is called over the USB cable, the same on every computer: `adb` carries this port of it to us. The Mac app
/// (tools/mirror, `CablePage.swift`) and tools/web-page.sh say the same.
pub const CABLE: &str = "goggles.localhost:7333";
/// The usual port of that computer, as a browser writes it: the Mac app leads it to the one above.
pub const CABLE_SHORT: &str = "goggles.localhost";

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
    /// As a browser sends it.
    login: Vec<u8>,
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
    pub fn new(login: &Login, address: Ipv4Addr, port: u16, host: &str) -> Self {
        let host = host.to_ascii_lowercase();
        let names = [address.to_string(), host];
        Door {
            login: base64(format!("{}:{}", login.user, login.password).as_bytes()),
            user: login.user.clone(),
            hosts: written(&names, port),
            names: vec![],
            port,
            tries: Tries::new(ALL_FREE),
            // nobody finds one, however many devices they have, and all together would keep out who has the right one
            links: Tries::new(u32::MAX),
        }
    }

    /// Without `.local`. Those before no longer count.
    pub fn named(&mut self, names: &[String]) {
        let names = names.iter().filter(|n| !n.is_empty());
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
        let is_known = self.hosts.contains(&host) || self.names.contains(&host);
        self.enter(request, is_known, peer, is_trusted, now)
    }

    /// Over the USB cable: there we have one name, with that port and without, and that name nowhere else. Nobody has to log in: who
    /// may use `adb` may do everything already.
    pub fn ask_cable(&mut self, request: &Request, peer: IpAddr, now: Instant) -> Entry {
        let is_known = [CABLE, CABLE_SHORT].contains(&&*host_of(request));
        self.enter(request, is_known, peer, true, now)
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
        over_cable: bool,
        peer: IpAddr,
        now: Instant,
        opens: bool,
    ) -> Entry {
        let host = host_of(request);
        let is_known = if over_cable {
            [CABLE, CABLE_SHORT].contains(&&*host)
        } else {
            self.hosts.contains(&host) || self.names.contains(&host)
        };
        if !is_known || !is_ours(request, &host) {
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

    /// Whether this device had the right login once.
    pub fn knows(&self, peer: IpAddr) -> bool {
        self.tries
            .peers
            .iter()
            .any(|p| p.known && p.address == peer)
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
        if is_same(&self.login, login) {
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
        let mut door = Door::new(&login, Ipv4Addr::new(192, 168, 1, 9), port, "attic");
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
            (door(80).ask_cable(&request, MIA, now), over_wifi)
        };
        for (host, origin) in [
            (CABLE, ""),
            ("Goggles.localhost:7333", ""),
            (CABLE, "http://goggles.localhost:7333"),
            (CABLE_SHORT, ""),
            ("GOGGLES.localhost", ""),
            (CABLE_SHORT, "http://goggles.localhost"),
        ] {
            assert_eq!(asks(host, origin), (Entry::In, Entry::Foreign), "{host}");
        }
        for (host, origin) in [
            ("", ""),
            ("goggles.localhost:7334", ""),
            ("goggles.localhost:80", ""),
            ("goggles.localhost.", ""),
            ("goggles.localhost.evil.example", ""),
            ("evil.goggles.localhost", ""),
            ("localhost", ""),
            ("127.0.0.1", ""),
            ("[::1]", ""),
            // another port is another page
            (CABLE, "http://goggles.localhost"),
            (CABLE_SHORT, "http://goggles.localhost:7333"),
            (CABLE_SHORT, "http://goggles.localhost:8080"),
            (CABLE_SHORT, "https://goggles.localhost"),
            (CABLE_SHORT, "http://localhost"),
            (CABLE_SHORT, "null"),
            ("localhost:7333", ""),
            ("127.0.0.1:7333", ""),
            ("attic.local", ""),
            ("goggles.localhost:7333.evil.example", ""),
            (CABLE, "http://evil.example"),
            (CABLE, "http://localhost:7333"),
        ] {
            assert_eq!(asks(host, origin).0, Entry::Foreign, "{host} {origin}");
        }
        let none = request(CABLE, "", "");
        assert_eq!(door(80).ask_cable(&none, MIA, now), Entry::Free);
        // a browser may still send an old one
        let old = request(CABLE, "", "x");
        assert_eq!(door(80).ask_cable(&old, MIA, now), Entry::Free);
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

    #[test]
    fn only_under_the_shared_name_that_is_ours() {
        let now = Instant::now();
        let mut door = door(80);
        let mut asks = |shared: &str, host: &str, origin: &str| {
            door.named(&[shared.into(), "attic".into()]);
            let request = Request {
                host: host.into(),
                origin: origin.into(),
                ..right()
            };
            door.ask(&request, MIA, false, now) == Entry::In
        };
        assert!(!asks("", "goggles.local", ""));
        assert!(!asks("", ".local", ""));
        for host in [
            "goggles.local",
            "Goggles.local:80",
            "attic.local",
            "192.168.1.9",
        ] {
            assert!(asks("goggles", host, ""), "{host}");
        }
        for host in [
            "goggles",
            "goggles-2.local",
            "goggles.local:81",
            "goggles.local.evil.example",
            "goggles.evil.example",
        ] {
            assert!(!asks("goggles", host, ""), "{host}");
        }
        assert!(asks("goggles", "goggles.local", "http://goggles.local"));
        for origin in [
            "http://attic.local",
            "http://goggles-2.local",
            "http://evil.example",
        ] {
            assert!(!asks("goggles", "goggles.local", origin), "{origin}");
        }
        // nobody else's, and none in doubt
        door.named(&[]);
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::Foreign);
        let mut asks = |shared: &str, host: &str, origin: &str| {
            door.named(&[shared.into()]);
            door.ask(
                &request(host, origin, "bWlhOm1hZGUgdXA6MQ=="),
                MIA,
                false,
                now,
            ) == Entry::In
        };
        // another one has it
        assert!(asks("goggles-2", "goggles-2.local", ""));
        assert!(!asks("goggles-2", "goggles.local", ""));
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
            let got = door.by_link(&link, false, MIA, now, false);
            assert!(matches!(got, Entry::Wrong { .. }));
        }
        assert_eq!(door.by_link(&link, false, MIA, now, true), Entry::Wait(3));
        assert_eq!(door.ask(&right(), MIA, false, now), Entry::In);
        for n in 0..=255 {
            let from = Ipv4Addr::new(192, 168, 2, n).into();
            door.by_link(&link, false, from, now, false);
        }
        let other = Ipv4Addr::new(192, 168, 1, 8).into();
        assert_eq!(door.by_link(&link, false, other, now, true), Entry::In);
        assert!(!door.knows(other));
    }
}
