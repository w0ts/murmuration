use tg_plugin::{Core, Info, Need, Network, Plugin, Result};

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
            // nobody else had it
            "shared" => give_with(core, "127.0.0.1", "Attic Goggles", &["goggles", OWN]),
            // others say that they have all of them
            "doubted" => give_with(core, "127.0.0.1", "Attic Goggles", &[]),
            // the User gives the goggles another name
            "renamed" => give(core, "127.0.0.1", "Mia's <3"),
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

fn give(core: &mut Core, address: &str, name: &str) {
    give_with(core, address, name, &[OWN]);
}

fn give_with(core: &mut Core, address: &str, name: &str, names: &[&str]) {
    core.give_network(Some(Network {
        address: address.into(),
        interface: LOOP.into(),
        name: name.into(),
        host: OWN.into(),
        device: "goggles-4a1f".into(),
        names: names.iter().map(|n| n.to_string()).collect(),
        ..Network::default()
    }));
}
