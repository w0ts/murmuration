//! Asks devices straight away, one by one. Some access points keep what goes to all from one half of the network: a Mac on
//! 5 GHz never heard our question from 2.4 GHz, and answered each one that went to it alone.
//!
//! Asked are those that were shown before, those that the system knows, and those that were heard. While the user looks at the
//! page also every address of our own network, slowly: else one that never spoke with the goggles would not be found. Of a
//! network with more than 254 addresses only those around ours.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::subnet::Subnet;

/// Those that the system has spoken with.
const NEIGHBOURS: &str = "/proc/net/arp";
/// Its flag for one that has answered.
const ANSWERED: u32 = 2;
const PORT: u16 = 5353;
const MOST: usize = 32;
const SHOWN_MOST: usize = 8;
/// With more of them than fit in there would be new ones all the time.
const KEEPS_EVERY: Duration = Duration::from_secs(300);
/// They do not all answer at once.
const COMES_IN: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_secs(300);
/// Home writes here which service's page is open, again and again.
const PAGE: &str = "/data/tinkerglass/run/home/page";
const PAGE_FRESH: Duration = Duration::from_secs(5);

/// Where to look for others.
#[derive(Clone)]
pub struct Near {
    pub known: Arc<dyn Fn() -> Vec<SocketAddrV4> + Send + Sync>,
    pub is_watched: Arc<dyn Fn() -> bool + Send + Sync>,
    /// The addresses of those that were shown before.
    pub shown: PathBuf,
}

impl Near {
    /// `kept`: a folder that stays.
    pub fn of_goggles(kept: &Path) -> Self {
        Near {
            known: Arc::new(|| listed(&fs::read_to_string(NEIGHBOURS).unwrap_or_default())),
            is_watched: Arc::new(|| is_open(Path::new(PAGE), "airplaytv")),
            shown: kept.join("shown"),
        }
    }
}

fn is_open(page: &Path, id: &str) -> bool {
    let at = fs::metadata(page).and_then(|m| m.modified());
    let is_fresh = at.is_ok_and(|at| at.elapsed().is_ok_and(|age| age < PAGE_FRESH));
    is_fresh && fs::read_to_string(page).is_ok_and(|open| open.trim() == id)
}

/// Its port is its own: answers to the one that all share would reach any of our programs.
pub struct Direct {
    socket: UdpSocket,
    near: Near,
    network: Subnet,
    port: u16,
    heard: BTreeMap<Ipv4Addr, Instant>,
    shown: BTreeSet<Ipv4Addr>,
    kept_at: Option<Instant>,
    new_since: Option<Instant>,
    sweep: Sweep,
}

impl Direct {
    /// `port`: where the others hear.
    pub fn open(address: Ipv4Addr, port: u16, near: Near) -> io::Result<Self> {
        let socket = UdpSocket::bind((address, 0))?;
        socket.set_nonblocking(true)?;
        let shown = fs::read_to_string(&near.shown).unwrap_or_default();
        let shown = shown.lines().filter_map(|line| line.parse().ok());
        Ok(Direct {
            socket,
            shown: shown.take(SHOWN_MOST).collect(),
            near,
            network: Subnet::of(address, Path::new("/")),
            port,
            heard: BTreeMap::new(),
            kept_at: None,
            new_since: None,
            sweep: Sweep::new(address),
        })
    }

    /// Somebody else has said something: from now on it is asked, too.
    pub fn heard(&mut self, from: IpAddr, now: Instant) {
        self.heard.retain(|_, at| now < *at + QUIET);
        if let IpAddr::V4(from) = from {
            let fits = self.heard.len() < MOST || self.heard.contains_key(&from);
            if fits && self.network.has(from.into()) {
                self.heard.insert(from, now);
            }
        }
    }

