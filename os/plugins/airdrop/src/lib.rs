//! The goggles' web page: the card's recordings, the live screen, Settings and Logs in a browser, over the USB cable and in
//! trusted networks for everybody, else for who knows the user name and password of the goggles. Settings are Home's own pages, row by row, and Home decides what may be changed. Recordings are read only
//! while nothing records and no DJI aircraft may be in the air. The user knows it as "Web page". Recordings share (`plugins/smbshare`) uses its rules for paths, and for when the card may be read.

mod answer;
pub mod busy;
mod cable;
mod checks;
mod date;
mod delay;
mod door;
pub mod feed;
mod film;
mod home;
mod http;
pub mod may;
mod mp4;
mod pace;
mod page;
pub mod path;
mod remote;
mod serve;
mod shown;
/// Home's own: its colours and sizes.
#[path = "../../../../rust/home/src/theme.rs"]
#[rustfmt::skip]
pub mod theme;
#[cfg(test)]
mod serve_tests;
#[cfg(test)]
mod testing;
mod watch;

use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::time::Duration;

use tg_plugin::{
    login, name, Core, Info, Need, Network, Page, Plugin, Result, Row, Setting, Tone, Trusted,
};

use may::Sources;
use plugin_share::client::Share;
use plugin_share::HAS_FEED;
use serve::{Config, Event, Server};

const TICK: Duration = Duration::from_millis(200);
/// Its setting: the goggles' buttons on the page "Screen"
const REMOTE: &str = "remote";
/// Its setting: a receiver's picture, and nothing else, for who has no login. Only in a package without the video feed, which does this better
const VIDEO: &str = "video";
const NOTE: &str = "Login: General, Device. No login: USB, trusted Wi-Fi. Not encrypted.";

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// The recordings.
    pub folder: PathBuf,
    /// Where the system lists its processes.
    pub processes: PathBuf,
    /// Where the goggles say what flies.
    pub root: PathBuf,
    pub port: u16,
    /// Where the network's devices hear of it.
    pub group: SocketAddrV4,
    pub look: Duration,
    pub idle: Duration,
    pub whole: Duration,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(_: &Path) -> Places {
        Places {
            folder: "/mnt/media_rw/sdcard0/DCIM".into(),
            processes: "/proc".into(),
            root: "/".into(),
            port: 80,
            group: tg_nearby::announce::GROUP,
            look: Duration::from_secs(1),
            idle: Duration::from_secs(15),
            whole: Duration::from_secs(5),
        }
    }
}

pub struct AirDrop<P = Goggles> {
    /// `None`: there is no password.
    server: Option<Server>,
    place: PhantomData<P>,
    /// The goggles', as the pages show it.
    name: String,
    host: String,
    device: String,
    names: Vec<String>,
    trusted: Option<Trusted>,
    paused: Option<String>,
    watched: usize,
}

impl<P: Place> Plugin for AirDrop<P> {
    fn info() -> Info {
        let info = Info::new("Web page", "Recordings, screen, settings, logs")
            .needs(Need::Network)
            .reads_card()
            .wants_login()
            .setting(Setting::switch(REMOTE, "Remote control", false))
            .tick(TICK);
        if HAS_FEED {
            // Sharing has the setting for it
            return info;
        }
        info.setting(
            Setting::switch(VIDEO, "Video without login", false).help("Receiver video only"),
        )
    }

