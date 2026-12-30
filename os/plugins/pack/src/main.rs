//! Our plugins in one file. Each still runs apart: `tinkerglass_plugins <id>`.

mod ask;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.get(2).is_some_and(|a| a == "--ask") {
        return ask::main(&args[1], &args[3..]);
    }
    if args.get(1).is_some_and(|a| a == "network") && plugin_network::command::is_for(&args[2..]) {
        return plugin_network::command::main(&args[2..]);
    }
    tg_plugin::pack(&[
        ("airdrop", tg_plugin::run::<plugin_airdrop::AirDrop>),
        #[cfg(feature = "airplay")]
        ("airplay", tg_plugin::run::<plugin_airplay::AirPlay>),
        #[cfg(feature = "airplaytv")]
        ("airplaytv", tg_plugin::run::<plugin_airplay::tv::ToTv>),
        #[cfg(feature = "backpack")]
        ("backpack", tg_plugin::run::<plugin_backpack::Backpack>),
        #[cfg(feature = "betaflight")]
        (
            "betaflight",
            tg_plugin::run::<plugin_betaflight::Betaflight>,
        ),
        #[cfg(feature = "firewall")]
        ("firewall", tg_plugin::run::<plugin_firewall::Firewall>),
        ("network", tg_plugin::run::<plugin_network::Wifi>),
        #[cfg(feature = "pcdisplay")]
        ("pcdisplay", tg_plugin::run::<plugin_pcdisplay::PcDisplay>),
        (
            "screencast",
            tg_plugin::run::<plugin_screencast::ScreenShare>,
        ),
        ("share", tg_plugin::run::<plugin_share::Sharing>),
        #[cfg(feature = "smbshare")]
        ("smbshare", tg_plugin::run::<plugin_smbshare::SmbShare>),
    ])
}
