//! What the kernel's IPsec part is asked, in bytes. The places are those of its structures on a 64-bit system.

use crate::xfrm::{Packets, Rule};

/// Linux' `uapi/linux/xfrm.h`
const DELETE: u16 = 0x14;
/// Makes it, or puts it in the place of the one that is there.
const UPDATE: u16 = 0x19;
const REQUEST: u16 = 1;
const ACKNOWLEDGE: u16 = 4;
const INCOMING: u8 = 0;
const FAMILY: u16 = 2;
const HEAD: usize = 16;
const NO_LIMIT: u64 = u64::MAX;

/// `xfrm_selector`
fn selector(p: &Packets) -> Vec<u8> {
    let mut all = vec![];
    for net in [p.to, p.from] {
        let address = match net.address {
            std::net::IpAddr::V4(a) => a.octets(),
            // never asked for: `ports.rs` only knows IPv4
            std::net::IpAddr::V6(_) => [0; 4],
        };
        all.extend(address);
        all.extend([0; 12]);
    }
    let (kind, port) = p.port.map_or((0, 0), |(kind, port)| (kind as u8, port));
    all.extend(port.to_be_bytes());
    all.extend(if port == 0 { [0; 2] } else { [0xff; 2] });
    // from any port
    all.extend([0; 4]);
    all.extend(FAMILY.to_ne_bytes());
    all.extend([p.to.bits, p.from.bits, kind, 0, 0, 0]);
    // any device, any user
    all.extend([0; 8]);
    all
}

fn message(what: u16, number: u32, inside: &[u8]) -> Vec<u8> {
    let length = (HEAD + inside.len()) as u32;
    let mut all = length.to_ne_bytes().to_vec();
    all.extend(what.to_ne_bytes());
    all.extend((REQUEST | ACKNOWLEDGE).to_ne_bytes());
    all.extend(number.to_ne_bytes());
    all.extend([0; 4]);
    all.extend(inside);
    all
}

/// `xfrm_userpolicy_info`
pub fn update(number: u32, packets: &Packets, rule: Rule) -> Vec<u8> {
    let mut all = selector(packets);
    // its life: bytes and packets, then seconds since it was made and since it was used, each "soft, hard"
    for limit in [
        NO_LIMIT,
        NO_LIMIT,
        NO_LIMIT,
        NO_LIMIT,
        0,
        rule.seconds,
        0,
        0,
    ] {
        all.extend(limit.to_ne_bytes());
    }
    // what it has done so far
    all.extend([0; 32]);
    all.extend(rule.priority.to_ne_bytes());
    all.extend([0; 4]);
    all.extend([INCOMING, u8::from(!rule.pass), 0, 0]);
    all.extend([0; 4]);
    message(UPDATE, number, &all)
}

/// `xfrm_userpolicy_id`
pub fn delete(number: u32, packets: &Packets) -> Vec<u8> {
    let mut all = selector(packets);
    all.extend([0; 4]);
    all.extend([INCOMING, 0, 0, 0]);
    message(DELETE, number, &all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nets::Net;
    use crate::xfrm::Kind;

    fn some(port: Option<(Kind, u16)>) -> Packets {
        let net = |text| Net::parse(text).unwrap();
        Packets {
            from: net("192.168.4.0/24"),
            to: net("192.168.4.1"),
            port,
        }
    }

    #[test]
    fn as_the_kernel_reads_it() {
        let rule = Rule {
            pass: false,
            priority: 7352,
            seconds: 30,
        };
        let all = update(9, &some(Some((Kind::Tcp, 21))), rule);
        assert_eq!(all.len(), 16 + 168);
        assert_eq!(all[..4], 184u32.to_ne_bytes());
        assert_eq!(all[4..6], 0x19u16.to_ne_bytes());
        assert_eq!(all[8..12], 9u32.to_ne_bytes());
        let inside = &all[16..];
        assert_eq!(inside[..4], [192, 168, 4, 1], "to");
        assert_eq!(inside[16..20], [192, 168, 4, 0], "from");
        assert_eq!(inside[32..40], [0, 21, 0xff, 0xff, 0, 0, 0, 0], "ports");
        assert_eq!(inside[40..42], 2u16.to_ne_bytes());
        assert_eq!(inside[42..45], [32, 24, 6]);
        assert_eq!(inside[56..64], u64::MAX.to_ne_bytes());
        assert_eq!(inside[88..104], [[0; 8], 30u64.to_ne_bytes()].concat());
        assert_eq!(inside[152..156], 7352u32.to_ne_bytes());
        assert_eq!(inside[160..164], [0, 1, 0, 0], "in, block");
        let all = delete(1, &some(None));
        assert_eq!(all.len(), 16 + 64);
        assert_eq!(all[4..6], 0x14u16.to_ne_bytes());
        assert_eq!(all[48..56], [0; 8], "any port");
        assert_eq!(all[60], 0, "any kind");
    }
}
