//! What goes to all once more, to the hardware address of each device that we heard. Some access points lose what goes to
//! everybody, but not what goes to one device (measured 2026-12-28: a Mac on 5 GHz got none of 15, a device beside it 5 of 5).
//! The packet stays the one for all: an answer to one alone counts only right after a question that allows it. The hardware
//! address comes from the device's own questions: to ask for it would again be a question to everybody.

use std::fs;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::Path;

use tg_sys::frame::{Frames, Hardware};

use crate::subnet::{self, Subnet};

/// What fits into one packet, without its headers.
const LONGEST: usize = 1472;
const MOST: usize = 16;
/// In one go: somebody could send without an end.
const AT_ONCE: usize = 64;
const UDP: u8 = 17;
/// Whom the system has spoken with.
const TABLE: &str = "proc/net/arp";
/// Its flag for one whose hardware address is known.
const ANSWERED: u32 = 2;
const TTL: u8 = 255;

pub struct Direct {
    frames: Frames,
    from: SocketAddrV4,
    group: SocketAddrV4,
    interface: String,
    heard: Heard,
}

impl Direct {
    /// `root`: `/` on the goggles.
    pub fn open(address: Ipv4Addr, group: SocketAddrV4, root: &Path) -> io::Result<Self> {
        let name = subnet::interface(address, root).ok_or(io::ErrorKind::NotFound)?;
        let interface = tg_sys::udp::interface(&name).ok_or(io::ErrorKind::NotFound)?;
        Ok(Direct {
            frames: Frames::open(interface, group.port())?,
            from: SocketAddrV4::new(address, group.port()),
            group,
            interface: name,
            heard: Heard::default(),
        })
    }

    /// Who spoke since the last time, and was not known.
    pub fn listen(&mut self, near: Subnet) -> io::Result<Vec<Ipv4Addr>> {
        let mut new = vec![];
        for _ in 0..AT_ONCE {
            let Some((who, hardware)) = self.frames.sender()? else {
                break;
            };
            if who != *self.from.ip() && near.has(who.into()) && self.heard.is_new(who, hardware) {
                new.push(who);
            }
        }
        Ok(new)
    }

    /// Those that the system has spoken with since the last time. Only while there is room: they come again and again.
    pub fn meet(&mut self, near: Subnet, root: &Path) -> Vec<Ipv4Addr> {
        let table = fs::read_to_string(root.join(TABLE)).unwrap_or_default();
        let mut new = vec![];
        for (who, hardware) in answered(&table, &self.interface) {
            let has_room = self.heard.0.len() < MOST && self.heard.of(who).is_none();
            if has_room && near.has(who.into()) && self.heard.is_new(who, hardware) {
                new.push(who);
            }
        }
        new
    }

    pub fn knows(&self, who: Ipv4Addr) -> bool {
        self.heard.of(who).is_some()
    }

    pub fn send(&self, message: &[u8], to: Ipv4Addr) -> io::Result<()> {
        let Some(hardware) = self.heard.of(to) else {
            return Ok(());
        };
        let packet = packet(self.from, self.group, message).ok_or(io::ErrorKind::InvalidInput)?;
        self.frames.send(hardware, &packet)
    }

    pub fn send_all(&self, message: &[u8]) -> io::Result<()> {
        let mut all = Ok(());
        for (who, _) in &self.heard.0 {
            // one that cannot be reached does not keep it from the others
            all = all.and(self.send(message, *who));
        }
        all
    }
}

/// The newest is the last one.
#[derive(Default)]
struct Heard(Vec<(Ipv4Addr, Hardware)>);

impl Heard {
    fn of(&self, who: Ipv4Addr) -> Option<Hardware> {
        self.0.iter().find(|(w, _)| *w == who).map(|(_, h)| *h)
    }

    fn is_new(&mut self, who: Ipv4Addr, hardware: Hardware) -> bool {
        // the first bit: a group, not a device
        if self.of(who) == Some(hardware) || hardware[0] & 1 != 0 || hardware == [0; 6] {
            return false;
        }
        self.0.retain(|(w, _)| *w != who);
        if self.0.len() == MOST {
            self.0.remove(0);
        }
        self.0.push((who, hardware));
        true
    }
}

/// Address, kind, flags, hardware address, mask, device.
fn answered(table: &str, interface: &str) -> Vec<(Ipv4Addr, Hardware)> {
    let one = |line: &str| {
        let fields: Vec<_> = line.split_whitespace().collect();
        let flags = u32::from_str_radix(fields.get(2)?.strip_prefix("0x")?, 16).ok()?;
        let mut hardware = [0; 6];
        let mut bytes = fields.get(3)?.split(':');
        for byte in &mut hardware {
            *byte = u8::from_str_radix(bytes.next()?, 16).ok()?;
        }
        let is_here = flags & ANSWERED != 0 && fields.get(5) == Some(&interface);
        is_here.then_some((fields[0].parse().ok()?, hardware))
    };
    table.lines().filter_map(one).collect()
}

