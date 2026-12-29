//! Which TVs are in this network. They answer to a question that goes to all (see [`crate::mdns`]).

use std::collections::BTreeMap;
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::near::Direct;
use super::own::Own;
use crate::announce::Sockets;
use crate::mdns::{
    header, name, same, write, Name, Reader, A, ANY, INTERNET, PTR, QUESTIONS_MAX, RECORDS_MAX,
    SRV, TXT,
};
use crate::session::Running;
use crate::stop::Stop;

/// An address of version 6.
const AAAA: u16 = 28;
pub const AIRPLAY: &str = "_airplay._tcp.local";
/// Our own, for goggles that show a Mac's screen.
pub const GOGGLES: &str = "_tg-screen._tcp.local";
/// Every device with any service answers to this one, also a Mac that does not wait for AirPlay.
const ANYBODY: &str = "_services._dns-sd._udp.local";
const WAIT: Duration = Duration::from_millis(200);
/// Often at first: the list shall fill while the user looks at it.
const ASKS_FIRST: Duration = Duration::from_secs(1);
const ASKS_LATER: Duration = Duration::from_secs(15);
const FIRST_ONES: u32 = 3;
/// It did not answer for a few times: it is gone.
const FORGOTTEN: Duration = Duration::from_secs(50);
const TVS_MAX: usize = 16;
/// More than TVs: the ones of before go with the next question.
const HOSTS_MAX: usize = 32;
const NAME_MAX: usize = 40;
/// Until the first answers have to be there. After the first questions, with time for one that is lost.
const ANSWERS_IN: Duration = Duration::from_secs(12);

#[derive(Clone, Debug, PartialEq)]
pub struct Tv {
    /// Its own, and always the same.
    pub id: String,
    pub name: String,
    pub address: SocketAddrV4,
    pub features: u64,
}

impl Tv {
    /// Goggles that did not have to be found.
    pub fn goggles(address: SocketAddrV4) -> Self {
        Tv {
            id: address.to_string(),
            name: "the goggles".into(),
            address,
            features: crate::info::features(true),
        }
    }

    /// Whether it offers just what goggles do. An older version of ours was among Apple's.
    pub fn is_goggles(&self) -> bool {
        [true, false]
            .map(crate::info::features)
            .contains(&self.features)
    }
}

pub struct Finder {
    known: Arc<Mutex<Known>>,
    _running: Running,
}

impl Finder {
    /// `kind`: of service, as [`AIRPLAY`]. `address`: ours, in the network to look in. `group`: as in [`Sockets::open`].
    /// `own`: what is never found.
    pub fn start(kind: &str, address: Ipv4Addr, group: SocketAddrV4, own: Own) -> io::Result<Self> {
        let sockets = Sockets::open(address, group)?;
        let direct = Direct::open(address, group.port(), own.near.clone())?;
        let known = Arc::new(Mutex::new(Known::of(kind)));
        let (stop, fills) = (Stop::default(), known.clone());
        let until = stop.clone();
        let running = Running::start(stop, move || {
            if let Err(e) = look(&sockets, direct, address, &fills, &own, &until) {
                eprintln!("looking for TVs ended: {e}");
            }
        })?;
        Ok(Finder {
            known,
            _running: running,
        })
    }

    pub fn tvs(&self) -> Vec<Tv> {
        let known = self.known.lock();
        known.unwrap_or_else(PoisonError::into_inner).tvs()
    }

    /// None is known, and nobody in the network was heard, whatever they said.
    pub fn is_deaf(&self) -> bool {
        let known = self.known.lock();
        known
            .unwrap_or_else(PoisonError::into_inner)
            .is_deaf(Instant::now())
    }
}

