//! DJI's programs listen on every network. While our Wi-Fi is on, their ports are closed there, and only there: with
//! policies of the kernel's IPsec part (XFRM) that drop what comes in. The goggles have no other firewall.
//!
//! Each policy ends by itself soon, and is made anew in time. So when this program ends in any way, or an aircraft arms and
//! nothing may be changed, all is as DJI made it a moment later.

use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::nets::Net;
use crate::xfrm::{Kernel, Kind, Packets, Policies, Rule};
use crate::{gate, tap};

/// FTP, and one nobody knows yet.
const TCP: [u16; 2] = [21, 1415];
/// Between DJI's own programs (DDS): the first ones of each, for 16 programs.
const DDS: std::ops::RangeInclusive<u16> = 7400..=7441;
/// The live view for a PC on the cable.
const VIEW: u16 = 9003;
/// What lets through is asked first, and ends after what shuts: nothing is shut in between, not even for a moment.
const FREE: Rule = Rule {
    pass: true,
    priority: 7351,
    seconds: CLOSED.seconds + 5,
};
const CLOSED: Rule = Rule {
    pass: false,
    priority: 7352,
    seconds: 30,
};
const _: () = assert!(FREE.priority < CLOSED.priority && FREE.seconds > CLOSED.seconds);
const RENEW: Duration = Duration::from_secs(10);
/// A kernel that refused is not asked again before.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq)]
pub enum Doors {
    /// As DJI made them: not wanted, or our Wi-Fi is off.
    Open,
    Closed,
    /// Wanted, but not done: why.
    Not(String),
}

pub struct Ports {
    kernel: Box<dyn Policies>,
    proc: PathBuf,
    renewed: Option<Instant>,
    refused: Option<Instant>,
    /// What there is now, to take it away from the end: what shuts goes before what lets through.
    made: Vec<Packets>,
    pub doors: Doors,
}

impl Ports {
    pub fn new(proc: &Path) -> Self {
        Self::with(proc, Box::<Kernel>::default())
    }

    fn with(proc: &Path, kernel: Box<dyn Policies>) -> Self {
        Ports {
            kernel,
            proc: proc.into(),
            renewed: None,
            refused: None,
            made: vec![],
            doors: Doors::Open,
        }
    }

    /// `device`: our Wi-Fi, if it is on and its ports shall be closed. To be called every second or so.
    pub fn keep(&mut self, device: Option<&str>, safe: Result<(), &'static str>) {
        let now = match (device, safe) {
            // what there is ends by itself
            (_, Err(why)) => {
                let was = self.made.drain(..).next().is_some() || device.is_some();
                self.renewed = None;
                if was {
                    Doors::Not(why.into())
                } else {
                    Doors::Open
                }
            }
            (None, Ok(())) => {
                self.open();
                // the next time it is wanted it is tried at once
                self.refused = None;
                Doors::Open
            }
            (Some(device), Ok(())) => self.close(device),
        };
        self.doors = now;
    }

    fn close(&mut self, device: &str) -> Doors {
        if self.refused.is_some_and(|r| r.elapsed() < AGAIN) {
            return refused();
        }
        match self.policies(device) {
            Ok(new) => self.set(new),
            Err(why) => {
                self.open();
                Doors::Not(why)
            }
        }
    }

    fn set(&mut self, new: Vec<(Packets, Rule)>) -> Doors {
        let is_wanted = |m: &Packets| new.iter().any(|(packets, _)| packets == m);
        let is_same = self.made.len() == new.len() && self.made.iter().all(is_wanted);
        // another address or network is not waited for
        if is_same && self.renewed.is_some_and(|r| r.elapsed() < RENEW) {
            return Doors::Closed;
        }
        let start = Instant::now();
        if let Err(e) = self.change(&new) {
            eprintln!("DJI's ports stay open, the kernel refuses to close them: {e}");
            self.open();
            self.refused = Some(Instant::now());
            return refused();
        }
        if self.doors != Doors::Closed {
            let (all, took) = (new.len(), start.elapsed());
            eprintln!("DJI's ports are closed: {all} policies in {took:.1?}");
        }
        self.made = new.into_iter().map(|(packets, _)| packets).collect();
        self.renewed = Some(Instant::now());
        self.refused = None;
        Doors::Closed
    }

    /// After a fault `made` has what is there: half of it has to go, too.
    fn change(&mut self, new: &[(Packets, Rule)]) -> std::io::Result<()> {
        for at in (0..self.made.len()).rev() {
            if !new.iter().any(|(packets, _)| *packets == self.made[at]) {
                self.kernel.remove(&self.made[at])?;
                self.made.remove(at);
            }
        }
        for (packets, rule) in new {
            self.kernel.set(packets, *rule)?;
            if !self.made.contains(packets) {
                self.made.push(packets.clone());
            }
        }
        Ok(())
    }

