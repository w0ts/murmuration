//! Plugins for the tests, in one file.

use std::process::{Command, ExitCode};
use std::thread::sleep;
use std::time::Duration;

use tg_plugin::{Core, Info, Need, Network, Page, Plugin, Result, Row, Setting, Tone};

const LONG: Duration = Duration::from_secs(3600);

/// Says what it is told.
struct Good {
    /// It cannot give back what it has.
    keeps: bool,
}
impl Plugin for Good {
    fn info() -> Info {
        Info::new("Good", "")
            .setting(Setting::choice("mode", "Mode", &["a", "b"]))
            .setting(Setting::secret("key", "Key"))
    }
    fn start(core: &mut Core) -> Result<Self> {
        core.status(Tone::Good, &format!("mode {}", core.setting("mode")), "");
        core.page(Page {
            note: "note".into(),
            rows: vec![Row {
                id: "row".into(),
                ..Row::default()
            }],
        });
        Ok(Good { keeps: false })
    }
    fn setting(&mut self, core: &mut Core, key: &str) {
        core.status(Tone::Good, &format!("{key} is {}", core.setting(key)), "");
    }
    fn pressed(&mut self, core: &mut Core, row: &str) {
        match row {
            "crash" => std::process::abort(),
            "panic" => panic!("on purpose"),
            "hang" => sleep(LONG),
            "keep" => self.keeps = true,
            "close" => core.close(),
            "fail" => core.fail("No signal"),
            // in its own group, and one that leaves it as programs in the background do
            "start programs" => {
                start(core, "sleep", &["3600"]);
                start(core, "setsid", &["sleep", "3600"]);
                core.status(Tone::Good, "started", "");
            }
            "shout" => (0..100_000).for_each(|n| eprintln!("shouted {n}")),
            "flood" => (0..100_000).for_each(|n| core.log(&n.to_string())),
            "change" => core.change([("mode".into(), "b".into())].into()),
            "change badly" => {
                let other = ("other".into(), "x".into());
                core.change([("mode".into(), "a".into()), other].into());
            }
            "network" => core.give_network(Some(Network {
                address: "0.0.0.0".into(),
                interface: "lo".into(),
                ..Network::default()
            })),
            _ => core.status(Tone::Warning, &format!("pressed {row}"), ""),
        }
    }
    fn end(self) -> Result<()> {
        eprintln!("cleared up");
        if self.keeps {
            return Err("Switch it off and on".into());
        }
        Ok(())
    }
}

/// Their numbers go into its folder.
fn start(core: &mut Core, program: &str, args: &[&str]) {
    match Command::new(program).args(args).spawn() {
        Ok(child) => {
            let file = core.folder().join(format!("{program}.pid"));
            std::fs::write(file, child.id().to_string())
                .expect("the plugin's folder can be written");
        }
        Err(e) => core.log(&format!("{program}: {e}")),
    }
}

struct Refuses;
impl Plugin for Refuses {
    fn info() -> Info {
        Info::new("Refuses", "")
    }
    fn start(_: &mut Core) -> Result<Self> {
        Err("No radio".into())
    }
}

struct Stays;
impl Plugin for Stays {
    fn info() -> Info {
        Info::new("Stays", "It does not stop")
    }
    fn start(_: &mut Core) -> Result<Self> {
        Ok(Stays)
    }
    fn stop(self) {
        sleep(LONG);
    }
}

/// The network comes a moment after the start.
struct Net;
impl Plugin for Net {
    fn info() -> Info {
        Info::new("Net", "")
            .gives(Need::Network)
            .tick(Duration::from_millis(100))
    }
    fn start(_: &mut Core) -> Result<Self> {
        Ok(Net)
    }
    fn tick(&mut self, core: &mut Core) {
        core.give_network(Some(Network {
            address: "192.168.4.1".into(),
            interface: "wlan0".into(),
            ..Network::default()
        }));
    }
    fn pressed(&mut self, core: &mut Core, _: &str) {
        core.fail("No signal");
    }
}