fn look(
    sockets: &Sockets,
    mut direct: Direct,
    address: Ipv4Addr,
    known: &Mutex<Known>,
    own: &Own,
    stop: &Stop,
) -> io::Result<()> {
    let known = || known.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut asked, mut next) = (0, Instant::now());
    while !stop.is_over() {
        let now = Instant::now();
        if now >= next {
            let ids = own.ids();
            known().ids = ids;
            known().forget(now);
            let mut questions = vec![known().question()];
            if !known().has_heard() {
                questions.push([header(0, 0, 1, 0), ask(&name(ANYBODY), PTR)].concat());
            }
            questions.iter().for_each(|q| sockets.say(q));
            direct.ask(&questions);
            asked += 1;
            next = now
                + if asked <= FIRST_ONES {
                    ASKS_FIRST
                } else {
                    ASKS_LATER
                };
        }
        direct.sweep(&known().question(), now);
        let mut others = vec![];
        let mut takes = |message: &[u8], from: SocketAddr| {
            // our own questions come back to us
            let is_other = from.ip() != address && !(own.has)(from.ip());
            let now = Instant::now();
            let mut known = known();
            if is_other {
                known.heard = now;
                others.push(from.ip());
            }
            known.learn(message, now, &*own.has);
        };
        sockets.hear(WAIT, &mut takes)?;
        direct.hear(&mut takes);
        others.into_iter().for_each(|from| direct.heard(from, now));
        direct.shows(known().tvs().iter().map(|tv| *tv.address.ip()), now);
    }
    Ok(())
}

/// What the network said so far. The keys are names in small letters.
struct Known {
    kind: Name,
    services: BTreeMap<Name, Service>,
    /// Only those that a service names: a network can have many more.
    hosts: BTreeMap<Name, Host>,
    /// What our own receiver calls itself.
    ids: Vec<String>,
    began: Instant,
    /// When somebody else said something, about anything. Before that: when it began.
    heard: Instant,
}

impl Known {
    fn of(kind: &str) -> Self {
        let now = Instant::now();
        Known {
            kind: name(kind),
            services: BTreeMap::new(),
            hosts: BTreeMap::new(),
            ids: vec![],
            began: now,
            heard: now,
        }
    }
}

#[derive(Default)]
struct Host {
    address: Option<Ipv4Addr>,
    /// At least one of its addresses is ours, so it is the goggles.
    ours: bool,
}

struct Service {
    full: Name,
    seen: Instant,
    place: Option<(Name, u16)>,
    text: Option<BTreeMap<String, String>>,
}

struct Record {
    name: Name,
    /// It says goodbye.
    ends: bool,
    data: Data,
}

enum Data {
    Service(Name),
    Place(Name, u16),
    Text(BTreeMap<String, String>),
    Address(IpAddr),
    Other,
}

fn ask(name: &Name, kind: u16) -> Vec<u8> {
    [write(name), [kind, INTERNET].map(u16::to_be_bytes).concat()].concat()
}

fn small(name: &Name) -> Name {
    name.iter().map(|l| l.to_ascii_lowercase()).collect()
}

impl Host {
    fn is_known(&self) -> bool {
        self.ours || self.address.is_some()
    }
}

impl Known {
    fn has_heard(&self) -> bool {
        self.heard != self.began
    }

    fn is_deaf(&self, now: Instant) -> bool {
        let longest = if self.has_heard() {
            FORGOTTEN
        } else {
            ANSWERS_IN
        };
        now.saturating_duration_since(self.heard) >= longest && self.tvs().is_empty()
    }

    fn question(&self) -> Vec<u8> {
        let unknown = self.services.values();
        let unknown = unknown.filter(|s| s.place.is_none() || s.text.is_none());
        let mut asks: Vec<(Name, u16)> = vec![(self.kind.clone(), PTR)];
        asks.extend(unknown.map(|s| (s.full.clone(), ANY)));
        let unknown = self
            .named()
            .filter(|host| !self.hosts.get(*host).is_some_and(Host::is_known));
        asks.extend(unknown.map(|host| (host.clone(), A)));
        let mut out = header(0, 0, asks.len() as u16, 0);
        for (name, kind) in &asks {
            out.extend(ask(name, *kind));
        }
        out
    }

    fn named(&self) -> impl Iterator<Item = &Name> {
        let places = self.services.values().filter_map(|s| s.place.as_ref());
        places.map(|(host, _)| host)
    }

    fn forget(&mut self, now: Instant) {
        self.services.retain(|_, s| now < s.seen + FORGOTTEN);
        let mut hosts = std::mem::take(&mut self.hosts);
        hosts.retain(|host, _| self.named().any(|named| named == host));
        self.hosts = hosts;
    }

