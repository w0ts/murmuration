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
mod keys;
pub mod may;
mod mp4;
mod pace;
mod page;
pub mod path;
mod public;
mod rates;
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
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tg_plugin::{
    login, name, Core, Info, Network, Page, Plugin, Result, Row, Setting, Tone, NETWORK_OFF_KEY,
};

use may::Sources;
use plugin_share::client::Share;
use plugin_share::HAS_FEED;
use serve::{Config, Entrance, Event, Line, Server, VIEWER};
use tg_usbnet::{Back, Told, UsbNet, LOST, STAYS};

const TICK: Duration = Duration::from_millis(200);
/// The row that says who has the goggles' buttons in a browser.
const REMOTE: &str = "remote";
/// Its setting: the network adapter on the cable
const USB: &str = "usb";
/// Its setting: a receiver's picture, and nothing else, for who has no login. Only in a package without the video feed, which does this better
const VIDEO: &str = "video";
/// After the door in the network did not open: a network that comes and goes may have been gone again.
const AGAIN: Duration = Duration::from_secs(5);
/// It serves over the cable, and nobody in a network.
const NO_PASSWORD: &str = "Set in General, Device. USB only until then";
const NOTE: &str = "Login: General, Device. No login: USB, trusted Wi-Fi. Not encrypted.";

/// Without a login everybody on this Wi-Fi gets the recordings. Home says so at the switch (rust/home/src/downloads.rs).
fn no_password() -> Row {
    Row {
        id: "no-password".into(),
        label: "Recordings".into(),
        state: "No password: open to this Wi-Fi".into(),
        ..Row::default()
    }
}

/// Who has the goggles' buttons on the page "Screen". There is nothing to switch: a guest never has them.
fn buttons(has_password: bool) -> Row {
    let who = if has_password {
        "Login or USB"
    } else {
        "Wi-Fi: Password needed"
    };
    Row {
        id: REMOTE.into(),
        label: "Remote control".into(),
        value: who.into(),
        ..Row::default()
    }
}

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
    /// The Mac app, packed. It may be missing: the page says so.
    pub app: PathBuf,
    /// Whether the goggles make a network on the USB cable: only real ones.
    pub usb: bool,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

/// The USB network does not start, and why. When its program has ended while somebody uses USB, its adapter stays there, and after that
/// nobody takes it out before DJI's next mode: `boot.rc` does not, for init has the file of the installed version. `None`: it starts.
const NOT_YET: Option<&str> = Some("Not available");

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
            app: beside(&std::env::current_exe().unwrap_or_default()),
            usb: true,
        }
    }
}

/// Our program is `<module>/bin/<program>`, and the app one of the module's assets.
fn beside(program: &Path) -> PathBuf {
    let module = program.ancestors().nth(2).unwrap_or(Path::new("/"));
    module.join("assets/Murmuration-Screen-Mirroring.zip")
}

/// The network on the cable. It goes on while the server is another one, as after a setting: a computer would lose its address.
struct Cable {
    said: Receiver<Told>,
    entrance: Arc<Mutex<Option<Entrance>>>,
    /// Why the computer may not find the goggles.
    why_not: Option<&'static str>,
    /// It is in another mode of USB.
    stays: bool,
    net: UsbNet,
}

impl Cable {
    fn open(root: PathBuf, folder: &Path, shown: String) -> std::io::Result<Self> {
        let entrance: Arc<Mutex<Option<Entrance>>> = Arc::default();
        let (tell, said) = mpsc::channel();
        let door = entrance.clone();
        let config = tg_usbnet::Config {
            root,
            folder: folder.into(),
            shown,
        };
        let enters = move |stream| {
            let door = door.lock().unwrap_or_else(PoisonError::into_inner);
            // without a server the browser hears at once that there is none
            if let Some(door) = &*door {
                door.enter(stream);
            }
        };
        // the plugin may be gone already
        let tells = move |what| drop(tell.send(what));
        Ok(Cable {
            said,
            entrance,
            why_not: None,
            stays: false,
            net: UsbNet::start(config, enters, tells)?,
        })
    }

    fn leads_to(&self, server: Option<&Server>) {
        let mut door = self.entrance.lock().unwrap_or_else(PoisonError::into_inner);
        *door = server.map(Server::entrance);
    }
}