struct Drop;
impl Plugin for Drop {
    fn info() -> Info {
        Info::new("Drop", "").needs(Need::Network)
    }
    fn start(core: &mut Core) -> Result<Self> {
        let address = core
            .network()
            .ok_or("started without a network")?
            .address
            .clone();
        core.status(Tone::Good, &address, "");
        Ok(Drop)
    }
}

/// Serves the network while there is one, and also runs without.
struct Uses;
impl Plugin for Uses {
    fn info() -> Info {
        Info::new("Uses", "").uses_network()
    }
    fn start(core: &mut Core) -> Result<Self> {
        Uses.network(core);
        Ok(Uses)
    }
    fn network(&mut self, core: &mut Core) {
        let address = core.network().map_or("none", |n| &n.address).to_string();
        core.status(Tone::Good, &address, "");
    }
}

/// Sends the picture over the network, or without one also over USB.
struct Sends<const NETWORK: bool>;
impl<const NETWORK: bool> Plugin for Sends<NETWORK> {
    fn info() -> Info {
        let info = Info::new("Sends", "").sends_screen();
        if NETWORK {
            return info.needs(Need::Network);
        }
        info
    }
    fn start(_: &mut Core) -> Result<Self> {
        Ok(Sends)
    }
}

/// Has to be there before the network. It is, once somebody made the file `go`.
struct First;
impl Plugin for First {
    fn info() -> Info {
        Info::new("First", "")
            .before_network()
            .tick(Duration::from_millis(20))
    }
    fn start(_: &mut Core) -> Result<Self> {
        Ok(First)
    }
    fn tick(&mut self, core: &mut Core) {
        if core.folder().join("go").exists() {
            core.status(Tone::Good, "there", "");
        }
    }
}

/// The network does not come without it. With the file `slow` it takes a while, with `broken` it fails, and it notes each start.
struct Guard;
impl Plugin for Guard {
    fn info() -> Info {
        Info::new("Guard", "").guards_network()
    }
    fn start(core: &mut Core) -> Result<Self> {
        let folder = core.folder().to_path_buf();
        let starts = std::fs::read_to_string(folder.join("starts")).unwrap_or_default();
        std::fs::write(folder.join("starts"), starts + "+")?;
        if folder.join("slow").exists() {
            sleep(Duration::from_millis(700));
        }
        if folder.join("hangs").exists() {
            sleep(LONG);
        }
        if folder.join("broken").exists() {
            return Err("Broken".into());
        }
        Ok(Guard)
    }
    fn pressed(&mut self, _: &mut Core, _: &str) {
        std::process::abort();
    }
}

/// Changes something that stays: the file `changed`.
struct Changes;
impl Plugin for Changes {
    fn info() -> Info {
        Info::new("Changes", "").clears()
    }
    fn start(core: &mut Core) -> Result<Self> {
        std::fs::write(core.folder().join("changed"), "")?;
        Ok(Changes)
    }
    fn pressed(&mut self, _: &mut Core, row: &str) {
        match row {
            "hang" => sleep(LONG),
            _ => std::process::abort(),
        }
    }
    fn clear(folder: &std::path::Path) -> Result<()> {
        if folder.join("slow").exists() {
            std::fs::write(folder.join("clears"), std::process::id().to_string())?;
            sleep(LONG);
        }
        if folder.join("loud").exists() {
            (0..1000).for_each(|i| eprintln!("clearing {i}"));
        }
        let score = std::env::var("TG_OOM_SCORE").unwrap_or_default();
        std::fs::write(folder.join("score"), score)?;
        std::fs::remove_file(folder.join("changed"))?;
        Ok(())
    }
    fn stop(self) {
        // in order it would do that itself; the tests see by the file who did
    }
}

