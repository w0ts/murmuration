//! Which addresses are inside. The goggles talk IP with their own parts, the aircraft's link, a phone and a PC: nothing here
//! is ever filtered.

use std::fs;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::Path;

use crate::packet::bytes;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Net {
    pub address: IpAddr,
    pub bits: u8,
}

/// Private, link-local, loopback, shared, multicast and broadcast.
pub const INNER: [&str; 13] = [
    "0.0.0.0/8",
    "10.0.0.0/8",
    "100.64.0.0/10",
    "127.0.0.0/8",
    "169.254.0.0/16",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "224.0.0.0/4",
    "255.255.255.255/32",
    "::/127",
    "fc00::/7",
    "fe80::/10",
    "ff00::/8",
];
/// A network at the cable or the Wi-Fi is not larger than this. A larger one is a way to the internet.
const LARGEST: u8 = 8;

impl Net {
    pub fn parse(text: &str) -> Option<Net> {
        let (address, bits) = match text.split_once('/') {
            Some((a, b)) => (a.parse::<IpAddr>().ok()?, Some(b.parse().ok()?)),
            None => (text.parse().ok()?, None),
        };
        let most = if address.is_ipv4() { 32 } else { 128 };
        let bits = bits.unwrap_or(most);
        (bits <= most).then_some(Net { address, bits })
    }

    pub fn has(&self, address: IpAddr) -> bool {
        let same = |a: u128, b: u128, width: u32| {
            let rest = width - u32::from(self.bits);
            a.checked_shr(rest).unwrap_or(0) == b.checked_shr(rest).unwrap_or(0)
        };
        match (self.address, address) {
            (IpAddr::V4(a), IpAddr::V4(b)) => same(a.to_bits().into(), b.to_bits().into(), 32),
            (IpAddr::V6(a), IpAddr::V6(b)) => same(a.to_bits(), b.to_bits(), 128),
            _ => false,
        }
    }
}

impl std::fmt::Display for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match (self.address, self.bits) {
            (IpAddr::V4(a), 32) => write!(f, "{a}"),
            (IpAddr::V6(a), 128) => write!(f, "{a}"),
            (a, bits) => write!(f, "{a}/{bits}"),
        }
    }
}

/// [`INNER`], and the networks the goggles are part of themselves, whatever their addresses are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inner {
    fixed: Vec<Net>,
    pub links: Vec<Net>,
}

impl Inner {
    pub fn now(proc: &Path) -> Self {
        Inner {
            fixed: INNER.iter().filter_map(|n| Net::parse(n)).collect(),
            links: links(proc),
        }
    }
    pub fn has(&self, address: IpAddr) -> bool {
        self.fixed.iter().chain(&self.links).any(|n| n.has(address))
    }
}

/// Networks without a gateway in between.
fn links(proc: &Path) -> Vec<Net> {
    let read = |file| fs::read_to_string(proc.join("net").join(file)).unwrap_or_default();
    let v4 = read("route");
    let v6 = read("ipv6_route");
    let all = v4.lines().filter_map(link_v4);
    all.chain(v6.lines().filter_map(link_v6))
        .filter(|n| n.bits >= LARGEST)
        .collect()
}

fn link_v4(line: &str) -> Option<Net> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let word = |i: usize| u32::from_str_radix(words.get(i)?, 16).ok();
    // the kernel prints addresses as this computer stores them
    let address = Ipv4Addr::from(word(1)?.to_ne_bytes());
    (word(2)? == 0).then_some(Net {
        address: address.into(),
        bits: word(7)?.count_ones() as u8,
    })
}

fn link_v6(line: &str) -> Option<Net> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let address = |i: usize| {
        let bits = u128::from_str_radix(words.get(i)?, 16).ok()?;
        Some(Ipv6Addr::from_bits(bits))
    };
    let bits = u8::from_str_radix(words.get(1)?, 16).ok()?;
    (address(4)? == Ipv6Addr::UNSPECIFIED && words.get(9) != Some(&"lo")).then_some(Net {
        address: address(0)?.into(),
        bits,
    })
}

/// An address and port as in `/proc/net/tcp`.
pub fn from_proc(text: &str) -> Option<(IpAddr, u16)> {
    let (address, port) = text.split_once(':')?;
    let port = u16::from_str_radix(port, 16).ok()?;
    let mut all = [0; 16];
    let words = address.len() / 8;
    if !matches!(words, 1 | 4) || address.len() != words * 8 || !address.is_ascii() {
        return None;
    }
    for i in 0..words {
        let word = u32::from_str_radix(&address[i * 8..i * 8 + 8], 16).ok()?;
        all[i * 4..i * 4 + 4].copy_from_slice(&word.to_ne_bytes());
    }
    let address = if words == 1 {
        Ipv4Addr::from(bytes::<4>(&all, 0)?).into()
    } else {
        Ipv6Addr::from(all).to_canonical()
    };
    Some((address, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inside_and_outside() {
        let inner = Inner {
            links: vec![Net::parse("203.0.113.0/24").unwrap()],
            ..Inner::now(Path::new("/nowhere"))
        };
        for a in [
            "10.1.2.3",
            "172.31.0.1",
            "192.168.60.1",
            "127.0.0.1",
            "224.0.0.251",
            "255.255.255.255",
            "::1",
            "fe80::1",
            "fd12::1",
            "ff02::fb",
            "203.0.113.7",
        ] {
            assert!(inner.has(a.parse().unwrap()), "{a}");
        }
        for a in [
            "172.32.0.1",
            "8.8.8.8",
            "2001:db8::1",
            "192.169.0.1",
            "::2",
            "203.0.112.1",
        ] {
            assert!(!inner.has(a.parse().unwrap()), "{a}");
        }
    }

    #[test]
    fn the_kernels_tables() {
        assert_eq!(
            link_v4("rndis0 003CA8C0 00000000 0001 0 0 0 00FFFFFF 0 0 0")
                .unwrap()
                .to_string(),
            "192.168.60.0/24"
        );
        assert_eq!(
            link_v4("wlan0 00000000 0101A8C0 0003 0 0 0 00000000 0 0 0"),
            None
        );
        let zero = "0".repeat(32);
        let line = format!(
            "20010db8{} 40 {zero} 00 {zero} 1 1 0 1 wlan0",
            "0".repeat(24)
        );
        assert_eq!(link_v6(&line).unwrap().to_string(), "2001:db8::/64");
        assert_eq!(
            from_proc("0100007F:0035").unwrap(),
            ("127.0.0.1".parse().unwrap(), 53)
        );
        let mapped = "0000000000000000FFFF00000100007F:0035";
        assert_eq!(from_proc(mapped).unwrap().0.to_string(), "127.0.0.1");
        for bad in [
            "",
            ":",
            "é0100007F:1",
            "01:1",
            "0100007F:12345",
            "0100007G:1",
        ] {
            assert_eq!(from_proc(bad), None);
        }
    }
}