    /// Those in the list. They are asked at once the next time, also after a restart.
    pub fn shows(&mut self, listed: impl Iterator<Item = Ipv4Addr>, now: Instant) {
        if self.kept_at.is_some_and(|at| now < at + KEEPS_EVERY) {
            return;
        }
        let new: Vec<_> = listed.filter(|a| !self.shown.contains(a)).collect();
        if new.is_empty() || now < *self.new_since.get_or_insert(now) + COMES_IN {
            return;
        }
        self.new_since = None;
        self.kept_at = Some(now);
        // the new ones have to fit in
        while !self.shown.is_empty() && self.shown.len() + new.len() > SHOWN_MOST {
            self.shown.pop_first();
        }
        self.shown.extend(new.into_iter().take(SHOWN_MOST));
        let text: String = self.shown.iter().map(|a| format!("{a}\n")).collect();
        if let Err(e) = fs::write(&self.near.shown, text) {
            eprintln!("the devices shown are not kept: {e}");
        }
    }

    pub fn ask(&self, questions: &[Vec<u8>]) {
        let alone = self.shown.iter().chain(self.heard.keys());
        let mut all: BTreeSet<_> = alone.map(|a| SocketAddrV4::new(*a, self.port)).collect();
        all.extend((self.near.known)().into_iter().take(MOST));
        for to in all {
            questions.iter().for_each(|question| self.say(to, question));
        }
    }

    /// The next few addresses of the network, if the user looks. To be called every round.
    pub fn sweep(&mut self, question: &[u8], now: Instant) {
        for address in self.sweep.next(now, || (self.near.is_watched)()) {
            self.say(SocketAddrV4::new(address, self.port), question);
        }
    }

    /// One that cannot be reached is only not there.
    fn say(&self, to: SocketAddrV4, question: &[u8]) {
        if self.network.has((*to.ip()).into()) {
            let _ = self.socket.send_to(question, to);
        }
    }

    pub fn hear(&self, mut takes: impl FnMut(&[u8], SocketAddr)) {
        let mut message = [0; 9000];
        for _ in 0..4 * MOST {
            let Ok((long, from)) = self.socket.recv_from(&mut message) else {
                return;
            };
            takes(&message[..long], from);
        }
    }
}

/// All addresses beside ours, twice for each time that the page is opened.
struct Sweep {
    ours: Ipv4Addr,
    looks: Instant,
    /// When the page was opened, and how many addresses are done.
    open: Option<(Instant, u32)>,
    next: Instant,
}

impl Sweep {
    const EVERY: Duration = Duration::from_millis(50);
    const LOOKS: Duration = Duration::from_secs(1);
    const AGAIN: Duration = Duration::from_secs(30);
    const ALL: u32 = 254;
    /// After a pause it does not catch up.
    const AT_ONCE: usize = 5;

    fn new(ours: Ipv4Addr) -> Self {
        let now = Instant::now();
        Sweep {
            ours,
            looks: now,
            open: None,
            next: now,
        }
    }

    fn next(&mut self, now: Instant, is_watched: impl Fn() -> bool) -> Vec<Ipv4Addr> {
        if now >= self.looks {
            self.looks = now + Self::LOOKS;
            match (is_watched(), self.open) {
                (false, _) => self.open = None,
                (true, None) => (self.open, self.next) = (Some((now, 0)), now),
                (true, Some(_)) => {}
            }
        }
        let Some((since, mut done)) = self.open else {
            return vec![];
        };
        let mut all = vec![];
        while now >= self.next && all.len() < Self::AT_ONCE && done < 2 * Self::ALL {
            if done == Self::ALL && now < since + Self::AGAIN {
                break;
            }
            let [a, b, c, _] = self.ours.octets();
            let last = u8::try_from(done % Self::ALL + 1).unwrap_or_default();
            all.push(Ipv4Addr::new(a, b, c, last));
            done += 1;
            self.next += Self::EVERY;
        }
        self.next = self.next.max(now);
        self.open = Some((since, done));
        all.retain(|address| *address != self.ours);
        all
    }
}