    fn start(core: &mut Core) -> Result<Self> {
        let mut this = AirDrop {
            server: None,
            place: PhantomData,
            name: String::new(),
            host: String::new(),
            device: String::new(),
            names: vec![],
            trusted: None,
            paused: None,
            watched: 0,
        };
        this.open(core)?;
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        while let Some(Ok(event)) = self.server.as_ref().map(|s| s.events.try_recv()) {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Paused(why) => {
                    self.paused = why;
                    self.show(core);
                }
                Event::Watched(browsers) => {
                    self.watched = browsers;
                    self.show(core);
                }
                Event::Broken(why) => core.fail(&why),
            }
        }
    }

    /// Another user name or password, or a switch: who is in has to come in again, and visitors are gone.
    fn setting(&mut self, core: &mut Core, _key: &str) {
        self.again(core);
    }

    /// Without a network the core ends it anyway.
    fn network(&mut self, core: &mut Core) {
        let Some(server) = &self.server else { return };
        let own = server.address.ip().to_string();
        let is_new = |n: &Network| n.address != own || n.name != self.name || n.host != self.host;
        let Some(network) = core.network() else {
            return;
        };
        if is_new(network) {
            return self.again(core);
        }
        if network.trusted != self.trusted {
            self.trusted.clone_from(&network.trusted);
            server.trusts(self.trusted.clone());
        }
        if network.names != self.names {
            self.names.clone_from(&network.names);
            server.named(&self.names);
            self.show(core);
        }
    }

    fn stop(mut self) {
        self.close();
    }
}

impl<P: Place> AirDrop<P> {
    /// It serves, or waits for a password.
    fn open(&mut self, core: &mut Core) -> Result<()> {
        let Some(login) = core.login() else {
            core.page(Page::default());
            core.status(Tone::Warning, login::MISSING.0, login::MISSING.1);
            return Ok(());
        };
        let network = core.network().ok_or("Wi-Fi is off")?.clone();
        let address: Ipv4Addr = network.address.parse()?;
        let place = P::find(core.folder());
        let config = Config {
            name: network.name.clone(),
            host: network.host.clone(),
            device: network.device.clone(),
            names: network.names.clone(),
            address,
            port: place.port,
            cable: Some(core.folder().join(cable::SOCKET)),
            group: Some(place.group),
            card: Sources {
                folder: place.folder,
                processes: place.processes,
                root: Some(place.root),
            },
            login,
            trusted: network.trusted.clone(),
            share: Share::beside(core.folder()),
            look: place.look,
            idle: place.idle,
            whole: place.whole,
            remote: core.setting(REMOTE) == "on",
            video: !HAS_FEED && core.setting(VIDEO) == "on",
            most: serve::MOST,
        };
        let server =
            Server::start(config).map_err(|e| format!("Port {} not available: {e}", place.port))?;
        core.log(&format!("serving {}", server.address));
        self.server = Some(server);
        (self.name, self.host) = (network.name, network.host);
        (self.device, self.names) = (network.device, network.names);
        self.trusted = network.trusted;
        (self.paused, self.watched) = (None, 0);
        self.show(core);
        Ok(())
    }

    fn close(&mut self) {
        if let Some(mut server) = self.server.take() {
            server.end();
        }
    }

    /// The names first. The number stays beside them: not every computer finds a name.
    fn show(&self, core: &mut Core) {
        let Some(server) = &self.server else { return };
        let port = match server.address.port() {
            80 => String::new(),
            other => format!(":{other}"),
        };
        let names = name::addresses(&self.names, &self.device);
        let names = names.into_iter().map(|n| format!("{n}{port}"));
        let mut all: Vec<_> = names
            .chain([format!("{}{port}", server.address.ip())])
            .collect();
        let row = |(at, address): (usize, &String)| Row {
            id: format!("address{at}"),
            label: if at + 1 == all.len() {
                "IP address"
            } else {
                "Address"
            }
            .into(),
            value: format!("http://{address}"),
            ..Row::default()
        };
        core.page(Page {
            note: NOTE.into(),
            rows: all.iter().enumerate().map(row).collect(),
        });
        let address = format!("http://{}", all.remove(0));
        let (tone, detail) = match (&self.paused, self.watched) {
            // on purpose, and Home announces every warning
            (Some(why), _) => (Tone::Quiet, why.clone()),
            (None, 0) => (Tone::Good, all.join("  ·  ")),
            (None, _) => (Tone::Good, "Screen being viewed".into()),
        };
        core.status(tone, &address, &detail);
    }

    /// With the new login or address. Running downloads end.
    fn again(&mut self, core: &mut Core) {
        self.close();
        if let Err(e) = self.open(core) {
            core.fail(&e.to_string());
        }
    }
}