pub struct AirDrop<P = Goggles> {
    /// `None`: it did not start, is switched off, or this is a test.
    cable: Option<Cable>,
    /// The user switched it off.
    is_cable_off: bool,
    /// Whether the adapter is on the cable: for the server.
    usb: Arc<AtomicBool>,
    /// USB was changed when it was switched off: whether the computer comes back.
    back: Option<Back>,
    /// It did not, after that or while the network runs.
    is_lost: bool,
    /// The network on the cable is off, and its adapter is in USB all the same.
    is_left: bool,
    /// `None`: it did not start.
    server: Option<Server>,
    place: PhantomData<P>,
    /// The one it serves in. `None`: over the cable only.
    network: Option<Network>,
    /// The network is there, but the door in it did not open: when it is tried again, and why.
    shut: Option<(Instant, String)>,
    paused: Option<String>,
    watched: usize,
    shared: Vec<Line>,
}

impl<P: Place> Plugin for AirDrop<P> {
    fn info() -> Info {
        let info = Info::new("Web page", "Recordings, screen, settings, logs")
            .uses_network()
            .reads_card()
            .wants_login()
            .clears()
            .setting(
                Setting::switch(USB, "USB network", false)
                    .help(NOT_YET.unwrap_or("Loads a kernel module")),
            )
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
            is_cable_off: core.setting(USB) != "on",
            usb: Arc::default(),
            back: None,
            is_lost: false,
            is_left: false,
            cable: Self::cable(core),
            server: None,
            place: PhantomData,
            network: None,
            shut: None,
            paused: None,
            watched: 0,
            shared: vec![],
        };
        this.open(core)?;
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        // however many come and go meanwhile: said once
        let mut is_new = false;
        while let Some(Ok(event)) = self.server.as_ref().map(|s| s.events.try_recv()) {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Paused(why) => (self.paused, is_new) = (why, true),
                Event::Watched(browsers) => (self.watched, is_new) = (browsers, true),
                Event::Shared(lines) => (self.shared, is_new) = (lines, true),
                Event::Broken(why) => core.fail(&why),
            }
        }
        if is_new {
            self.show(core);
        }
        self.hear_cable(core);
        let place = P::find(core.folder());
        let is_left = self.cable.is_none() && place.usb && tg_usbnet::is_in(&place.root);
        if is_left != self.is_left {
            self.is_left = is_left;
            self.show(core);
        }
        if self.shut.as_ref().is_some_and(|s| Instant::now() >= s.0) {
            self.moves(core);
        }
    }

    /// Another user name or password, or a switch: who is in has to come in again, and visitors are gone.
    fn setting(&mut self, core: &mut Core, key: &str) {
        if key == NETWORK_OFF_KEY {
            // nobody has to go for that
            return self.show(core);
        }
        self.again(core);
    }

    fn pressed(&mut self, _: &mut Core, row: &str) {
        let viewer = row.strip_prefix(VIEWER).and_then(|n| n.parse().ok());
        if let (Some(viewer), Some(server)) = (viewer, &self.server) {
            server.ends(viewer);
        }
    }

    /// Over the cable it goes on, whatever happens here.
    fn network(&mut self, core: &mut Core) {
        let Some(server) = &self.server else { return };
        let now = core.network();
        let place = |n: &Network| (n.address.clone(), n.name.clone(), n.host.clone());
        if self.network.as_ref().map(place) != now.map(place) {
            return self.moves(core);
        }
        let (Some(ours), Some(now)) = (&mut self.network, now) else {
            return;
        };
        if now.trusted != ours.trusted {
            ours.trusted.clone_from(&now.trusted);
            server.trusts(ours.trusted.clone());
        } else if now.names == ours.names {
            return;
        }
        if now.names != ours.names {
            ours.names.clone_from(&now.names);
            server.named(&ours.names);
        }
        self.show(core);
    }

    fn stop(mut self) {
        self.close();
    }

    fn clear(folder: &Path) -> Result<()> {
        let place = P::find(folder);
        if place.usb {
            tg_usbnet::clear(&place.root)?;
        }
        Ok(())
    }
}

impl<P: Place> AirDrop<P> {
    /// `None`: switched off, or it does not start. The page works without it.
    fn cable(core: &mut Core) -> Option<Cable> {
        let place = P::find(core.folder());
        if !place.usb || core.setting(USB) != "on" {
            return None;
        }
        if let Some(why) = NOT_YET {
            core.log(&format!("no network over USB: {why}"));
            return None;
        }
        let shown = core.network().map(|n| n.name.clone());
        let shown = shown.filter(|n| !n.is_empty());
        let shown = shown.unwrap_or_else(|| name::NAME.into());
        match Cable::open(place.root, core.folder(), shown) {
            Ok(cable) => Some(cable),
            Err(e) => {
                core.log(&format!("no network over USB: {e}"));
                None
            }
        }
    }