    fn learn(&mut self, message: &[u8], now: Instant, is_ours: &dyn Fn(IpAddr) -> bool) {
        // an address may stand before the service that it is for
        let mut addresses = vec![];
        for record in records(message).unwrap_or_default() {
            match record.data {
                Data::Service(full) if same(&record.name, &self.kind) => {
                    self.service(full, record.ends, now, |_| {});
                }
                Data::Place(host, port) => {
                    let place = Some((small(&host), port));
                    self.service(record.name, record.ends, now, |s| s.place = place);
                }
                Data::Text(text) => {
                    self.service(record.name, record.ends, now, |s| s.text = Some(text));
                }
                Data::Address(address) => {
                    addresses.push((small(&record.name), address));
                }
                _ => {}
            }
        }
        for (host, address) in addresses {
            let fits = self.hosts.len() < HOSTS_MAX || self.hosts.contains_key(&host);
            if fits && self.named().any(|named| *named == host) {
                let host = self.hosts.entry(host).or_default();
                host.ours |= is_ours(address);
                if let IpAddr::V4(address) = address {
                    host.address = Some(address);
                }
            }
        }
    }

    fn service(&mut self, full: Name, ends: bool, now: Instant, set: impl FnOnce(&mut Service)) {
        // its own name, then the kind
        if full.len() != 4 || !same(&full[1..].to_vec(), &self.kind) {
            return;
        }
        let key = small(&full);
        if ends {
            self.services.remove(&key);
        } else if self.services.len() < TVS_MAX || self.services.contains_key(&key) {
            let service = self.services.entry(key).or_insert(Service {
                full,
                seen: now,
                place: None,
                text: None,
            });
            service.seen = now;
            set(service);
        }
    }

    fn is_own(&self, id: &str) -> bool {
        self.ids.iter().any(|own| own.eq_ignore_ascii_case(id))
    }

    /// Those that we know enough of, without the goggles themselves.
    fn tvs(&self) -> Vec<Tv> {
        let tv = |s: &Service| {
            let (host, port) = s.place.as_ref()?;
            let host = self.hosts.get(host).filter(|host| !host.ours)?;
            let address = host.address?;
            // a home network, and nobody who sends us out of it
            let near = address.is_private() || address.is_link_local() || address.is_loopback();
            let text = s.text.as_ref().filter(|_| near && *port > 0)?;
            let is_own = |key| text.get(key).is_some_and(|id| self.is_own(id));
            if is_own("deviceid") || is_own("pi") {
                return None;
            }
            let shown = String::from_utf8_lossy(&s.full[0]);
            let shown = shown.chars().filter(|c| !c.is_control()).take(NAME_MAX);
            Some(Tv {
                id: text.get("deviceid")?.chars().take(NAME_MAX).collect(),
                name: shown.collect(),
                address: SocketAddrV4::new(address, *port),
                features: features(text.get("features")?)?,
            })
        };
        self.services.values().filter_map(tv).collect()
    }
}

/// `0x<low>,0x<high>`
fn features(text: &str) -> Option<u64> {
    let part = |t: &str| u32::from_str_radix(t.trim().strip_prefix("0x")?, 16).ok();
    let (low, high) = text.split_once(',').unwrap_or((text, "0x0"));
    Some(u64::from(part(high)?) << 32 | u64::from(part(low)?))
}

/// Of an answer. `None`: it is broken, or a question.
fn records(message: &[u8]) -> Option<Vec<Record>> {
    let mut reader = Reader {
        all: message,
        at: 2,
    };
    let is_answer = reader.short()? & 0x8000 != 0;
    let questions = reader.short()?;
    let count = [reader.short()?, reader.short()?, reader.short()?];
    let count: u32 = count.map(u32::from).iter().sum();
    if !is_answer || questions > QUESTIONS_MAX || count > RECORDS_MAX.into() {
        return None;
    }
    for _ in 0..questions {
        reader.name()?;
        reader.at += 4;
    }
    (0..count).map(|_| record(&mut reader)).collect()
}

