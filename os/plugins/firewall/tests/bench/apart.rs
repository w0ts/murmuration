//! The plugin with everything below the test's folder, but for the kernel and its processes.

use std::path::Path;
use std::process::ExitCode;

use plugin_firewall::{Firewall, Place, Places};
use tg_plugin::{Core, Info, Need, Network, Plugin, Result};

struct Here;

impl Place for Here {
    /// `<test>/run/firewall`
    fn find(own: &Path) -> Places {
        let test = own
            .ancestors()
            .nth(2)
            .expect("the core gives a folder below the test's");
        Places {
            root: test.into(),
            proc: std::env::var_os("TEST_PROC").map_or_else(|| "/proc".into(), Into::into),
            home: test.into(),
            ours: vec![test.join("ours")],
        }
    }
}

/// The Wi-Fi: this container's network.
struct Net;

impl Plugin for Net {
    fn info() -> Info {
        Info::new("Net", "").gives(Need::Network)
    }
    fn start(core: &mut Core) -> Result<Self> {
        core.give_network(Some(Network {
            address: "0.0.0.0".into(),
            interface: "eth0".into(),
            ..Network::default()
        }));
        Ok(Net)
    }
}

fn main() -> ExitCode {
    if std::env::var_os("TEST_NET").is_some() {
        return tg_plugin::run::<Net>();
    }
    tg_plugin::run::<Firewall<Here>>()
}
