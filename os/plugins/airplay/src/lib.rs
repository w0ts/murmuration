//! Shows the screen of a Mac, sent by our own program there. It speaks AirPlay, but Apple's devices do not see it: they insist on
//! a part that only Apple can give. How and why this way: `os/plugins/AIRPLAY.md`. Never while a DJI aircraft is connected, any aircraft is armed, or a receiver runs.

mod bridge;
mod codes;
mod display;
mod fairplay;
mod h264;
mod info;
mod keyring;
mod line;
mod pairing;
mod plist;
mod random;
#[cfg(test)]
mod replay_tests;
mod rtsp;
mod server;
mod session;
#[cfg(test)]
mod session_tests;
mod side;
mod srp;
mod stop;
#[cfg(test)]
mod testing;
mod tlv;
mod tool;
mod trace;
mod turns;
#[cfg(feature = "tv")]
pub mod tv;
mod video;

use std::io::ErrorKind;
use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tg_nearby::{announce, mdns, subnet};
use tg_plugin::{Core, Info, Need, Network, Page, Plugin, Result, Row, Setting, Tone};
use tg_screen::{Blocked, Bridge, Guard};

pub use display::{Display, Over, Picture, Size};
pub use session::Ports;

use codes::Codes;
use keyring::Keyring;
use server::Server;
use session::{Event, Shared};
use trace::Trace;

/// Who the goggles are for a phone.
const KEPT: &str = "/data/tinkerglass/data/airplay";
const CODE: &str = "code";
const FORGET: &str = "forget";
const TICK: Duration = Duration::from_millis(200);
const LOOKS_EVERY: Duration = Duration::from_secs(1);

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// The system's folders are below it.
    pub root: PathBuf,
    /// For what is kept over a restart.
    pub kept: PathBuf,
    pub display: Arc<dyn Display>,
    pub ports: Ports,
    /// Where the network is told about the goggles.
    pub group: SocketAddrV4,
    /// For the closer look: the switch, and what is seen.
    pub trace: PathBuf,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(_: &Path) -> Places {
        Places {
            root: "/".into(),
            kept: KEPT.into(),
            display: Arc::new(Bridge::goggles()),
            ports: Ports {
                control: 7000,
                picture: 7001,
                events: 7002,
                timing: 7003,
                sound: [7004, 7005],
            },
            group: announce::GROUP,
            trace: trace::FOLDER.into(),
        }
    }
}

pub struct AirPlay<P = Goggles> {
    /// `None`: it ends, to begin again.
    server: Option<Server>,
    ending: Option<JoinHandle<()>>,
    blocked: Blocked,
    shared: Arc<Shared>,
    events: Receiver<Event>,
    /// The next look at what blocks it.
    looks: Instant,
    now: Now,
    /// What the user sees already.
    said: Option<Said>,
    place: PhantomData<P>,
}

/// Tone, text, detail.
type Said = (Tone, String, String);

/// What goes on, for the status.
#[derive(Default)]
struct Now {
    phone: Option<String>,
    size: Option<Size>,
    /// Why the last one ended.
    why: Option<String>,
}