fn listed(all: &str) -> Vec<SocketAddrV4> {
    let one = |line: &str| {
        let mut words = line.split_whitespace();
        let address: Ipv4Addr = words.next()?.parse().ok()?;
        let flags = u32::from_str_radix(words.nth(1)?.strip_prefix("0x")?, 16).ok()?;
        (flags & ANSWERED != 0).then_some(SocketAddrV4::new(address, PORT))
    };
    all.lines().filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    const HOME: Ipv4Addr = Ipv4Addr::LOCALHOST;

    fn direct(folder: &Folder) -> Direct {
        let near = Near {
            known: Arc::new(Vec::new),
            is_watched: Arc::new(|| false),
            shown: folder.0.join("shown"),
        };
        Direct::open(HOME, PORT, near).unwrap()
    }

    #[test]
    fn only_those_that_have_answered() {
        let all =
            "IP address       HW type     Flags       HW address            Mask     Device\n\
                   192.168.1.3      0x1         0x2         02:00:00:00:00:03     *        wlan0\n\
                   192.168.1.4      0x1         0x0         00:00:00:00:00:00     *        wlan0\n\
                   damaged\n";
        assert_eq!(listed(all), ["192.168.1.3:5353".parse().unwrap()]);
    }

    #[test]
    fn those_heard_are_of_our_network_and_have_an_end() {
        let folder = Folder::new("near-heard");
        let (mut direct, now) = (direct(&folder), Instant::now());
        direct.heard([10, 0, 0, 1].into(), now);
        assert!(direct.heard.is_empty());
        for n in 0..200 {
            direct.heard([127, 0, 0, n / 2].into(), now);
        }
        assert_eq!(direct.heard.len(), MOST);
        direct.heard([127, 0, 0, 200].into(), now + QUIET);
        assert_eq!(direct.heard.len(), 1);
    }

    #[test]
    fn those_shown_are_known_the_next_time() {
        let folder = Folder::new("near-shown");
        let one = |n| Ipv4Addr::new(127, 0, 0, n);
        let now = Instant::now();
        let mut first = direct(&folder);
        first.shows((1..=1).map(one), now);
        assert!(!folder.0.join("shown").exists());
        // others come a moment later
        first.shows((1..=3).map(one), now + COMES_IN);
        let mut next = direct(&folder);
        assert_eq!(next.shown, (1..=3).map(one).collect());
        // too many of them: not written all the time
        let written = |direct: &mut Direct, at| {
            let _ = fs::remove_file(folder.0.join("shown"));
            direct.shows((4..=20).map(one), now + at);
            direct.shows((4..=20).map(one), now + at + COMES_IN);
            folder.0.join("shown").exists()
        };
        assert!(written(&mut next, Duration::ZERO) && next.shown.len() == SHOWN_MOST);
        assert!(!written(&mut next, KEEPS_EVERY / 2));
        assert!(written(&mut next, 2 * KEEPS_EVERY));
    }

    #[test]
    fn it_goes_through_the_network_slowly_and_only_while_the_page_is_open() {
        let ours = Ipv4Addr::new(192, 168, 1, 7);
        let mut sweep = Sweep::new(ours);
        let began = Instant::now();
        let mut run = |from: u64, to: u64, open: bool| -> Vec<(u64, Ipv4Addr)> {
            let rounds = (from * 5..to * 5).map(|n| n * 200);
            let mut at = |ms| {
                let now = began + Duration::from_millis(ms);
                sweep.next(now, || open).into_iter().map(move |a| (ms, a))
            };
            rounds.flat_map(|ms| at(ms).collect::<Vec<_>>()).collect()
        };
        assert!(run(0, 60, false).is_empty());
        let all = run(60, 200, true);
        let first = all.iter().filter(|(ms, _)| *ms < 90_000).count();
        assert_eq!((first, all.len()), (253, 2 * 253));
        assert!(all
            .iter()
            .all(|(_, a)| *a != ours && a.octets()[..3] == [192, 168, 1]));
        let in_a_second = |s: u64| all.iter().filter(|(ms, _)| ms / 1000 == s).count();
        assert!((60..200).all(|s| in_a_second(s) <= 21));
        // closed and opened again
        assert!(run(200, 210, false).is_empty());
        assert_eq!(run(210, 230, true).len(), 253);
    }

    #[test]
    fn home_says_which_page_is_open() {
        let folder = Folder::new("near-page");
        let page = folder.0.join("page");
        assert!(!is_open(&page, "airplaytv"));
        fs::write(&page, "airplaytv\n").unwrap();
        assert!(is_open(&page, "airplaytv") && !is_open(&page, "airplay"));
        let old = std::time::SystemTime::now() - 2 * PAGE_FRESH;
        fs::File::options()
            .write(true)
            .open(&page)
            .unwrap()
            .set_modified(old)
            .unwrap();
        assert!(!is_open(&page, "airplaytv"));
    }
}