/// Needs one thing each.
struct Needy<const N: usize>(std::path::PathBuf);
impl<const N: usize> Plugin for Needy<N> {
    fn info() -> Info {
        Info::new("Needy", "").needs([Need::Card, Need::Usb, Need::Screen][N])
    }
    fn start(core: &mut Core) -> Result<Self> {
        core.status(Tone::Good, "has it", "");
        let folder = core.folder().to_path_buf();
        let starts = std::fs::read_to_string(folder.join("starts")).unwrap_or_default();
        std::fs::write(folder.join("starts"), starts + "+")?;
        Ok(Needy(folder))
    }
    fn pressed(&mut self, _: &mut Core, _: &str) {
        std::process::abort();
    }
    fn stop(self) {
        if self.0.join("slow").exists() {
            sleep(Duration::from_millis(1500));
        }
    }
}

/// Has nothing to do between a press and `done`. With `GIVES` others need it.
struct Rests<const GIVES: bool> {
    works: Vec<String>,
    folder: std::path::PathBuf,
}
impl<const GIVES: bool> Plugin for Rests<GIVES> {
    fn info() -> Info {
        let info = Info::new("Rests", "").tick(Duration::from_millis(20));
        if GIVES {
            return info.gives(Need::Network);
        }
        info
    }
    fn start(core: &mut Core) -> Result<Self> {
        let folder = core.folder().to_path_buf();
        let starts = std::fs::read_to_string(folder.join("starts")).unwrap_or_default();
        std::fs::write(folder.join("pid"), std::process::id().to_string())?;
        std::fs::write(folder.join("starts"), starts + "+")?;
        if folder.join("broken").exists() {
            return Err("Broken".into());
        }
        core.status(Tone::Good, "ready", "");
        core.page(Page {
            rows: vec![Row::default()],
            ..Page::default()
        });
        Ok(Rests {
            works: vec![],
            folder,
        })
    }
    fn tick(&mut self, core: &mut Core) {
        if self.works.is_empty() {
            core.rest();
        }
    }
    fn pressed(&mut self, core: &mut Core, row: &str) {
        match row {
            "crash" => std::process::abort(),
            "done" => self.works.clear(),
            _ => self.works.push(row.into()),
        }
        core.status(Tone::Good, &self.works.join(" "), "");
    }
    fn stop(self) {
        if self.folder.join("stuck").exists() {
            sleep(LONG);
        }
    }
}

/// Works for two others.
struct Helper;
impl Plugin for Helper {
    fn info() -> Info {
        Info::new("Helper", "").follows(&["good", "stays"])
    }
    fn start(_: &mut Core) -> Result<Self> {
        Ok(Helper)
    }
    fn pressed(&mut self, _: &mut Core, _: &str) {
        std::process::abort();
    }
}

fn main() -> ExitCode {
    tg_plugin::pack(&[
        ("rests", tg_plugin::run::<Rests<false>>),
        ("gives", tg_plugin::run::<Rests<true>>),
        ("good", tg_plugin::run::<Good>),
        ("refuses", tg_plugin::run::<Refuses>),
        ("stays", tg_plugin::run::<Stays>),
        // the same under the name of one that may take longer
        ("feed", tg_plugin::run::<Stays>),
        ("net", tg_plugin::run::<Net>),
        ("drop", tg_plugin::run::<Drop>),
        ("uses", tg_plugin::run::<Uses>),
        ("guard", tg_plugin::run::<Guard>),
        ("tv", tg_plugin::run::<Sends<true>>),
        ("share", tg_plugin::run::<Sends<false>>),
        ("first", tg_plugin::run::<First>),
        ("helper", tg_plugin::run::<Helper>),
        ("changes", tg_plugin::run::<Changes>),
        ("card", tg_plugin::run::<Needy<0>>),
        ("usb", tg_plugin::run::<Needy<1>>),
        ("screen", tg_plugin::run::<Needy<2>>),
    ])
}