    fn hear_cable(&mut self, core: &mut Core) {
        while let Some(Ok(told)) = self.cable.as_ref().map(|c| c.said.try_recv()) {
            match told {
                Told::Log(text) => core.log(&text),
                Told::Ready(is) => {
                    self.usb.store(is.is_ok(), Ordering::Release);
                    if let Some(cable) = &mut self.cable {
                        cable.why_not = is.err();
                    }
                    self.show(core);
                }
                Told::Computer(is_back) => self.lost(core, !is_back),
                Told::Stays(is) => {
                    if let Some(cable) = &mut self.cable {
                        cable.stays = is;
                    }
                    self.show(core);
                }
            }
        }
        if let Some(is_back) = self.back.as_mut().and_then(Back::look) {
            let is = if is_back { "" } else { "not " };
            core.log(&format!("USB: {is}configured after USB network off"));
            self.lost(core, !is_back);
            if is_back {
                self.back = None;
            }
        }
    }

    fn lost(&mut self, core: &mut Core, is_lost: bool) {
        if self.is_lost != is_lost {
            self.is_lost = is_lost;
            self.show(core);
        }
    }

    /// Without a password it serves over the cable alone: in a network nobody could log in.
    fn open(&mut self, core: &mut Core) -> Result<()> {
        // first over the cable: that goes on, also when the door in the network does not open
        let server = Server::start(Self::config(core, core.login(), None, &self.usb)?)?;
        if let Some(cable) = &self.cable {
            cable.leads_to(Some(&server));
        }
        self.server = Some(server);
        self.shut = None;
        (self.paused, self.watched, self.shared) = (None, 0, vec![]);
        self.moves(core);
        Ok(())
    }

    /// `network`: `None`: over the cable only.
    fn config(
        core: &Core,
        login: Option<login::Login>,
        network: Option<&Network>,
        usb: &Arc<AtomicBool>,
    ) -> Result<Config> {
        let place = P::find(core.folder());
        let address = network.map(|n| n.address.parse()).transpose()?;
        let network = network.cloned().unwrap_or_default();
        let name = Some(network.name).filter(|n| !n.is_empty());
        Ok(Config {
            name: name.unwrap_or_else(|| name::NAME.into()),
            host: network.host,
            device: network.device,
            names: network.names,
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
            trusted: network.trusted,
            share: Share::beside(core.folder()),
            look: place.look,
            idle: place.idle,
            whole: place.whole,
            usb: usb.clone(),
            app: place.app,
            video: !HAS_FEED && core.setting(VIDEO) == "on",
            most: serve::MOST,
        })
    }

    /// The network came, went or is another one: only its door.
    fn moves(&mut self, core: &mut Core) {
        let Some(server) = &mut self.server else {
            return;
        };
        let Some(login) = core.login() else {
            self.network = None;
            return self.show(core);
        };
        self.network = core.network().cloned();
        let before = self.shut.take().map(|(_, why)| why);
        match Self::enters(core, server, login, self.network.as_ref(), &self.usb) {
            Ok(()) => match (server.address, &server.no_cable) {
                (Some(address), _) => core.log(&format!("serving {address}")),
                (None, None) => core.log("serving over USB only"),
                // the server said why
                (None, Some(_)) => {}
            },
            Err(e) => {
                let why = e.to_string();
                // it is tried again and again, and the log is small
                if before.as_ref() != Some(&why) {
                    core.log(&why);
                }
                self.shut = Some((Instant::now() + AGAIN, why));
            }
        }
        self.show(core);
    }

    /// `Err`: it is in no network now.
    fn enters(
        core: &Core,
        server: &mut Server,
        login: login::Login,
        network: Option<&Network>,
        usb: &Arc<AtomicBool>,
    ) -> Result<()> {
        let config = match Self::config(core, Some(login.clone()), network, usb) {
            Ok(config) => config,
            Err(e) => {
                // the door in the network before does not stay open
                server.moves(Self::config(core, Some(login), None, usb)?)?;
                return Err(format!("Network address not valid: {e}").into());
            }
        };
        let port = config.port;
        let moved = server.moves(config);
        moved.map_err(|e| format!("Port {port} not available: {e}").into())
    }

    fn close(&mut self) {
        if let Some(cable) = &self.cable {
            cable.leads_to(None);
        }
        if let Some(mut server) = self.server.take() {
            server.end();
        }
    }