impl<P: Place> Plugin for AirPlay<P> {
    fn info() -> Info {
        let help = "Off: any device on network";
        Info::new(
            "Screen mirroring from Mac",
            "Murmuration Screen Mirroring app required",
        )
        .needs(Need::Network)
        .setting(Setting::switch(CODE, "Pairing code", true).help(help))
        .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let network = core.network().ok_or("Wi-Fi is off")?;
        let address: Ipv4Addr = network.address.parse()?;
        let (name, host) = (network.name.clone(), network.device.clone());
        let place = P::find(core.folder());
        let ring =
            Keyring::open(&place.kept).map_err(|e| format!("Paired devices not readable: {e}"))?;
        let (tell, events) = mpsc::channel();
        let shared = Arc::new(Shared {
            ring: Arc::new(ring),
            codes: Arc::new(Codes::new(core.is_on(CODE))),
            display: place.display,
            guard: Guard::new(&place.root),
            address,
            name,
            host,
            ports: place.ports,
            busy: false.into(),
            trace: Trace::new(&place.trace),
            tell,
        });
        let server = Server::start(shared.clone(), place.group).map_err(|e| match e.kind() {
            ErrorKind::AddrInUse => "Port in use by another program".to_string(),
            _ => format!("Not discoverable: {e}"),
        })?;
        core.log(&format!("waiting at {address}:{}", server.port));
        let mut this = AirPlay {
            server: Some(server),
            ending: None,
            blocked: Blocked::default(),
            looks: Instant::now(),
            shared,
            events,
            now: Now::default(),
            said: None,
            place: PhantomData,
        };
        this.look();
        this.page(core);
        this.show(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        self.shared.trace.look();
        if self.ending.as_ref().is_some_and(JoinHandle::is_finished) {
            return self.begin_again(core);
        }
        if Instant::now() >= self.looks && self.look() {
            self.page(core);
        }
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Connected(name) => {
                    self.now = Now {
                        phone: Some(name),
                        ..Now::default()
                    };
                    self.page(core);
                }
                Event::Picture(size) => self.now.size = Some(size),
                Event::Refused(why) => {
                    core.log(&why);
                    self.now.why = Some(why);
                }
                Event::Over(why) => {
                    if let Some(why) = &why {
                        core.log(why);
                    }
                    // when it left because of what it was refused, that is the reason
                    let why = why.or(self.now.why.take());
                    self.now = Now {
                        why,
                        ..Now::default()
                    };
                }
                Event::Broken(why) => return core.fail(&why),
            }
        }
        self.show(core);
    }

    fn setting(&mut self, core: &mut Core, _key: &str) {
        self.again(core);
    }

    /// Without a network the core ends it anyway.
    fn network(&mut self, core: &mut Core) {
        let (address, name) = (self.shared.address.to_string(), &self.shared.name);
        let is_new = |n: &Network| n.address != address || n.name != *name;
        if core.network().is_some_and(is_new) {
            self.again(core);
        }
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        match self.blocked.pressed(&self.shared.guard, row) {
            Some(counts) => {
                if counts {
                    core.log("the user says that the aircraft is on the ground and disarmed");
                }
                self.look();
            }
            None if row == FORGET => {
                if let Err(e) = self.shared.ring.forget_all() {
                    core.log(&format!("not forgotten: {e}"));
                }
            }
            None => return,
        }
        self.page(core);
        self.show(core);
    }

    /// The core waits 4 s at most when it ends itself.
    fn stop(mut self) {
        self.shared.display.hurry();
        if let Some(mut server) = self.server.take() {
            server.end();
        }
        self.wait_for_end();
    }

    fn called(args: &[String]) -> Result<()> {
        tool::main(args)
    }
}

impl<P: Place> AirPlay<P> {
    fn show(&mut self, core: &mut Core) {
        let new = self.status();
        if self.said.as_ref() != Some(&new) {
            core.status(new.0, &new.1, &new.2);
            self.said = Some(new);
        }
    }

    /// Whether something changed.
    fn look(&mut self) -> bool {
        self.looks = Instant::now() + LOOKS_EVERY;
        let new = Blocked::look(&self.shared.guard, self.now.phone.is_some());
        let changed = new != self.blocked;
        self.blocked = new;
        changed
    }

    fn status(&self) -> Said {
        let said = |tone, text: &str, detail: String| (tone, text.to_string(), detail);
        if self.server.is_none() {
            return said(Tone::Warning, "Restarting", String::new());
        }
        if let Some(phone) = &self.now.phone {
            let detail = self.now.size.map_or("Waiting for video".into(), |s| {
                format!("{} x {}", s.width, s.height)
            });
            return said(Tone::Good, &format!("{phone} connected"), detail);
        }
        if let Some(why) = &self.blocked.why {
            return said(self.blocked.tone(), "Not available", why.clone());
        }
        if let Some(code) = self.shared.codes.shown() {
            let detail = "Enter this code on the Mac".to_string();
            return said(Tone::Warning, &format!("Code {code}"), detail);
        }
        if let Some(why) = &self.now.why {
            return said(Tone::Warning, "Waiting", why.clone());
        }
        let detail = "Open Murmuration on the Mac".to_string();
        said(Tone::Good, "Waiting", detail)
    }

    fn page(&self, core: &mut Core) {
        let forget = Row {
            id: FORGET.into(),
            label: "Forget paired Macs".into(),
            help: "New code required".into(),
            value: self.shared.ring.count().to_string(),
            ..Row::default()
        };
        core.page(Page {
            note: self.blocked.note(),
            rows: self.blocked.row().into_iter().chain([forget]).collect(),
        });
    }

    /// With the new setting or address. A picture ends, which may take longer than the core waits for a sign of life.
    fn again(&mut self, core: &mut Core) {
        let Some(mut server) = self.server.take() else {
            return;
        };
        match thread::Builder::new().spawn(move || server.end()) {
            Ok(ending) => self.ending = Some(ending),
            Err(e) => core.fail(&format!("Restart failed: {e}")),
        }
        self.show(core);
    }

    fn wait_for_end(&mut self) {
        if self.ending.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the end of AirPlay crashed");
        }
    }

    fn begin_again(&mut self, core: &mut Core) {
        self.wait_for_end();
        match Self::start(core) {
            Ok(new) => *self = new,
            Err(e) => core.fail(&e.to_string()),
        }
    }
}
