//! Which of the receivers in the network is the goggles' own: they are one too, when AirPlay is on. The name does not tell.

use std::fs;
use std::net::{IpAddr, Ipv6Addr, UdpSocket};
use std::path::PathBuf;
use std::sync::Arc;

use super::near::Near;
use crate::keyring;

/// All addresses of this kind that the system has.
const V6: &str = "/proc/net/if_inet6";

#[derive(Clone)]
pub struct Own {
    /// Where our receiver keeps who it is.
    pub kept: PathBuf,
    /// Whether an address is one of ours, on any network.
    pub has: Arc<dyn Fn(IpAddr) -> bool + Send + Sync>,
    /// Others in the network, to be asked straight away.
    pub near: Near,
}

impl Own {
    /// What it calls itself. Empty when it never ran.
    pub fn ids(&self) -> Vec<String> {
        keyring::identity(&self.kept).unwrap_or_default()
    }
}

/// Asks the system anew: addresses come and go. It gives a socket only an address that it has, on whatever network.
/// Of version 6 it would want to know the network, too: there its list tells.
pub fn is_ours(address: IpAddr) -> bool {
    match address {
        IpAddr::V4(address) => UdpSocket::bind((address, 0)).is_ok(),
        IpAddr::V6(address) => fs::read_to_string(V6).is_ok_and(|all| lists(&all, address)),
    }
}

fn lists(all: &str, address: Ipv6Addr) -> bool {
    let wanted = keyring::hex(&address.octets());
    all.lines()
        .any(|line| line.split(' ').next() == Some(&wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_knows_our_addresses() {
        assert!(is_ours([127, 0, 0, 1].into()));
        // for examples in texts: nobody has it
        assert!(!is_ours([192, 0, 2, 1].into()));
        let all = "00000000000000000000000000000001 01 80 10 80       lo\n\
                   fe800000000000000211aafffe000001 14 40 20 80    wlan0\n";
        assert!(lists(all, "fe80::211:aaff:fe00:1".parse().unwrap()));
        assert!(!lists(all, "fe80::211:aaff:fe00:2".parse().unwrap()));
    }
}