fn record(reader: &mut Reader) -> Option<Record> {
    let (name, kind) = (reader.name()?, reader.short()?);
    reader.short()?;
    let ends = (reader.short()?, reader.short()?) == (0, 0);
    let long = usize::from(reader.short()?);
    let start = reader.at;
    let bytes = reader.all.get(start..start + long)?;
    let data = match kind {
        PTR => Data::Service(reader.name()?),
        SRV => {
            reader.at += 4;
            let port = reader.short()?;
            Data::Place(reader.name()?, port)
        }
        TXT => Data::Text(text(bytes)),
        A => Data::Address(Ipv4Addr::from(<[u8; 4]>::try_from(bytes).ok()?).into()),
        AAAA => Data::Address(Ipv6Addr::from(<[u8; 16]>::try_from(bytes).ok()?).into()),
        _ => Data::Other,
    };
    reader.at = start + long;
    Some(Record { name, ends, data })
}

/// Pieces of `name=value`, each with its length in front.
fn text(mut from: &[u8]) -> BTreeMap<String, String> {
    let mut all = BTreeMap::new();
    while let [long, rest @ ..] = from {
        let Some((piece, rest)) = rest.split_at_checked((*long).into()) else {
            break;
        };
        let piece = String::from_utf8_lossy(piece);
        if let Some((name, value)) = piece.split_once('=') {
            all.insert(name.to_ascii_lowercase(), value.to_string());
        }
        from = rest;
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keyring::{self, Keyring};
    use crate::mdns;
    use crate::testing::{damaged, Folder};

    fn tv(name: &str, address: [u8; 4]) -> mdns::Service {
        mdns::Service {
            name: name.into(),
            kind: "_airplay._tcp",
            host: format!("host-{}", address[3]),
            address: address.into(),
            port: 7000,
            text: [
                "deviceid=AA:01",
                "features=0x4A7FDFD5,0x3C177FDE",
                "flags=0x244",
            ]
            .map(String::from)
            .into(),
        }
    }

    fn nobody(_: IpAddr) -> bool {
        false
    }

    /// The goggles answer their own question. Others may have the same name.
    #[test]
    fn the_goggles_do_not_find_themselves() {
        let folder = Folder::new("find-own");
        let ring = Keyring::open(&folder.0).unwrap();
        let now = Instant::now();
        let goggles = |address, ring: &Keyring| mdns::Service {
            text: crate::info::record(ring, true),
            ..tv("Goggles", address)
        };
        let ours = |a: IpAddr| a == IpAddr::from([10, 0, 0, 7]);
        // by the identity, whatever the address
        let mut known = Known {
            ids: keyring::identity(&folder.0).unwrap(),
            ..Known::of(AIRPLAY)
        };
        known.learn(
            &goggles([10, 0, 0, 9], &ring).announcement(true),
            now,
            &ours,
        );
        assert!(known.tvs().is_empty() && known.services.len() == 1);
        // by the address, when the identity is not known
        let mut known = Known::of(AIRPLAY);
        known.learn(
            &goggles([10, 0, 0, 7], &ring).announcement(true),
            now,
            &ours,
        );
        assert!(known.tvs().is_empty() && known.services.len() == 1);
        // other goggles with the same name
        let other = Folder::new("find-other");
        let other = Keyring::open(&other.0).unwrap();
        let mut known = Known {
            ids: keyring::identity(&folder.0).unwrap(),
            ..Known::of(AIRPLAY)
        };
        known.learn(
            &goggles([10, 0, 0, 8], &other).announcement(true),
            now,
            &ours,
        );
        assert_eq!(known.tvs().len(), 1);
    }

    #[test]
    fn one_address_of_ours_is_enough() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        known.learn(
            &tv("Goggles", [10, 0, 0, 9]).announcement(true),
            now,
            &nobody,
        );
        assert_eq!(known.tvs().len(), 1);
        let ours: Ipv6Addr = "fe80::1".parse().unwrap();
        let host = vec![b"host-9".to_vec(), b"local".to_vec()];
        let head = [AAAA, INTERNET, 0, 120, 16].map(u16::to_be_bytes).concat();
        let record = [
            header(0, 0x8400, 0, 1),
            write(&host),
            head,
            ours.octets().into(),
        ]
        .concat();
        known.learn(&record, now, &|a| a == IpAddr::from(ours));
        assert!(known.tvs().is_empty());
    }

    /// As one with macOS 27 says it.
    #[test]
    fn a_mac_stands_beside_us() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        let mut mac = tv("Mac", [10, 0, 0, 3]);
        mac.text[1] = "features=0x4A7FCFD5,0x38174FDE".into();
        known.learn(&mac.announcement(true), now, &nobody);
        assert!(crate::tv::fits(&known.tvs()[0]));
    }

    /// Others ask and answer all the time: not a word means that nothing arrives.
    #[test]
    fn it_knows_when_nobody_is_heard() {
        let mut known = Known::of(AIRPLAY);
        let began = known.began;
        assert!(!known.is_deaf(began + ANSWERS_IN / 2));
        assert!(known.is_deaf(began + ANSWERS_IN));
        known.heard = began + ANSWERS_IN;
        assert!(!known.is_deaf(known.heard + ANSWERS_IN));
        assert!(known.is_deaf(known.heard + FORGOTTEN));
    }

    #[test]
    fn a_tv_comes_and_goes() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        let living = tv("Living. Room\n", [192, 168, 1, 20]);
        known.learn(&living.announcement(true), now, &nobody);
        let found = known.tvs();
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].id.as_str()),
            ("Living. Room", "AA:01")
        );
        assert_eq!(found[0].address, "192.168.1.20:7000".parse().unwrap());
        assert_eq!(found[0].features, 0x3c17_7fde_4a7f_dfd5);
        known.learn(&living.announcement(false), now, &nobody);
        assert!(known.tvs().is_empty());
        known.learn(&living.announcement(true), now, &nobody);
        known.forget(now + FORGOTTEN);
        assert!(known.tvs().is_empty());
    }

    #[test]
    fn addresses_outside_are_not_taken_and_the_list_has_an_end() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        known.learn(&tv("Far", [8, 8, 8, 8]).announcement(true), now, &nobody);
        assert!(known.tvs().is_empty());
        for n in 0..100 {
            let one = tv(&format!("TV {n}"), [10, 0, 0, n]);
            known.learn(&one.announcement(true), now, &nobody);
        }
        assert!(known.services.len() == TVS_MAX && known.hosts.len() <= TVS_MAX);
    }

    #[test]
    fn others_take_no_place_and_a_missing_address_is_asked_for() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        for n in 0..100 {
            let mut other = tv(&format!("Printer {n}"), [10, 0, 0, n]);
            other.kind = "_printer._tcp";
            known.learn(&other.announcement(true), now, &nobody);
        }
        assert!(known.hosts.is_empty());
        known.learn(&tv("TV", [10, 0, 0, 200]).announcement(true), now, &nobody);
        assert_eq!(known.tvs().len(), 1);
        known.hosts.clear();
        assert_eq!((known.question()[5], known.tvs().len()), (2, 0));
    }

    #[test]
    fn what_is_missing_is_asked_for() {
        let (mut known, now) = (Known::of(AIRPLAY), Instant::now());
        assert_eq!(known.question()[5], 1);
        let full = [vec![b"TV".to_vec()], name(AIRPLAY)].concat();
        known.service(full, false, now, |_| {});
        assert_eq!(known.question()[5], 2);
        assert!(known.tvs().is_empty());
        let answer = tv("TV", [10, 0, 0, 2]).answer(&known.question(), false);
        known.learn(&answer.unwrap().message, now, &nobody);
        assert_eq!((known.question()[5], known.tvs().len()), (1, 1));
    }

    #[test]
    fn damaged_answers_never_crash() {
        let good = tv("TV", [10, 0, 0, 2]).announcement(true);
        let mut known = Known::of(AIRPLAY);
        for bad in damaged(&good, 20_000) {
            known.learn(&bad, Instant::now(), &nobody);
        }
        assert!(known.services.len() <= TVS_MAX);
        let _ = known.tvs();
    }
}