fn packet(from: SocketAddrV4, to: SocketAddrV4, message: &[u8]) -> Option<Vec<u8>> {
    if message.len() > LONGEST {
        return None;
    }
    let long = 8 + message.len() as u16;
    let ends = [from.ip().octets(), to.ip().octets()].concat();
    let ports = [from.port(), to.port(), long]
        .map(u16::to_be_bytes)
        .concat();
    let mut udp = [&ports, &[0, 0][..], message].concat();
    let whole = [&ends[..], &[0, UDP], &long.to_be_bytes(), &udp].concat();
    // zero would mean: none
    let check = Some(sum(&whole)).filter(|s| *s != 0).unwrap_or(0xffff);
    udp[6..8].copy_from_slice(&check.to_be_bytes());
    let all = (20 + long).to_be_bytes();
    let start = [0x45, 0, all[0], all[1], 0, 0, 0x40, 0, TTL, UDP, 0, 0];
    let mut head = [&start[..], &ends].concat();
    let check = sum(&head);
    head[10..12].copy_from_slice(&check.to_be_bytes());
    Some([head, udp].concat())
}

/// RFC 1071.
fn sum(bytes: &[u8]) -> u16 {
    let word = |w: &[u8]| u32::from(w[0]) << 8 | u32::from(w.get(1).copied().unwrap_or(0));
    let mut sum: u32 = bytes.chunks(2).map(word).sum();
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packet_for_all() {
        let from = SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 7), 5353);
        let group = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);
        for message in [&b"four"[..], b"odd"] {
            let packet = packet(from, group, message).unwrap();
            assert_eq!(packet.len(), 28 + message.len());
            assert_eq!(packet[2..4], (packet.len() as u16).to_be_bytes());
            assert_eq!(packet[12..20], [192, 168, 1, 7, 224, 0, 0, 251]);
            assert_eq!(packet[20..24], [0x14, 0xe9, 0x14, 0xe9]);
            assert_eq!(&packet[28..], message);
            // with its own check in it, a right sum is zero
            assert_eq!(sum(&packet[..20]), 0);
            let long = (packet.len() as u16 - 20).to_be_bytes();
            let whole = [&packet[12..20], &[0, UDP], &long, &packet[20..]].concat();
            assert_eq!(sum(&whole), 0);
        }
        assert!(packet(from, group, &[0; LONGEST + 1]).is_none());
    }

    #[test]
    fn a_known_sum() {
        // the example of RFC 1071
        assert_eq!(sum(&[0, 1, 0xf2, 3, 0xf4, 0xf5, 0xf6, 0xf7]), !0xddf2);
    }

    #[test]
    fn whom_the_system_knows() {
        let table = "IP address HW type Flags HW address Mask Device\n\
            192.168.1.30 0x1 0x2 02:00:00:00:00:1e * wlan0\n\
            192.168.1.31 0x1 0x0 00:00:00:00:00:00 * wlan0\n\
            192.168.41.2 0x1 0x2 02:00:00:00:00:02 * usb0\n\
            192.168.1.32 0x1 0x2 02:00 * wlan0\n";
        let all = answered(table, "wlan0");
        let one = Ipv4Addr::new(192, 168, 1, 30);
        assert_eq!(all, [(one, [2, 0, 0, 0, 0, 0x1e])]);
    }

    #[test]
    fn each_device_is_new_once() {
        let mut heard = Heard::default();
        let who = |d| Ipv4Addr::new(192, 168, 1, d);
        assert!(heard.is_new(who(1), [2, 0, 0, 0, 0, 1]));
        assert!(!heard.is_new(who(1), [2, 0, 0, 0, 0, 1]));
        assert!(heard.is_new(who(1), [2, 0, 0, 0, 0, 9]), "another device");
        assert_eq!(heard.of(who(1)), Some([2, 0, 0, 0, 0, 9]));
        assert!(!heard.is_new(who(2), [0xff; 6]) && !heard.is_new(who(2), [0; 6]));
        for d in 10..10 + MOST as u8 {
            assert!(heard.is_new(who(d), [2, 0, 0, 0, 0, d]));
        }
        assert_eq!(heard.0.len(), MOST);
        assert!(heard.of(who(1)).is_none(), "the oldest goes");
    }
}
