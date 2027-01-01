//! On our adapter a computer reaches the page, the lending of addresses and the name, and nothing else: DJI's programs listen on every
//! network there is, and were never meant for this one. The kernel's IPsec part (XFRM) drops the rest before a program gets it; the
//! goggles have no other firewall. Such rules know addresses and no interface, so the kernel is also told to take from this interface
//! only what has an address of its network (`rp_filter`, in `lib.rs`).
//!
//! It is closed before the interface gets its address. A kernel that refuses: then there is no adapter.

use std::io;
use std::net::Ipv4Addr;

use plugin_firewall::xfrm::{Kernel, Kind, Packets, Policies, Rule};
use plugin_firewall::Net;
use tg_nearby::announce::GROUP;

use crate::door::{Place, LENDS, PAGE};

/// Asked before those of the firewall (`firewall/src/ports.rs`), which lets each network of the cable through. They stay until they are
/// taken away: one that ended by itself would open DJI's ports to the computer.
const FREE: Rule = Rule {
    pass: true,
    priority: 7340,
    seconds: 0,
};
const CLOSED: Rule = Rule {
    pass: false,
    priority: 7341,
    seconds: 0,
};
/// What a computer without an address sends goes to one of these.
const TO_ALL: [Net; 2] = [
    one(Ipv4Addr::BROADCAST),
    net(Ipv4Addr::new(224, 0, 0, 0), 4),
];
const ANY: Net = net(Ipv4Addr::UNSPECIFIED, 0);

const fn net(address: Ipv4Addr, bits: u8) -> Net {
    Net {
        address: std::net::IpAddr::V4(address),
        bits,
    }
}

const fn one(address: Ipv4Addr) -> Net {
    net(address, 32)
}

#[derive(Default)]
pub struct Wall<K = Kernel> {
    kernel: K,
    made: Vec<Packets>,
}

impl<K: Policies> Wall<K> {
    /// Also to make sure that it still is.
    pub fn close(&mut self, place: &Place) -> io::Result<()> {
        let all = rules(place);
        if self.made.iter().any(|m| all.iter().all(|(p, _)| p != m)) {
            // the network is another one now
            self.open();
        }
        for (packets, rule) in all {
            if let Err(e) = self.kernel.set(&packets, rule) {
                self.open();
                return Err(e);
            }
            if !self.made.contains(&packets) {
                self.made.push(packets);
            }
        }
        Ok(())
    }

    pub fn open(&mut self) {
        let made = std::mem::take(&mut self.made);
        // what lets through goes last
        for packets in made.iter().rev() {
            self.remove(packets);
        }
    }

    /// What a program that ended by force left there.
    pub fn forget(&mut self, places: impl Iterator<Item = Place>) {
        for (packets, _) in places.flat_map(|p| rules(&p)) {
            self.remove(&packets);
        }
    }

    fn remove(&mut self, packets: &Packets) {
        if let Err(e) = self.kernel.remove(packets) {
            eprintln!("a rule for the cable's network stays: {e}");
        }
    }
}

