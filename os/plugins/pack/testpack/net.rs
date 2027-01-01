use tg_plugin::{Core, Info, Need, Network, Plugin, Result, Trusted};

/// A network that does what the test says.
pub struct Net;

impl Plugin for Net {
    fn info() -> Info {
        Info::new("Net", "").gives(Need::Network)
    }
    fn start(core: &mut Core) -> Result<Self> {
        give(core, "127.0.0.1", "Attic Goggles");
        Ok(Net)
    }
    fn pressed(&mut self, core: &mut Core, row: &str) {
        match row {
            "gone" => core.give_network(None),
            // another one has theirs already
            "taken" => {
                let names = ["attic-goggles-2", DEVICE];
                give_with(core, "127.0.0.1", "Attic Goggles", &names)
            }
            // the User gave them no name
            "unnamed" => give_as(core, "127.0.0.1", "Goggles", DEVICE, &[DEVICE]),
            // a name that no address can be made of
            "not latin" => give_as(core, "127.0.0.1", "ゴーグル", DEVICE, &[DEVICE]),
            // another one has the User's name for a moment
            "only the device" => give_with(core, "127.0.0.1", "Attic Goggles", &[DEVICE]),
            // others say that they have all of them
            "doubted" => give_with(core, "127.0.0.1", "Attic Goggles", &[]),
            // the User gives the goggles another name
            "renamed" => give(core, "127.0.0.1", "Mia's <3"),
            // the User wants no login here
            "trusted" => {
                let now = core.network().cloned().unwrap_or_default();
                let trusted = Some(Trusted {
                    socket: core.folder().join("wifi"),
                    network: None,
                });
                core.give_network(Some(Network { trusted, ..now }));
            }
            address => give(core, address, "Attic Goggles"),
        }
    }
}

/// The computer's own network.
const LOOP: &str = if cfg!(target_os = "macos") {
    "lo0"
} else {
    "lo"
};

const OWN: &str = "attic-goggles";
const DEVICE: &str = "goggles-4a1f";

fn give(core: &mut Core, address: &str, name: &str) {
    give_with(core, address, name, &[OWN]);
}

fn give_with(core: &mut Core, address: &str, name: &str, names: &[&str]) {
    give_as(core, address, name, OWN, names);
}

fn give_as(core: &mut Core, address: &str, name: &str, host: &str, names: &[&str]) {
    core.give_network(Some(Network {
        address: address.into(),
        interface: LOOP.into(),
        name: name.into(),
        host: host.into(),
        device: DEVICE.into(),
        names: names.iter().map(|n| n.to_string()).collect(),
        ..Network::default()
    }));
}