    fn policies(&self, device: &str) -> Result<Vec<(Packets, Rule)>, String> {
        let ours = gate::links_of(&self.proc, device);
        if ours.is_empty() {
            return Err("No IP address yet".into());
        }
        let own = tap::own().map_err(|e| e.to_string())?;
        let others = gate::links_but(&self.proc, device);
        Ok(policies(&own, &ours, &others))
    }

    /// DJI's state again.
    pub fn open(&mut self) {
        self.renewed = None;
        for packets in std::mem::take(&mut self.made).iter().rev() {
            if let Err(e) = self.kernel.remove(packets) {
                eprintln!("the ports open by themselves in {} s: {e}", CLOSED.seconds);
                return;
            }
        }
    }
}

fn refused() -> Doors {
    Doors::Not("Not blocked. DJI ports reachable on this Wi-Fi".into())
}

/// Which packets, and what happens to them. `ours`: our Wi-Fi's networks; `others`: those on every other device.
///
/// Shut is what comes from our Wi-Fi's network, and what comes to an address of the goggles from anywhere: somebody on the Wi-Fi
/// can send to the one at the cable too. An address counts only together with its network, which is let through before. So a
/// network that appears on another device, as an aircraft's may, is free from its first packet.
fn policies(own: &[IpAddr], ours: &[String], others: &[String]) -> Vec<(Packets, Rule)> {
    let any = Net {
        address: Ipv4Addr::UNSPECIFIED.into(),
        bits: 0,
    };
    let one = |address: &IpAddr| Net {
        address: *address,
        bits: 32,
    };
    let nets = |all: &[String]| -> Vec<Net> { all.iter().filter_map(|n| Net::parse(n)).collect() };
    let (ours, others) = (nets(ours), nets(others));
    // DJI's programs talk with each other through these. The others: if one has the same addresses as our Wi-Fi
    let free = own.iter().map(one).chain(others.iter().copied());
    let free = free.map(|from| {
        let packets = Packets {
            from,
            to: any,
            port: None,
        };
        (packets, FREE)
    });
    let is_known = |a: &IpAddr| ours.iter().chain(&others).any(|n| n.has(*a));
    let here = own.iter().filter(|a| is_known(a));
    let ways: Vec<(Net, Net)> = ours
        .iter()
        .map(|net| (*net, any))
        .chain(here.map(|a| (any, one(a))))
        .collect();
    let tcp = TCP.iter().map(|p| (Kind::Tcp, *p));
    let udp = DDS.chain([VIEW]).map(|p| (Kind::Udp, p));
    let closed = tcp.chain(udp).flat_map(|port| {
        let port = Some(port);
        ways.iter()
            .map(move |&(from, to)| (Packets { from, to, port }, CLOSED))
    });
    let mut all: Vec<(Packets, Rule)> = vec![];
    for one in free.chain(closed) {
        if !all.iter().any(|(packets, _)| *packets == one.0) {
            all.push(one);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use super::*;

    const ARMED: &str = "Drone armed";

    #[derive(Default)]
    struct Said {
        there: Vec<Packets>,
        asked: usize,
        /// It refuses from this question on.
        until: Option<usize>,
    }
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<Said>>);

    impl Policies for Fake {
        fn set(&mut self, packets: &Packets, _: Rule) -> io::Result<()> {
            let mut s = self.0.lock().unwrap();
            s.asked += 1;
            if s.until.is_some_and(|n| s.asked > n) {
                return Err(io::ErrorKind::Unsupported.into());
            }
            s.there.retain(|p| p != packets);
            s.there.push(packets.clone());
            Ok(())
        }
        fn remove(&mut self, packets: &Packets) -> io::Result<()> {
            let mut s = self.0.lock().unwrap();
            s.asked += 1;
            s.there.retain(|p| p != packets);
            Ok(())
        }
    }

    fn ports(until: Option<usize>) -> (Ports, Fake) {
        let fake = Fake::default();
        fake.0.lock().unwrap().until = until;
        let nowhere = Path::new("/nowhere");
        (Ports::with(nowhere, Box::new(fake.clone())), fake)
    }
    fn wifi(net: &str) -> Vec<(Packets, Rule)> {
        policies(&["192.168.4.1".parse().unwrap()], &[net.into()], &[])
    }
    fn packets(from: &str, to: &str, port: Option<(Kind, u16)>) -> Packets {
        let [from, to] = [from, to].map(|n| Net::parse(n).unwrap());
        Packets { from, to, port }
    }

    #[test]
    fn the_cable_and_the_goggles_themselves_stay_free() {
        // the last one is of a device whose network was not there yet when we looked
        let own = ["192.168.4.1", "192.168.60.1", "10.5.0.1"].map(|a| a.parse().unwrap());
        let ours = ["192.168.4.0/24".into()];
        let all = policies(&own, &ours, &["192.168.60.0/24".into()]);
        let any = "0.0.0.0/0";
        assert_eq!(all[0].0, packets("192.168.4.1", any, None));
        assert_eq!(all[3].0, packets("192.168.60.0/24", any, None));
        assert!(all[..4].iter().all(|p| p.1 == FREE));
        let ftp = Some((Kind::Tcp, 21));
        assert_eq!(all[4], (packets("192.168.4.0/24", any, ftp), CLOSED));
        assert_eq!(all[5], (packets(any, "192.168.4.1", ftp), CLOSED));
        assert_eq!(all[6], (packets(any, "192.168.60.1", ftp), CLOSED));
        assert_eq!(all.len(), 4 + 3 * (TCP.len() + 42 + 1));
        let shut = all.iter().filter(|p| !p.1.pass);
        for (p, _) in shut {
            assert!(p.from.bits >= 24 || p.to.bits == 32, "{p:?}");
            // Web page and Recordings share
            assert!(
                p.port.is_some_and(|(_, port)| ![80, 445].contains(&port)),
                "{p:?}"
            );
        }
    }

    #[test]
    fn nothing_is_asked_without_a_reason() {
        let (mut p, fake) = ports(None);
        p.keep(None, Ok(()));
        assert_eq!(p.doors, Doors::Open);
        p.keep(None, Err(ARMED));
        assert_eq!(p.doors, Doors::Open);
        p.keep(Some("wlan0"), Err(ARMED));
        assert_eq!(p.doors, Doors::Not(ARMED.into()));
        assert_eq!(fake.0.lock().unwrap().asked, 0);
    }

    #[test]
    fn what_is_there_is_what_is_wanted() {
        let (mut p, fake) = ports(None);
        let there = || fake.0.lock().unwrap().there.clone();
        let of = |all: &[(Packets, Rule)]| -> Vec<Packets> {
            all.iter().map(|(packets, _)| packets.clone()).collect()
        };
        assert_eq!(p.set(wifi("192.168.4.0/24")), Doors::Closed);
        assert_eq!(there(), of(&wifi("192.168.4.0/24")));
        let asked = fake.0.lock().unwrap().asked;
        assert_eq!(p.set(wifi("192.168.4.0/24")), Doors::Closed);
        assert_eq!(fake.0.lock().unwrap().asked, asked, "renewed too early");
        // another network is not waited for, and the old one goes
        assert_eq!(p.set(wifi("192.168.0.0/16")), Doors::Closed);
        assert_eq!(there().len(), wifi("192.168.0.0/16").len());
        assert!(of(&wifi("192.168.0.0/16"))
            .iter()
            .all(|w| there().contains(w)));
        p.keep(None, Ok(()));
        assert!(there().is_empty());
        // armed: nothing is touched
        p.set(wifi("192.168.4.0/24"));
        let asked = fake.0.lock().unwrap().asked;
        p.keep(Some("wlan0"), Err(ARMED));
        p.open();
        assert_eq!(fake.0.lock().unwrap().asked, asked);
    }

    #[test]
    fn a_kernel_that_refuses_is_left_alone() {
        for until in [0, 1, 20] {
            let (mut p, fake) = ports(Some(until));
            assert_eq!(p.set(wifi("192.168.4.0/24")), refused());
            assert!(fake.0.lock().unwrap().there.is_empty(), "half of it stays");
            let asked = fake.0.lock().unwrap().asked;
            for _ in 0..3 {
                p.keep(Some("wlan0"), Ok(()));
                assert_eq!(p.doors, refused());
            }
            assert_eq!(fake.0.lock().unwrap().asked, asked);
            // switched off and on: tried at once
            p.keep(None, Ok(()));
            assert_eq!((&p.doors, p.refused), (&Doors::Open, None));
            // and after a while
            p.refused = Instant::now().checked_sub(AGAIN);
            fake.0.lock().unwrap().until = None;
            p.keep(Some("wlan0"), Ok(()));
            assert_eq!(p.doors, Doors::Not("No IP address yet".into()));
        }
    }
}
