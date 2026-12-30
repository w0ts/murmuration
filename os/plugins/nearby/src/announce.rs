//! Makes a service of the goggles appear in the lists of phones and computers, on the network of the Network plugin only.

use std::cell::Cell;
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::net::{bind, socket, sockopt, AddressFamily, SocketType};
use tg_air::Air;

use crate::direct::Direct;
use crate::mdns::{Reply, Service};
use crate::pace::{Pace, Way};
use crate::subnet::Subnet;

/// Where all devices listen for it.
pub const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);
const ROOT: &str = "/";
const LOOKS: u32 = 3;
const BETWEEN_LOOKS: Duration = Duration::from_millis(250);
/// Some were not listening the first time.
const AGAIN: Duration = Duration::from_secs(1);
/// Wi-Fi may lose a question that goes to everybody. So we are in the lists without one.
const EVERY: Duration = Duration::from_secs(60);
const WAIT: Duration = Duration::from_millis(200);
const NAMES_MAX: u32 = 9;
const LONGEST: usize = 9000;
/// An aircraft is noticed so much later.
const LOOKS_AGAIN: Duration = Duration::from_secs(1);
/// One that cannot be sent is told only so often.
const COMPLAINS_AGAIN: Duration = Duration::from_secs(60);

/// What goes on, for who wants to log it.
pub enum Told<'a> {
    /// The name may have a number at its end: another one had it already.
    Announced(&'a str),
    Answered(IpAddr),
}

pub struct Announcer {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

pub struct Sockets {
    /// Hears what goes to all.
    all: UdpSocket,
    /// Speaks, and hears what goes to us alone.
    own: UdpSocket,
    group: SocketAddrV4,
    complained: Cell<Option<Instant>>,
}

impl Announcer {
    /// `group`: [`GROUP`]; the tests have an address on this computer instead. `near`: who gets an answer. `broken`: when it
    /// ends by itself, and nobody finds us any more.
    pub fn start(
        service: Service,
        group: SocketAddrV4,
        near: Subnet,
        tell: impl Fn(Told) + Send + 'static,
        broken: impl FnOnce(io::Error) + Send + 'static,
    ) -> io::Result<Self> {
        let sockets = Sockets::open(service.address, group)?;
        Self::with(move |over| {
            if let Err(e) = sockets.run(service, near, over, &tell) {
                broken(e);
            }
        })
    }

    /// `run` ends soon after it is told that it is over.
    pub fn with(run: impl FnOnce(&AtomicBool) + Send + 'static) -> io::Result<Self> {
        let over = Arc::new(AtomicBool::new(false));
        let until = over.clone();
        let run = move || run(&until);
        let thread = thread::Builder::new().name("announce".into()).spawn(run)?;
        Ok(Announcer {
            over,
            thread: Some(thread),
        })
    }
}

impl Drop for Announcer {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the announcing thread crashed");
        }
    }
}

