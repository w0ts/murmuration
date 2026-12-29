//! Recordings share: the card's recordings as a network folder that Finder, Windows Explorer and the iPhone's Files open
//! (SMB 2.1 to 3.1.1). It only reads, unless the User allows changes, and only while nothing records and no DJI aircraft may be in the air. How and why this
//! way: `os/plugins/SMBSHARE.md`.

mod bytes;
mod changes;
mod conn;
#[cfg(test)]
mod conn_tests;
mod files;
mod info;
mod litter;
mod ntlm;
mod rest;
mod rpc;
pub mod server;
mod sign;
mod spnego;
mod status;
#[cfg(test)]
mod testing;

use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_plugin::{login, Core, Info, Need, Network, Page, Plugin, Result, Row, Setting, Tone};

pub use ntlm::{Password, Users};
use plugin_airdrop::may::{May, Sources};
use server::{Config, Event, Server};

/// The folder's name. It stays, so that saved connections do too.
pub const SHARE: &str = "Goggles";
const CHANGES: &str = "changes";
const TICK: Duration = Duration::from_millis(200);

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// The recordings.
    pub folder: PathBuf,
    /// Where the system lists its processes.
    pub processes: PathBuf,
    /// The system's folders are below it.
    pub root: PathBuf,
    pub port: u16,
    pub look: Duration,
    /// Where the network is told about it.
    pub group: SocketAddrV4,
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
            // clients know no other one
            port: 445,
            look: Duration::from_secs(1),
            group: tg_nearby::announce::GROUP,
        }
    }
}

pub struct SmbShare<P = Goggles> {
    config: Config,
    /// `None`: not now.
    server: Option<Server>,
    looked: Instant,
    may: May,
    clients: usize,
    /// A password is set.
    is_open: bool,
    place: PhantomData<P>,
}

impl<P: Place> Plugin for SmbShare<P> {
    fn info() -> Info {
        let changes = "Copy, rename, delete from computers";
        Info::new("SMB share", "Recordings on Mac, PC, iPhone")
            .needs(Need::Network)
            .needs(Need::Card)
            .setting(Setting::switch(CHANGES, "Write access", false).help(changes))
            .wants_login()
            .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let network = core.network().ok_or("Wi-Fi is off")?;
        let address: Ipv4Addr = network.address.parse()?;
        let (name, host) = (network.name.clone(), network.device.clone());
        let place = P::find(core.folder());
        let changes = core.is_on(CHANGES);
        // without a password nobody gets in: then it is not even there
        let login = core.login();
        let is_open = login.is_some();
        let users = Users {
            name: login.as_ref().map(|l| l.user.clone()).unwrap_or_default(),
            passwords: login.iter().map(|l| Password::new(&l.password)).collect(),
        };
        let config = Config {
            name,
            host,
            address,
            port: place.port,
            card: Sources {
                folder: place.folder,
                processes: place.processes,
                root: Some(place.root),
            },
            users,
            changes,
            look: place.look,
            group: Some(place.group),
        };
        let may = May::look(&config.card);
        let mut this = SmbShare {
            config,
            server: None,
            looked: Instant::now(),
            may,
            clients: 0,
            is_open,
            place: PhantomData,
        };
        this.open(core)?;
        this.show(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        // asked before the events: its last one is then among them
        let is_over = self.server.as_ref().is_some_and(Server::is_over);
        while let Some(Ok(event)) = self.server.as_ref().map(|s| s.events.try_recv()) {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Clients(count) => {
                    self.clients = count;
                    self.show(core);
                }
                Event::Over(may) => {
                    self.server = None;
                    self.clients = 0;
                    self.looked = Instant::now();
                    self.may = may;
                    core.log(&format!("paused: {:?}", self.may));
                    self.show(core);
                }
                Event::Broken(why) => return core.fail(&why),
            }
        }
        if is_over && self.server.is_some() {
            return core.fail("Crashed");
        }
        // without a password nothing is served, whatever the card does
        if self.is_open && self.server.is_none() && self.looked.elapsed() >= self.config.look {
            self.looked = Instant::now();
            if self.is_still_near() {
                return;
            }
            let may = May::look(&self.config.card);
            if may == self.may {
                return;
            }
            self.may = may;
            if let Err(e) = self.open(core) {
                return core.fail(&e.to_string());
            }
            self.show(core);
        }
    }

