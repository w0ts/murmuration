//! Our plugins on this computer instead of the goggles: everything they use is below the test's folder. This file is also
//! the programs that the goggles have, see [`fakes`].

#[cfg(feature = "airplay")]
mod airplay;
#[cfg(feature = "airplaytv")]
mod airplaytv;
#[cfg(feature = "backpack")]
mod backpack;
mod fakes;
mod net;
#[cfg(feature = "pcdisplay")]
mod pcdisplay;
mod video;

use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

use plugin_airdrop::AirDrop;
use plugin_network::{command, Wifi};
use plugin_screencast::ScreenShare;
use plugin_share::Sharing;

struct Here;

#[cfg(feature = "betaflight")]
impl plugin_betaflight::Place for Here {
    fn root(own: &Path) -> std::path::PathBuf {
        test_folder(own).into()
    }
}

/// Its kernel is the real one, so only `tests/off.sh` runs it, in a container.
#[cfg(feature = "firewall")]
impl plugin_firewall::Place for Here {
    fn find(own: &Path) -> plugin_firewall::Places {
        let test = test_folder(own);
        plugin_firewall::Places {
            root: test.into(),
            proc: "/proc".into(),
            home: test.into(),
            ours: vec![],
        }
    }
}

/// A plugin's own folder is `<test>/run/<id>`.
fn test_folder(own: &Path) -> &Path {
    own.ancestors()
        .nth(2)
        .expect("the core gives a folder below the test's")
}

impl plugin_airdrop::Place for Here {
    fn find(own: &Path) -> plugin_airdrop::Places {
        let test = test_folder(own);
        // 0: any that is free
        let port = std::fs::read_to_string(test_folder(own).join("web"))
            .map_or(0, |port| port.parse().unwrap());
        plugin_airdrop::Places {
            folder: test.join("DCIM"),
            processes: test.join("proc"),
            root: test.into(),
            port,
            group: std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0),
            look: Duration::from_millis(50),
            idle: Duration::from_secs(2),
            whole: Duration::from_secs(2),
            app: test.join("app.zip"),
            usb: test.join("sys/kernel/config/usb_gadget").exists(),
        }
    }
}

/// Told to nobody: `group` is an address of this computer.
#[cfg(feature = "smbshare")]
impl plugin_smbshare::Place for Here {
    fn find(own: &Path) -> plugin_smbshare::Places {
        let test = test_folder(own);
        plugin_smbshare::Places {
            folder: test.join("DCIM"),
            processes: test.join("proc"),
            root: test.into(),
            port: 0,
            look: Duration::from_millis(50),
            group: std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0),
        }
    }
}

impl plugin_network::Place for Here {
    fn find(own: &Path) -> plugin_network::Places {
        let test = test_folder(own);
        // in milliseconds, for a test that needs the real one
        let time = |file: &str, usual: u64| {
            let time = std::fs::read_to_string(test.join(file));
            Duration::from_millis(time.map_or(usual, |time| time.parse().unwrap()))
        };
        // two ports of this computer
        let ports = std::fs::read_to_string(test.join("time")).unwrap_or("9 9".into());
        let (one, two) = ports.split_once(' ').unwrap();
        let here = |port: &str| {
            std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, port.parse().unwrap())
        };
        plugin_network::Places {
            root: test.into(),
            poll: time("poll", 100),
            patience: time("patience", 1500),
            calm: Duration::from_millis(1200),
            again: Duration::from_millis(200),
            group: std::net::SocketAddrV4::new(std::net::Ipv4Addr::LOCALHOST, 0),
            time: [here(one), here(two)],
        }
    }
}

impl plugin_share::Place for Here {
    fn find(own: &Path) -> plugin_share::Places {
        plugin_share::Places {
            root: test_folder(own).into(),
            media: Arc::new(video::Video),
            look: Duration::from_millis(50),
        }
    }
}

impl plugin_screencast::Place for Here {
    fn find(own: &Path) -> plugin_screencast::Places {
        let written = std::fs::read_to_string(test_folder(own).join("ports")).unwrap();
        let (stream, discovery) = written.split_once(' ').unwrap();
        let ports = plugin_screencast::Ports {
            stream: stream.parse().unwrap(),
            discovery: discovery.parse().unwrap(),
        };
        plugin_screencast::Places {
            media: Arc::new(video::Video),
            ports,
        }
    }
}

fn main() -> ExitCode {
    if let Some(code) = fakes::run() {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "network") && command::is_for(&args[1..]) {
        return command::main(&args[1..]);
    }
    tg_plugin::pack(&[
        ("net", tg_plugin::run::<net::Net>),
        ("airdrop", tg_plugin::run::<AirDrop<Here>>),
        #[cfg(feature = "airplay")]
        ("airplay", tg_plugin::run::<plugin_airplay::AirPlay<Here>>),
        #[cfg(feature = "airplaytv")]
        (
            "airplaytv",
            tg_plugin::run::<plugin_airplay::tv::ToTv<Here>>,
        ),
        #[cfg(feature = "backpack")]
        (
            "backpack",
            tg_plugin::run::<plugin_backpack::Backpack<Here>>,
        ),
        #[cfg(feature = "betaflight")]
        (
            "betaflight",
            tg_plugin::run::<plugin_betaflight::Betaflight<Here>>,
        ),
        #[cfg(feature = "firewall")]
        (
            "firewall",
            tg_plugin::run::<plugin_firewall::Firewall<Here>>,
        ),
        ("network", tg_plugin::run::<Wifi<Here>>),
        #[cfg(feature = "pcdisplay")]
        (
            "pcdisplay",
            tg_plugin::run::<plugin_pcdisplay::PcDisplay<Here>>,
        ),
        ("screencast", tg_plugin::run::<ScreenShare<Here>>),
        ("share", tg_plugin::run::<Sharing<Here>>),
        #[cfg(feature = "smbshare")]
        (
            "smbshare",
            tg_plugin::run::<plugin_smbshare::SmbShare<Here>>,
        ),
    ])
}