    /// The name first. The number stays beside it: not every computer finds a name. At the end the one over USB.
    fn show(&self, core: &mut Core) {
        let Some(server) = &self.server else { return };
        let (Some(address), Some(network)) = (server.address, &self.network) else {
            return self.show_cable(core, server.no_cable.as_deref());
        };
        let port = match address.port() {
            80 => String::new(),
            other => format!(":{other}"),
        };
        // the user chose no name, or "Goggles". There are names that no address can be made of: those were chosen
        let is_nameless = network.host == network.device && network.name == name::NAME;
        let names = name::addresses(&network.names, &network.device);
        let names = names.into_iter().map(|n| format!("{n}{port}"));
        let mut all: Vec<_> = names.chain([format!("{}{port}", address.ip())]).collect();
        let row = |(at, address): (usize, &String)| Row {
            id: format!("address{at}"),
            label: if at + 1 == all.len() {
                "IP address"
            } else {
                "Wi-Fi address"
            }
            .into(),
            value: format!("http://{address}"),
            help: if is_nameless && at + 1 < all.len() {
                "Own name: General, Device".into()
            } else {
                String::new()
            },
            ..Row::default()
        };
        core.page(Page {
            note: NOTE.into(),
            rows: all
                .iter()
                .enumerate()
                .map(row)
                .chain([self.usb_row()])
                .chain(network.trusted.as_ref().map(|_| no_password()))
                .chain([buttons(true)])
                .chain(self.lines())
                .collect(),
        });
        let address = format!("http://{}", all.remove(0));
        if self.usb_row().help.is_empty() {
            all.push(format!("USB: {}", door::CABLE));
        } else if self.is_lost {
            all.push(LOST.into());
        }
        let (tone, detail) = match (&self.paused, self.watched) {
            // on purpose, and Home announces every warning
            (Some(why), _) => (Tone::Quiet, why.clone()),
            (None, 0) => (Tone::Good, all.join("  ·  ")),
            (None, _) => (Tone::Good, "Screen being viewed".into()),
        };
        core.status(tone, &address, &detail);
    }

    /// For Home's page "Streaming".
    fn lines(&self) -> impl Iterator<Item = Row> + '_ {
        self.shared.iter().map(|line| Row {
            id: line.id.clone(),
            label: line.label.into(),
            state: line.state.clone(),
            value: line.value.clone(),
            ..Row::default()
        })
    }

    /// While nobody in a network can reach it. `no_cable`: nor over USB, and why.
    fn show_cable(&self, core: &mut Core, no_cable: Option<&str>) {
        if let Some(why) = no_cable {
            core.page(Page::default());
            let why = format!("USB not available: {why}");
            return core.status(Tone::Warning, "Not available", &why);
        }
        core.page(Page {
            note: NOTE.into(),
            rows: [self.usb_row(), buttons(core.login().is_some())]
                .into_iter()
                .chain(self.lines())
                .collect(),
        });
        if core.login().is_none() {
            return core.status(Tone::Warning, login::MISSING.0, NO_PASSWORD);
        }
        let (tone, detail) = match (&self.shut, &self.paused, self.watched) {
            (Some((_, why)), ..) => (Tone::Warning, why.as_str()),
            (None, None, 0) if self.is_lost => (Tone::Warning, LOST),
            (None, Some(why), _) => (Tone::Quiet, why.as_str()),
            (None, None, 0) if core.is_network_off() => (Tone::Quiet, "Wi-Fi is off"),
            (None, None, 0) => (Tone::Quiet, "No network connection"),
            (None, None, _) => (Tone::Good, "Screen being viewed"),
        };
        core.status(tone, "USB only", detail);
    }

    fn usb_row(&self) -> Row {
        let why = self.cable.as_ref().and_then(|c| c.why_not);
        let stays = self.cable.as_ref().map_or(self.is_left, |c| c.stays);
        let why = self.is_lost.then_some(LOST).or(why);
        let why = stays
            .then_some(STAYS)
            .or(why)
            .or(self.is_cable_off.then_some("USB network off"))
            .or(NOT_YET);
        Row {
            id: "usb".into(),
            label: "USB address".into(),
            value: format!("http://{}", door::CABLE),
            help: why.unwrap_or_default().into(),
            ..Row::default()
        }
    }

    /// The switch for the adapter on the cable. Nobody else has to go for that.
    fn switch_cable(&mut self, core: &mut Core) {
        // first the old one ends: it takes its adapter out
        self.back = self.cable.take().and_then(|cable| cable.net.stop());
        self.usb.store(false, Ordering::Release);
        self.is_lost = false;
        self.is_cable_off = core.setting(USB) != "on";
        let place = P::find(core.folder());
        if place.usb && !self.is_cable_off {
            if let Err(e) = tg_usbnet::allow(&place.root) {
                core.log(&format!("USB network: {e}"));
            }
        }
        self.cable = Self::cable(core);
        if let Some(cable) = &self.cable {
            cable.leads_to(self.server.as_ref());
        }
        self.show(core);
    }

    /// With the new login or another setting. Running downloads end.
    fn again(&mut self, core: &mut Core) {
        if self.is_cable_off == (core.setting(USB) == "on") {
            return self.switch_cable(core);
        }
        self.close();
        if let Err(e) = self.open(core) {
            core.fail(&e.to_string());
        }
    }
}
