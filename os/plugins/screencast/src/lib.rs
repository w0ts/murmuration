//! The drone's video on a PC: over USB when a PC asks there, else over the goggles' network when there is one. It only listens to what DJI's
//! video service hands out, and only while a PC watches.

mod drone;
mod lan;
mod liveview;
mod pc;
mod room;
mod session;
#[cfg(test)]
mod session_tests;
mod source;
#[cfg(test)]
mod testing;
mod usb;
mod wire;

use std::marker::PhantomData;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use plugin_share::client::Share;
use tg_plugin::{Core, Info, Page, Plugin, Result, Row, Tone};
use tg_sys::mdc::{Dji, Media};

pub use lan::Ports;
use lan::{Lan, Quota};
use session::{Host, Peer, Viewer, SWITCHED_OFF, USB_CAME};
use usb::Usb;

const PORTS: Ports = Ports {
    stream: 47800,
    discovery: 47801,
};

const TICK: Duration = Duration::from_millis(200);
const NETWORK_CHANGED: &str = "Network changed or disconnected";
const TRY_AGAIN: Duration = Duration::from_secs(1);
/// Anyone on the network could make it write more.
const LOG_LINES_A_MINUTE: u32 = 60;

/// What only the tests have otherwise than [`Goggles`].
pub struct Places {
    /// DJI's video of the camera.
    pub media: Arc<dyn Media>,
    pub ports: Ports,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(_: &Path) -> Places {
        Places {
            media: Arc::new(Dji(c"tinkerglass_screencast")),
            ports: PORTS,
        }
    }
}

pub struct ScreenShare<P = Goggles> {
    host: Arc<Host>,
    logs: Receiver<String>,
    log_quota: Quota,
    usb: Usb,
    lan: Option<Lan>,
    /// When the network was last looked at.
    was_on_usb: bool,
    ports: Ports,
    next_try: Instant,
    shown: Option<Shown>,
    place: PhantomData<P>,
}

/// What the status is made from.
#[derive(Clone, PartialEq)]
struct Shown {
    viewer: Option<Viewer>,
    address: Option<String>,
    trouble: Option<String>,
}

impl<P: Place> Plugin for ScreenShare<P> {
    fn info() -> Info {
        Info::new("Screen mirroring to PC", "Drone video on PC")
            .clears()
            .sends_screen()
            .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let place = P::find(core.folder());
        let (tell, logs) = mpsc::channel();
        let host = Arc::new(Host::new(place.media, Share::beside(core.folder()), tell));
        let usb = Usb::open(core.folder(), &host).map_err(|e| format!("USB error: {e}"))?;
        let mut this = ScreenShare {
            host,
            logs,
            log_quota: Quota::new(Duration::from_secs(60), LOG_LINES_A_MINUTE),
            usb,
            lan: None,
            was_on_usb: false,
            ports: place.ports,
            next_try: Instant::now(),
            shown: None,
            place: PhantomData,
        };
        this.network(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        while let Ok(line) = self.logs.try_recv() {
            if self.log_quota.take() {
                core.log(&line);
            }
        }
        if self.host.on_usb() != self.was_on_usb
            || (self.lan.is_some() && Instant::now() >= self.next_try)
        {
            self.connect(core);
        }
        self.show(core);
    }

    fn network(&mut self, core: &mut Core) {
        self.connect(core);
        self.show(core);
    }

    fn clear(folder: &Path) -> Result<()> {
        Ok(usb::clear(folder)?)
    }

    fn stop(mut self) {
        if let Some(mut lan) = self.lan.take() {
            lan.close(SWITCHED_OFF);
        }
        if let Err(e) = self.usb.close() {
            eprintln!("the files of the USB side stay: {e}");
        }
        tg_sys::mdc::leave();
    }
}

impl<P: Place> ScreenShare<P> {
    /// On the network when there is one, and no PC on USB. The PC that watched there is told why.
    fn connect(&mut self, core: &mut Core) {
        let on_usb = self.host.on_usb();
        self.was_on_usb = on_usb;
        self.host
            .trusts(core.network().and_then(|n| n.trusted.clone()));
        let network = core.network().filter(|_| !on_usb).cloned();
        let address = network.as_ref().and_then(|n| n.address.parse().ok());
        if self.lan.as_ref().map(|lan| lan.address) != address {
            if let Some(mut old) = self.lan.take() {
                old.close(if on_usb { USB_CAME } else { NETWORK_CHANGED });
            }
            if let (Some(network), Some(address)) = (network, address) {
                match Lan::new(address, &network.interface, self.ports, &self.host) {
                    Ok(lan) => self.lan = Some(lan),
                    Err(why) => core.log(&why),
                }
            }
        }
        self.next_try = Instant::now() + TRY_AGAIN;
        if let Some(lan) = &mut self.lan {
            lan.open();
        }
    }

    fn show(&mut self, core: &mut Core) {
        let lan = self.lan.as_ref();
        let shown = Shown {
            viewer: self.host.viewer(),
            address: lan.and_then(|lan| Some(format!("{}:{}", lan.address, lan.port()?))),
            trouble: lan.and_then(|lan| lan.trouble.clone()),
        };
        if self.shown.as_ref() == Some(&shown) {
            return;
        }
        shown.tell(core);
        self.shown = Some(shown);
    }
}

impl Shown {
    fn tell(&self, core: &mut Core) {
        let mut rows = vec![];
        if let Some(viewer) = &self.viewer {
            let detail = match &viewer.peer {
                Peer::Usb => "PC on USB".into(),
                Peer::Network(address) => format!("PC {address}"),
            };
            core.status(Tone::Good, "Sharing", &detail);
            rows.push(row(
                "viewer",
                "Watching",
                &format!("{}, {}", viewer.peer, viewer.format.name()),
            ));
        } else if let Some(trouble) = &self.trouble {
            core.status(Tone::Warning, "Waiting", trouble);
        } else {
            let network = self
                .address
                .as_ref()
                .map_or(String::new(), |address| format!(", or at {address}"));
            core.status(Tone::Quiet, "Waiting", &format!("For a PC on USB{network}"));
        }
        if let Some(address) = &self.address {
            rows.push(row("address", "Address", address));
        }
        core.page(Page {
            note: String::new(),
            rows,
        });
    }
}

fn row(id: &str, label: &str, value: &str) -> Row {
    Row {
        id: id.into(),
        label: label.into(),
        value: value.into(),
        ..Row::default()
    }
}
