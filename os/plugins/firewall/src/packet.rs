//! The head of an IP packet. It comes from the network: every length is checked, and what does not fit is `None`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Proto {
    Tcp,
    Udp,
    /// Also ICMPv6.
    Icmp,
    Other(u8),
}

#[derive(Debug, PartialEq)]
pub struct Packet<'a> {
    pub from: IpAddr,
    pub to: IpAddr,
    pub proto: Proto,
    /// 0 without ports.
    pub from_port: u16,
    pub to_port: u16,
    /// A ping; other ICMP keeps connections healthy.
    pub echo: bool,
    /// The later part of a packet that was cut: its ports are not known.
    pub rest: bool,
    pub body: &'a [u8],
    /// Of the whole packet, also when only its beginning is here.
    pub size: u32,
}

const EXTENSIONS: usize = 8;

/// The first `N` bytes from `at`.
pub fn bytes<const N: usize>(from: &[u8], at: usize) -> Option<[u8; N]> {
    from.get(at..at.checked_add(N)?)?.try_into().ok()
}

pub fn number(from: &[u8], at: usize) -> Option<u16> {
    bytes(from, at).map(u16::from_be_bytes)
}

pub fn parse(data: &[u8]) -> Option<Packet<'_>> {
    match data.first()? >> 4 {
        4 => v4(data),
        6 => v6(data),
        _ => None,
    }
}

fn v4(data: &[u8]) -> Option<Packet<'_>> {
    let head = usize::from(data[0] & 15) * 4;
    let size = number(data, 2)?;
    if head < 20 || usize::from(size) < head {
        return None;
    }
    let from = Ipv4Addr::from(bytes::<4>(data, 12)?).into();
    let to = Ipv4Addr::from(bytes::<4>(data, 16)?).into();
    let rest = number(data, 6)? & 0x1fff != 0;
    let inside = data.get(head..data.len().min(size.into()))?;
    inner(from, to, *data.get(9)?, rest, inside, size.into())
}

fn v6(data: &[u8]) -> Option<Packet<'_>> {
    let size = u32::from(number(data, 4)?) + 40;
    let from = Ipv6Addr::from(bytes::<16>(data, 8)?).to_canonical();
    let to = Ipv6Addr::from(bytes::<16>(data, 24)?).to_canonical();
    let (mut kind, mut at, mut rest) = (*data.get(6)?, 40, false);
    for _ in 0..EXTENSIONS {
        let length = |n: u8| usize::from(n);
        let skip = match kind {
            0 | 43 | 60 => (length(*data.get(at + 1)?) + 1) * 8,
            51 => (length(*data.get(at + 1)?) + 2) * 4,
            44 => {
                rest |= number(data, at + 2)? & 0xfff8 != 0;
                8
            }
            _ => {
                let inside = data.get(at..data.len().min(size as usize))?;
                return inner(from, to, kind, rest, inside, size);
            }
        };
        kind = *data.get(at)?;
        at += skip;
        if rest {
            return inner(from, to, kind, true, &[], size);
        }
    }
    None
}

fn inner(
    from: IpAddr,
    to: IpAddr,
    kind: u8,
    rest: bool,
    inside: &[u8],
    size: u32,
) -> Option<Packet<'_>> {
    let mut packet = Packet {
        from,
        to,
        proto: match kind {
            6 => Proto::Tcp,
            17 => Proto::Udp,
            1 | 58 => Proto::Icmp,
            other => Proto::Other(other),
        },
        from_port: 0,
        to_port: 0,
        echo: false,
        rest,
        body: &[],
        size,
    };
    if rest {
        return Some(packet);
    }
    match packet.proto {
        Proto::Tcp => {
            let head = usize::from(*inside.get(12)? >> 4) * 4;
            packet.body = inside.get(head.max(20)..)?;
        }
        Proto::Udp => packet.body = inside.get(8..)?,
        Proto::Icmp => {
            packet.echo = matches!((kind, *inside.first()?), (1, 0 | 8) | (58, 128 | 129));
            return Some(packet);
        }
        Proto::Other(_) => return Some(packet),
    }
    packet.from_port = number(inside, 0)?;
    packet.to_port = number(inside, 2)?;
    Some(packet)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A packet as the kernel gives it; its sums are not filled in.
    pub fn made(proto: u8, from: (&str, u16), to: (&str, u16), body: &[u8]) -> Vec<u8> {
        let mut inside = [from.1.to_be_bytes(), to.1.to_be_bytes()].concat();
        inside.extend(vec![0; if proto == 6 { 16 } else { 4 }]);
        if proto == 6 {
            inside[12] = 5 << 4;
        }
        inside.extend(body);
        let (a, b): (IpAddr, IpAddr) = (from.0.parse().unwrap(), to.0.parse().unwrap());
        match (a, b) {
            (IpAddr::V4(a), IpAddr::V4(b)) => {
                let mut p = vec![0x45, 0];
                p.extend((inside.len() as u16 + 20).to_be_bytes());
                p.extend([0, 0, 0, 0, 64, proto, 0, 0]);
                p.extend(a.octets().into_iter().chain(b.octets()));
                [p, inside].concat()
            }
            (IpAddr::V6(a), IpAddr::V6(b)) => {
                let mut p = vec![0x60, 0, 0, 0];
                p.extend((inside.len() as u16).to_be_bytes());
                p.extend([proto, 64]);
                p.extend(a.octets().into_iter().chain(b.octets()));
                [p, inside].concat()
            }
            _ => panic!("two families"),
        }
    }

    #[test]
    fn both_families() {
        for (a, b) in [("10.0.0.1", "203.0.113.9"), ("fd00::1", "2001:db8::9")] {
            for proto in [6, 17] {
                let data = made(proto, (a, 4000), (b, 443), b"hello");
                let p = parse(&data).unwrap();
                assert_eq!((p.from.to_string(), p.to.to_string()), (a.into(), b.into()));
                assert_eq!((p.from_port, p.to_port, p.body), (4000, 443, &b"hello"[..]));
                assert_eq!(p.size as usize, data.len());
            }
        }
    }

    #[test]
    fn a_header_before_the_ports_is_passed_over() {
        let mut data = made(17, ("fd00::1", 1), ("2001:db8::9", 53), b"x");
        data[6] = 60;
        data[5] += 8;
        data.splice(40..40, [17, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(parse(&data).unwrap().to_port, 53);
        // a later fragment has no ports
        data[6] = 44;
        data[43] = 8;
        let p = parse(&data).unwrap();
        assert!(p.rest && p.to_port == 0);
    }

    #[test]
    fn cut_or_wild_packets_do_no_harm() {
        let whole = [
            made(6, ("10.0.0.1", 1), ("203.0.113.9", 2), b"abc"),
            made(17, ("fd00::1", 1), ("2001:db8::9", 2), b"abc"),
        ];
        for data in &whole {
            for n in 0..data.len() {
                parse(&data[..n]);
            }
        }
        let mut random = crate::testing::Random::new(1);
        for _ in 0..200_000 {
            let mut data = random.bytes(80);
            if let Some(first) = data.first_mut() {
                *first = if *first & 1 == 0 { 0x45 } else { 0x60 };
            }
            parse(&data);
        }
    }
}