fn rules(place: &Place) -> Vec<(Packets, Rule)> {
    let (ours, theirs) = (one(place.address), net(place.address, place.bits));
    let nobody = one(Ipv4Addr::UNSPECIFIED);
    let packets = |from, to, port| Packets { from, to, port };
    let lends = Some((Kind::Udp, LENDS));
    let names = Some((Kind::Udp, GROUP.port()));
    let free = [
        packets(theirs, ours, Some((Kind::Tcp, PAGE))),
        packets(theirs, ours, lends),
        packets(theirs, TO_ALL[0], lends),
        packets(nobody, TO_ALL[0], lends),
        packets(theirs, ours, names),
        packets(theirs, one(*GROUP.ip()), names),
    ];
    let closed = [
        packets(theirs, ANY, None),
        packets(ANY, ours, None),
        packets(nobody, TO_ALL[0], None),
        packets(nobody, TO_ALL[1], None),
    ];
    let free = free.into_iter().map(|p| (p, FREE));
    free.chain(closed.into_iter().map(|p| (p, CLOSED)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mark::BITS;

    #[derive(Default)]
    struct Fake {
        there: Vec<(Packets, Rule)>,
        refuses: bool,
    }

    impl Policies for Fake {
        fn set(&mut self, packets: &Packets, rule: Rule) -> io::Result<()> {
            if self.refuses && self.there.len() == 3 {
                return Err(io::ErrorKind::Unsupported.into());
            }
            self.there.retain(|(p, _)| p != packets);
            self.there.push((packets.clone(), rule));
            Ok(())
        }
        fn remove(&mut self, packets: &Packets) -> io::Result<()> {
            self.there.retain(|(p, _)| p != packets);
            Ok(())
        }
    }

    impl Fake {
        /// As the kernel does: the smallest number of those that fit. Without one it lets through.
        fn passes(&self, from: [u8; 4], to: [u8; 4], port: Option<(Kind, u16)>) -> bool {
            let fits = self.there.iter().filter(|(p, _)| {
                let is_there = p.from.has(from.into()) && p.to.has(to.into());
                is_there && (p.port.is_none() || p.port == port)
            });
            fits.min_by_key(|(_, r)| r.priority)
                .is_none_or(|(_, r)| r.pass)
        }
    }

    fn place(last: u8) -> Place {
        Place {
            interface: "usb0".into(),
            address: Ipv4Addr::new(10, 200, 7, last),
            bits: BITS,
            lends: Ipv4Addr::LOCALHOST,
        }
    }

    #[test]
    fn only_the_page_the_address_and_the_name() {
        let mut wall = Wall::<Fake>::default();
        wall.close(&place(9)).unwrap();
        wall.close(&place(9)).unwrap();
        let k = &wall.kernel;
        let (pc, ours, all, none) = ([10, 200, 7, 10], [10, 200, 7, 9], [255; 4], [0; 4]);
        let tcp = |port| Some((Kind::Tcp, port));
        let udp = |port| Some((Kind::Udp, port));
        assert!(k.passes(pc, ours, tcp(80)) && k.passes(pc, ours, udp(67)));
        assert!(k.passes(none, all, udp(67)) && k.passes(pc, all, udp(67)));
        assert!(k.passes(pc, [224, 0, 0, 251], udp(5353)) && k.passes(pc, ours, udp(5353)));
        for port in [21, 1415] {
            // also at the goggles' address in another network, and from another one at ours
            for to in [ours, [192, 168, 60, 2], [192, 168, 4, 1]] {
                assert!(!k.passes(pc, to, tcp(port)));
            }
            assert!(!k.passes([192, 168, 4, 60], ours, tcp(port)));
        }
        assert!(!k.passes(pc, [192, 168, 60, 2], tcp(80)));
        for from in [pc, none] {
            for to in [[239, 255, 0, 1], all, [224, 0, 0, 251]] {
                assert!(!k.passes(from, to, udp(7400)), "{from:?} {to:?}");
            }
        }
        // DJI's own network and the Wi-Fi are as they were
        assert!(k.passes([192, 168, 60, 1], [192, 168, 60, 2], tcp(21)));
        assert!(k.passes([192, 168, 4, 60], [192, 168, 4, 1], tcp(80)));
    }

    #[test]
    fn nothing_stays() {
        let mut wall = Wall::<Fake>::default();
        wall.close(&place(9)).unwrap();
        let many = wall.kernel.there.len();
        wall.close(&place(17)).unwrap();
        assert_eq!(wall.kernel.there.len(), many);
        // as after an end by force
        wall.made.clear();
        wall.forget([place(9), place(17)].into_iter());
        assert!(wall.kernel.there.is_empty());
        // half of it is worth nothing
        wall.kernel.refuses = true;
        assert!(wall.close(&place(9)).is_err());
        assert!(wall.kernel.there.is_empty());
    }
}