/// Other programs may use the same port.
fn shared(address: SocketAddrV4) -> io::Result<UdpSocket> {
    let socket = socket(AddressFamily::INET, SocketType::DGRAM, None)?;
    sockopt::set_socket_reuseaddr(&socket, true)?;
    // a Mac lets two sockets have the same address only with this one
    #[cfg(target_os = "macos")]
    sockopt::set_socket_reuseport(&socket, true)?;
    bind(&socket, &address)?;
    let socket = UdpSocket::from(socket);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

impl Sockets {
    pub fn open(address: Ipv4Addr, group: SocketAddrV4) -> io::Result<Self> {
        let all = shared(group)?;
        let mut port = group.port();
        if group.ip().is_multicast() {
            all.join_multicast_v4(group.ip(), &address)?;
        } else {
            port = 0;
        }
        let own = shared(SocketAddrV4::new(address, port))?;
        sockopt::set_ip_multicast_if(&own, &address)?;
        // as the standard wants it: receivers may check that it did not come from far away
        sockopt::set_ip_multicast_ttl(&own, 255)?;
        own.set_ttl(255)?;
        Ok(Sockets {
            all,
            own,
            group,
            complained: Cell::new(None),
        })
    }

    fn run(
        &self,
        service: Service,
        near: Subnet,
        over: &AtomicBool,
        tell: &impl Fn(Told),
    ) -> io::Result<()> {
        let Some(service) = self.free_name(service, over)? else {
            return Ok(());
        };
        let mut line = Line::open(self, service.address, near);
        line.say(&service.announcement(true));
        tell(Told::Announced(&service.name));
        let mut again = Instant::now() + AGAIN;
        while !over.load(Ordering::Acquire) {
            if Instant::now() > again && line.repeat(&service.announcement(true)) {
                again = Instant::now() + EVERY;
            }
            line.listen(WAIT, |message, from, plain| {
                let reply = service.answer(message, plain)?;
                tell(Told::Answered(from));
                Some(reply)
            })?;
            line.greet(Some(&service.announcement(true)));
        }
        line.say(&service.announcement(false));
        Ok(())
    }

    /// Two goggles in one network get two names. `None`: it is over.
    fn free_name(&self, mut service: Service, over: &AtomicBool) -> io::Result<Option<Service>> {
        let first = service.name.clone();
        for number in 2..=NAMES_MAX {
            let mut taken = false;
            for _ in 0..LOOKS {
                self.say(&service.question());
                let end = Instant::now() + BETWEEN_LOOKS;
                while Instant::now() < end && !taken {
                    if over.load(Ordering::Acquire) {
                        return Ok(None);
                    }
                    self.hear(Duration::from_millis(50), |message, _| {
                        taken |= service.is_taken(message);
                    })?;
                }
            }
            if !taken {
                break;
            }
            service.name = format!("{first} {number}");
        }
        Ok(Some(service))
    }

    pub fn hear(
        &self,
        longest: Duration,
        mut each: impl FnMut(&[u8], SocketAddr),
    ) -> io::Result<()> {
        let wait = Timespec {
            tv_sec: 0,
            tv_nsec: longest.subsec_nanos().into(),
        };
        let mut both = [&self.all, &self.own].map(|s| PollFd::new(s, PollFlags::IN));
        match poll(&mut both, Some(&wait)) {
            Err(rustix::io::Errno::INTR) => return Ok(()),
            done => done?,
        };
        let mut buffer = [0; LONGEST];
        for socket in [&self.all, &self.own] {
            match socket.recv_from(&mut buffer) {
                Ok((long, from)) => each(&buffer[..long], from),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                // on some systems the answer to a message that did not arrive
                Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn say(&self, message: &[u8]) {
        self.send(message, self.group.into());
    }

    /// One that is lost is asked for again.
    fn send(&self, message: &[u8], to: SocketAddr) {
        let Err(e) = self.own.send_to(message, to) else {
            return;
        };
        self.complain(to, &e);
    }

    fn complain(&self, to: SocketAddr, e: &io::Error) {
        let last = self.complained.get();
        if last.is_none_or(|at| at.elapsed() > COMPLAINS_AGAIN) {
            self.complained.set(Some(Instant::now()));
            eprintln!("announcing to {to}: {e}. This is not said again for a minute");
        }
    }
}

/// To all in our network, and once more to each device that was heard: see [`crate::direct`].
pub struct Line<'a> {
    sockets: &'a Sockets,
    direct: Option<Direct>,
    near: Subnet,
    pace: Pace,
    quiet: Quiet,
    answers: Vec<Answer>,
}

/// To one device.
struct Answer {
    to: SocketAddrV4,
    message: Vec<u8>,
    /// It went to all already.
    is_said: bool,
}

/// Whether an aircraft's picture goes first: a receiver runs, or an aircraft is connected or may be.
struct Quiet {
    /// `/` on the goggles.
    root: PathBuf,
    looked: Option<(Instant, bool)>,
}

impl Quiet {
    fn look(&mut self) -> bool {
        let known = self.looked.filter(|(at, _)| at.elapsed() < LOOKS_AGAIN);
        let (at, is) = known.unwrap_or_else(|| {
            let is = Air::look(&self.root) != Air::Clear;
            (Instant::now(), is)
        });
        self.looked = Some((at, is));
        is
    }
}

impl<'a> Line<'a> {
    pub fn open(sockets: &'a Sockets, address: Ipv4Addr, near: Subnet) -> Self {
        let mut direct = None;
        if sockets.group.ip().is_multicast() {
            match Direct::open(address, sockets.group, Path::new(ROOT)) {
                Ok(open) => direct = Some(open),
                Err(e) => eprintln!("announcing only to all, not to each one: {e}"),
            }
        }
        Line {
            sockets,
            direct,
            near,
            pace: Pace::default(),
            quiet: Quiet {
                root: ROOT.into(),
                looked: None,
            },
            answers: vec![],
        }
    }

    /// What cannot wait: that something is there now, or goes.
    pub fn say(&mut self, message: &[u8]) {
        self.pace.said(Instant::now());
        self.sockets.say(message);
        self.each(|d| d.send_all(message));
    }

    /// What was said already, for those who missed it. Quiet: they ask when they want it. `false`: not now, but soon.
    pub fn repeat(&mut self, message: &[u8]) -> bool {
        if self.quiet.look() {
            return true;
        }
        let may = self.pace.may_all(Instant::now(), false);
        if may {
            self.say(message);
        }
        may
    }

    /// `longest`: below a second. `answer`: to a message, its sender, and whether that is a simple program.
    pub fn listen(
        &mut self,
        longest: Duration,
        mut answer: impl FnMut(&[u8], IpAddr, bool) -> Option<Reply>,
    ) -> io::Result<()> {
        let Line {
            sockets,
            direct,
            near,
            pace,
            quiet,
            answers,
        } = self;
        sockets.hear(longest, |message, from| {
            let SocketAddr::V4(to) = from else { return };
            if !near.has(from.ip()) {
                return;
            }
            let Some(reply) = answer(message, from.ip(), to.port() != GROUP.port()) else {
                return;
            };
            let (now, is_quiet) = (Instant::now(), quiet.look());
            let Reply {
                message,
                alone,
                defends,
            } = reply;
            if alone {
                let may = if defends {
                    pace.defends(now, is_quiet)
                } else {
                    pace.alone(now, is_quiet)
                };
                if may {
                    sockets.send(&message, from);
                }
                return;
            }
            let is_sure = direct.is_some();
            let way = pace.answer((*to.ip(), &message), is_sure, defends, now, is_quiet);
            if way == Way::All {
                sockets.say(&message);
            }
            if way == Way::One || way == Way::All && !is_quiet {
                answers.push(Answer {
                    to,
                    message,
                    is_said: way == Way::All,
                });
            }
        })
    }

    /// A new device gets the announcement, also when it did not ask: it may have been its first word. The others get their
    /// answers.
    pub fn greet(&mut self, announcement: Option<&[u8]>) {
        let near = self.near;
        let new = match self.direct.as_mut().map(|d| d.listen(near)) {
            Some(Ok(new)) => new,
            Some(Err(e)) => {
                self.sockets.complain(self.sockets.group.into(), &e);
                vec![]
            }
            None => vec![],
        };
        let greeted = self.introduce(&new, announcement);
        for answer in std::mem::take(&mut self.answers) {
            if greeted.contains(answer.to.ip()) {
                continue;
            }
            match &self.direct {
                Some(direct) if direct.knows(*answer.to.ip()) => {
                    if let Err(e) = direct.send(&answer.message, *answer.to.ip()) {
                        self.sockets.complain(answer.to.into(), &e);
                    }
                }
                _ if answer.is_said => {}
                // the last that can be done: not every device takes it
                _ => self.sockets.send(&answer.message, answer.to.into()),
            }
        }
    }

    /// Those that the system knows, although they said nothing here: a box may keep that from us, too.
    pub fn meet(&mut self, announcement: Option<&[u8]>) {
        let near = self.near;
        let new = self.direct.as_mut().map(|d| d.meet(near, Path::new(ROOT)));
        self.introduce(&new.unwrap_or_default(), announcement);
    }

    /// Who got it.
    fn introduce(&mut self, new: &[Ipv4Addr], announcement: Option<&[u8]>) -> Vec<Ipv4Addr> {
        let Some(message) = announcement.filter(|_| !new.is_empty()) else {
            return vec![];
        };
        if self.quiet.look() {
            return vec![];
        }
        let may = |_: &&Ipv4Addr| self.pace.alone(Instant::now(), false);
        let greeted: Vec<_> = new.iter().filter(may).copied().collect();
        for who in &greeted {
            self.each(|d| d.send(message, *who));
        }
        greeted
    }

    fn each(&mut self, send: impl Fn(&Direct) -> io::Result<()>) {
        let Some(direct) = &self.direct else { return };
        // each one costs time on the air, and an aircraft's picture goes first
        if self.quiet.look() {
            return;
        }
        if let Err(e) = send(direct) {
            self.sockets.complain(self.sockets.group.into(), &e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::nowhere;

    /// As when a Mac looks for two kinds of service at once.
    #[test]
    fn two_of_them_share_a_port() {
        let group = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), nowhere().port());
        let _one = Sockets::open(Ipv4Addr::LOCALHOST, group).unwrap();
        assert!(Sockets::open(Ipv4Addr::LOCALHOST, group).is_ok());
    }

    /// Questions for all, many in a second. What goes to all, and what to the one that asks.
    #[test]
    fn a_flood_gets_few_answers_and_fewer_beside_an_aircraft() {
        let home = Ipv4Addr::LOCALHOST;
        let root = std::env::temp_dir().join(format!("tg-line-{}", std::process::id()));
        let put = |name: &str, text: &str| {
            let file = root.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        put("proc/sys/kernel/random/boot_id", "this-start\n");
        put("proc/5/stat", "");
        put("proc/uptime", "100.00 1.00\n");
        put("vendor/tinkerglass/current/mods/home/mod.json", "");
        let count = |linked: &str| {
            let dji =
                format!("boot=this-start\npid=5\narmed=0\nlost=0\nlosses=0\n{linked}\nat=100000\n");
            put("data/tinkerglass/run/radio/dji", &dji);
            let sockets = Sockets::open(home, nowhere()).unwrap();
            let near = Subnet::of(home, Path::new("/nowhere"));
            let mut line = Line::open(&sockets, home, near);
            line.quiet.root.clone_from(&root);
            let phone = UdpSocket::bind((home, 0)).unwrap();
            phone.set_nonblocking(true).unwrap();
            let (mut all, mut alone) = (0, 0);
            let begun = Instant::now();
            while begun.elapsed() < Duration::from_millis(1500) {
                phone.send_to(b"?", sockets.group).unwrap();
                line.listen(Duration::from_millis(5), |message, _, _| {
                    all += u32::from(message == b"!");
                    (message == b"?").then(|| Reply {
                        message: b"!".into(),
                        alone: false,
                        defends: false,
                    })
                })
                .unwrap();
                line.greet(None);
                while phone.recv(&mut [0; 9]).is_ok() {
                    alone += 1;
                }
                thread::sleep(Duration::from_millis(5));
            }
            // in peace it is said to all again, else not
            let before = Instant::now();
            assert!(line.quiet.look() || !line.repeat(b"!"), "too soon");
            while !line.repeat(b"!") {
                thread::sleep(Duration::from_millis(10));
            }
            (all, alone, before.elapsed() > Duration::from_millis(100))
        };
        let (all, alone, waited) = count("linked=0");
        assert!(
            all == 2 && (11..=20).contains(&alone) && waited,
            "{all} {alone}"
        );
        // nothing here can reach one device as if it went to all: so the first goes to all
        let (all, alone, waited) = count("linked=1");
        assert!(
            all == 1 && (4..=6).contains(&alone) && !waited,
            "{all} {alone}"
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    /// On this computer alone: `group` is an ordinary address here, and nothing goes to the network.
    #[test]
    fn it_answers_and_says_goodbye() {
        let home = Ipv4Addr::LOCALHOST;
        let group = nowhere();
        let home_of_nobody = std::path::Path::new("/nowhere");
        let service = |host: &str| Service {
            name: "Goggles".into(),
            kind: "_airplay._tcp",
            host: host.into(),
            address: home,
            port: 7000,
            text: vec![],
        };
        let start = |name, group, near| {
            let near = Subnet::of(near, home_of_nobody);
            Announcer::start(service(name), group, near, |_| (), |e| panic!("{e}")).unwrap()
        };
        let announcer = start("a", group, home);
        let elsewhere = nowhere();
        let _deaf = start("c", elsewhere, Ipv4Addr::new(192, 0, 2, 1));
        let phone = UdpSocket::bind((home, 0)).unwrap();
        phone
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        thread::sleep(LOOKS * BETWEEN_LOOKS + WAIT);
        phone.send_to(&service("b").question(), group).unwrap();
        let mut buffer = [0; 1500];
        let (long, _) = phone.recv_from(&mut buffer).unwrap();
        assert!(service("b").is_taken(&buffer[..long]));
        // one from another network gets no answer
        phone.send_to(&service("b").question(), elsewhere).unwrap();
        phone
            .set_read_timeout(Some(Duration::from_millis(600)))
            .unwrap();
        assert!(phone.recv_from(&mut buffer).is_err());
        let begun = Instant::now();
        drop(announcer);
        assert!(begun.elapsed() < Duration::from_secs(2));
    }
}