    /// Also with a new login. Whoever is in has to log in again.
    fn setting(&mut self, core: &mut Core, _key: &str) {
        self.again(core);
    }

    /// Without a network the core ends it anyway.
    fn network(&mut self, core: &mut Core) {
        let (address, name) = (self.config.address.to_string(), &self.config.name);
        let is_new = |n: &Network| n.address != address || n.name != *name;
        if core.network().is_some_and(is_new) {
            self.again(core);
        }
    }
}

impl<P: Place> SmbShare<P> {
    /// Paused because of an aircraft, and that has not changed: the open files of all programs need no look then.
    fn is_still_near(&self) -> bool {
        matches!(self.may, May::Not(_)) && May::around(&self.config.card) == self.may
    }

    /// If it may.
    fn open(&mut self, core: &mut Core) -> Result<()> {
        if !self.is_open || !matches!(self.may, May::Yes | May::Slowly) {
            return Ok(());
        }
        let port = self.config.port;
        let server = Server::start(self.config.clone())
            .map_err(|e| format!("Port {port} not available: {e}"))?;
        core.log(&format!("serving {}", server.address));
        self.server = Some(server);
        Ok(())
    }

    fn again(&mut self, core: &mut Core) {
        // its address has to be free
        self.server = None;
        match Self::start(core) {
            Ok(new) => *self = new,
            Err(e) => core.fail(&e.to_string()),
        }
    }

    fn show(&self, core: &mut Core) {
        // on purpose, and Home announces every warning
        let paused = |why: &str| (Tone::Quiet, "Paused".to_string(), why.to_string());
        let address = self.server.as_ref().map(|s| s.address);
        let (tone, text, detail) = match (&self.may, address) {
            _ if !self.is_open => {
                let (text, detail) = login::MISSING;
                (Tone::Warning, text.into(), detail.into())
            }
            (May::NoCard, _) => {
                let detail = "Starts with the first recording";
                (Tone::Warning, "No recordings yet".into(), detail.into())
            }
            (May::Not(why), _) => paused(why),
            (_, None) => paused("Starting"),
            (_, Some(address)) => (Tone::Good, "On".into(), format!("smb://{}", shown(address))),
        };
        core.status(tone, &text, &detail);
        let note = match address {
            None => detail,
            Some(_) if self.config.changes => {
                "Write access: avoid on open Wi-Fi. Paused while recording or flying.".into()
            }
            Some(_) => "Read only. Paused while recording or flying.".into(),
        };
        let row = |id: &str, label: &str, help: &str, value: String| Row {
            id: id.into(),
            label: label.into(),
            help: help.into(),
            value,
            ..Row::default()
        };
        let rows = address.map(|address| {
            let ip = address.ip();
            vec![
                row(
                    "name",
                    "Login",
                    "User name, password: General, Device",
                    self.config.users.name.clone(),
                ),
                row(
                    "mac",
                    "Mac",
                    "Finder: Go, Connect to Server",
                    format!("smb://{}/{SHARE}", shown(address)),
                ),
                row(
                    "iphone",
                    "iPhone, iPad",
                    "Files: ..., Connect to Server",
                    format!("smb://{}/{SHARE}", shown(address)),
                ),
                row(
                    "windows",
                    "Windows",
                    "Explorer address bar",
                    format!("\\\\{ip}\\{SHARE}"),
                ),
                row("clients", "Connected", "", self.clients.to_string()),
            ]
        });
        core.page(Page {
            note,
            rows: rows.unwrap_or_default(),
        });
    }
}

/// Without the port that everybody knows.
fn shown(address: std::net::SocketAddr) -> String {
    match address.port() {
        445 => address.ip().to_string(),
        _ => address.to_string(),
    }
}
