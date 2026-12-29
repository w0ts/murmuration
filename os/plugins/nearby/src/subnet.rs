//! The network that our address is in. Finding devices is for it alone (RFC 6762, 11): an answer to anybody else would not arrive.

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;

const ROUTES: &str = "proc/net/route";
/// Of a home network, when the system does not say it.
const USUAL: u32 = 0xffff_ff00;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Subnet {
    address: u32,
    mask: u32,
}

impl Subnet {
    /// `root`: `/` on the goggles.
    pub fn of(address: Ipv4Addr, root: &Path) -> Self {
        let ours = u32::from(address);
        let routes = fs::read_to_string(root.join(ROUTES)).unwrap_or_default();
        let masks = routes.lines().filter_map(direct);
        let here = masks.filter(|(to, mask)| *mask > 0 && ours & mask == *to);
        Subnet {
            address: ours,
            mask: here.map(|(_, mask)| mask).max().unwrap_or(USUAL),
        }
    }

    pub fn has(&self, other: IpAddr) -> bool {
        match other {
            IpAddr::V4(other) => (u32::from(other) ^ self.address) & self.mask == 0,
            IpAddr::V6(_) => false,
        }
    }
}

/// The name of the one that has this address.
pub fn interface(address: Ipv4Addr, root: &Path) -> Option<String> {
    let ours = u32::from(address);
    let routes = fs::read_to_string(root.join(ROUTES)).ok()?;
    let here = routes.lines().filter_map(|line| {
        let (to, mask) = direct(line)?;
        let name = line.split_whitespace().next()?;
        (mask > 0 && ours & mask == to).then_some((mask, name))
    });
    here.max().map(|(_, name)| name.into())
}

/// Goal and mask of a route that needs no router: name, goal, router, flags, 3 numbers, mask.
fn direct(line: &str) -> Option<(u32, u32)> {
    let fields: Vec<_> = line.split_whitespace().collect();
    // as they are in the memory of the goggles: the first number of an address is the lowest byte
    let number = |at: usize| Some(u32::from_str_radix(fields.get(at)?, 16).ok()?.swap_bytes());
    (number(2)? == 0).then_some((number(1)?, number(7)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn its_size_comes_from_the_routes() {
        let folder = Folder::new("subnet");
        let ours = Ipv4Addr::new(192, 168, 5, 7);
        let has = |a, b| Subnet::of(ours, &folder.0).has(Ipv4Addr::new(192, 168, a, b).into());
        assert!(has(5, 200) && !has(4, 1), "nobody says it");
        folder.put(
            ROUTES,
            "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\n\
             wlan0\t00000000\t0105A8C0\t0003\t0\t0\t0\t00000000\t0\t0\t0\n\
             wlan0\t0004A8C0\t00000000\t0001\t0\t0\t0\t00FEFFFF\t0\t0\t0\n\
             usb0\t0000000A\t00000000\t0001\t0\t0\t0\t000000FF\t0\t0\t0\n",
        );
        assert!(has(5, 200) && has(4, 1) && !has(6, 1));
        assert_eq!(interface(ours, &folder.0).as_deref(), Some("wlan0"));
        assert_eq!(interface(Ipv4Addr::new(192, 168, 6, 1), &folder.0), None);
        assert!(!Subnet::of(ours, &folder.0).has("10.0.0.9".parse().unwrap()));
        assert!(!Subnet::of(ours, &folder.0).has("fe80::1".parse().unwrap()));
    }
}
