//! The other direction: a Mac, an Apple TV, or a TV with AirPlay, shows what is in the goggles. A plugin of its own, with the
//! encryption and the keys of this one. How and why this way: `os/plugins/AIRPLAY.md`.

mod cast;
mod client;
mod clock;
mod even;
mod find;
mod near;
mod own;
mod packet;
mod pair;
mod source;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;

use std::fmt::{self, Display};
use std::io::{self, ErrorKind};
use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use plugin_share::client::Share;
use plugin_share::rules::{Picture, Who};
use plugin_share::{has_camera, HAS_FEED};
use tg_plugin::{name, Core, Info, Need, Page, Plugin, Result, Row, Setting, Tone};
use tg_sys::mdc::Media;

use crate::announce;
use crate::display::Size;
use crate::keyring::Keyring;
use crate::trace::{self, Trace};
use cast::{Cast, Event, Job, To};
use find::{Finder, Tv};
pub use near::Near;
pub use own::{is_ours, Own};
/// For our program on the Mac (`os/mirror`): it shows the Mac's screen in the goggles, the same way round as the goggles show
/// theirs on a TV.
pub mod sender {
    pub use super::cast::{Cast, Event, Job, To};
    pub use super::find::{Finder, Tv, AIRPLAY, GOGGLES};
    pub use super::Fail;
    pub use crate::announce::GROUP;
    pub use crate::keyring::Keyring;
    pub use crate::trace::Trace;
}

const KEPT: &str = "/data/tinkerglass/data/airplaytv";
const CODE: &str = "code";
const FORGET: &str = "forget";
/// Which one the TV gets. Only where there is a feed to choose. The goggles have these words stored, so they stay; Home says them in
/// another way (`rust/home/src/field.rs`).
const PICTURE: &str = "picture";
const PICTURES: [&str; 2] = ["Whole goggles view", "Video feed"];
const STOP: &str = "stop";
const TV_ROW: &str = "tv:";
/// What has to be set there, as its System Settings call it.
const ON_THE_MAC: [(&str, &str); 2] = [
    ("AirPlay Receiver", "On"),
    ("Allow AirPlay for", "Anyone on the Same Network"),
];
/// Nobody was heard: it may be the network, or nobody is there.
const DEAF: &str = "No devices found. Wi-Fi may isolate them. Mac on this Wi-Fi, with:";
const TICK: Duration = Duration::from_millis(200);

const SCREEN: u64 = 1 << 7;
/// Any of them: the pairing that we know.
const PAIRING: u64 = 1 << 38 | 1 << 43 | 1 << 46 | 1 << 48;

/// Why a TV does not show it (any more).
#[derive(Debug)]
pub enum Fail {
    Io(io::Error),
    Closed,
    Silent,
    Stopped,
    /// No way there, or nobody takes the call.
    NotReached,
    /// It is there, but nobody waits for AirPlay.
    NoReceiver,
    Nonsense,
    Refused(u16),
    /// The code.
    Wrong,
    Wait,
    NotPaired,
    /// It has proven to be the one that we paired with, but does not know us any more.
    Forgotten,
    /// Not the one that we paired with.
    Stranger,
    /// Everybody could be behind it.
    AsksNoCode,
    /// It was paired, and is not any more, or it is another one.
    Changed,
    NoCode,
    Password,
    /// It has its own time but does not tell it.
    NoTime,
    NoPicture,
    Dji(String),
}

impl From<io::Error> for Fail {
    fn from(e: io::Error) -> Self {
        match e.kind() {
            ErrorKind::BrokenPipe | ErrorKind::ConnectionReset | ErrorKind::UnexpectedEof => {
                Fail::Closed
            }
            ErrorKind::HostUnreachable | ErrorKind::NetworkUnreachable => Fail::NotReached,
            ErrorKind::ConnectionRefused => Fail::NoReceiver,
            _ => Fail::Io(e),
        }
    }
}

impl Display for Fail {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Fail::Io(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                "Network too slow or device offline"
            }
            Fail::Io(e) => return write!(f, "Connection lost: {e}"),
            Fail::Closed => "Disconnected by device",
            Fail::Silent => "No response",
            Fail::Stopped => "Ended",
            Fail::NotReached => {
                "No connection. Check Wi-Fi and the device's firewall"
            }
            Fail::NoReceiver => {
                "AirPlay is off. Mac: System Settings, General, AirDrop & Handoff, AirPlay Receiver: On"
            }
            Fail::Nonsense => "Device not supported",
            Fail::Refused(401) | Fail::Password => {
                "AirPlay password not supported. Turn off on the device"
            }
            Fail::Refused(403) => {
                "Access denied. Mac: System Settings, General, AirDrop & Handoff, Allow AirPlay for: Anyone on the Same Network"
            }
            Fail::Refused(code) => return write!(f, "Refused by device ({code})"),
            Fail::Wrong => "Wrong code. Select the device again for a new code",
            Fail::Wait => "Too many wrong codes. Try again later",
            Fail::Stranger => {
                "Not paired with this Mac. Nothing sent"
            }
            Fail::AsksNoCode => {
                "Device without pairing code. Nothing sent. Goggles: turn on \"Pairing code\""
            }
            Fail::NotPaired | Fail::Forgotten => "Pairing rejected",
            Fail::Changed => {
                "Identity check failed. After a device reset: Forget paired devices, pair again"
            }
            Fail::NoCode => "Code entry timed out",
            Fail::NoTime => "No time sync with device",
            Fail::NoPicture => "No video",
            Fail::Dji(why) => return f.write_str(why),
        };
        f.write_str(text)
    }
}

/// What only the tests have otherwise than [`Goggles`].
pub struct Places {
    /// For what is kept over a restart.
    pub kept: PathBuf,
    /// The whole view, and the feed.
    pub media: [Arc<dyn Media>; 2],
    /// Where the network is asked for TVs.
    pub group: SocketAddrV4,
    /// For the closer look.
    pub trace: PathBuf,
    /// The goggles show other devices, too: that one is never offered.
    pub own: Own,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(own: &Path) -> Places {
        Places {
            kept: KEPT.into(),
            media: Picture::ALL.map(|picture| -> Arc<dyn Media> {
                Arc::new(Share::beside(own).view(Who::Tv, picture))
            }),
            group: announce::GROUP,
            trace: trace::FOLDER.into(),
            own: Own {
                kept: crate::KEPT.into(),
                has: Arc::new(is_ours),
                near: Near::of_goggles(Path::new(KEPT)),
            },
        }
    }
}

pub struct ToTv<P = Goggles> {
    trace: Trace,
    finder: Finder,
    address: Ipv4Addr,
    own: Own,
    ring: Arc<Keyring>,
    media: [Arc<dyn Media>; 2],
    /// What the user reads when none comes.
    no_video: &'static str,
    cast: Option<Cast>,
    events: Receiver<Event>,
    tell: Sender<Event>,
    now: Now,
    /// What the user sees already.
    said: Option<(Said, Page)>,
    place: PhantomData<P>,
}

/// `has_camera`: the view goes on while the front cameras are open.
fn no_video(has_camera: bool) -> &'static str {
    if has_camera {
        "No video"
    } else {
        "No video. Not available while the front camera is on"
    }
}

/// Tone, text, detail.
type Said = (Tone, String, String);

#[derive(Default)]
struct Now {
    code: bool,
    size: Option<Size>,
    /// Why the last one ended.
    why: Option<String>,
}

impl<P: Place> Plugin for ToTv<P> {
    fn info() -> Info {
        let help = "4 digits, shown on Mac or TV";
        let info = Info::new("Screen mirroring to Mac or TV", "AirPlay")
            .needs(Need::Network)
            .sends_screen();
        let info = if HAS_FEED {
            info.setting(Setting::choice(PICTURE, "Picture", &PICTURES))
        } else {
            info
        };
        info.setting(Setting::text(CODE, "Code", "").help(help))
            .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let network = core.network().ok_or("Wi-Fi is off")?;
        let address = network.address.parse()?;
        let place = P::find(core.folder());
        let ring =
            Keyring::open(&place.kept).map_err(|e| format!("Paired devices not readable: {e}"))?;
        let finder = Finder::start(find::AIRPLAY, address, place.group, place.own.clone())
            .map_err(|e| format!("Device search failed: {e}"))?;
        let (tell, events) = mpsc::channel();
        let mut this = ToTv {
            trace: Trace::new(&place.trace),
            finder,
            address,
            own: place.own,
            ring: Arc::new(ring),
            media: place.media,
            no_video: no_video(HAS_FEED && has_camera(Path::new("/"))),
            cast: None,
            events,
            tell,
            now: Now::default(),
            said: None,
            place: PhantomData,
        };
        this.show(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        self.trace.look();
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Code(waits) => self.now.code = waits,
                Event::Showing(size) => self.now.size = Some(size),
                Event::Over(why) => {
                    let why = why.map(|why| match why {
                        Fail::NoPicture => self.no_video.into(),
                        why => why.to_string(),
                    });
                    // there may be more than one in the list
                    let name = self.cast.as_ref().map(|c| c.tv.name.clone());
                    let why = why.map(|why| match &name {
                        Some(name) => format!("{name}: {why}"),
                        None => why,
                    });
                    if let Some(why) = &why {
                        core.log(why);
                    }
                    self.end_cast(core);
                    self.now.why = why;
                }
            }
        }
        self.show(core);
    }

    fn setting(&mut self, core: &mut Core, key: &str) {
        if key == PICTURE {
            // the same TV goes on with the other one
            if let Some(id) = self.cast.as_ref().map(|c| c.tv.id.clone()) {
                self.end_cast(core);
                self.choose(core, &id);
            }
            return self.show(core);
        }
        let code = core.setting(CODE).trim();
        if let Some(cast) = self
            .cast
            .as_ref()
            .filter(|_| key == CODE && !code.is_empty())
        {
            cast.code(code);
        }
    }

    /// Without a network the core ends it anyway.
    fn network(&mut self, core: &mut Core) {
        let ours = self.address.to_string();
        if core.network().is_some_and(|n| n.address != ours) {
            self.end_cast(core);
            match Self::start(core) {
                Ok(new) => *self = new,
                Err(e) => core.fail(&e.to_string()),
            }
        }
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        if row == STOP {
            self.end_cast(core);
        } else if row == FORGET {
            self.end_cast(core);
            if let Err(e) = self.ring.forget_all() {
                core.log(&format!("not forgotten: {e}"));
            }
        } else if let Some(id) = row.strip_prefix(TV_ROW) {
            self.choose(core, id);
        }
        self.show(core);
    }

    fn stop(mut self) {
        // the core does not listen any more
        self.let_go();
    }
}

/// All that is left there for the log. The rest is about nothing now.
fn last_words(events: &Receiver<Event>) -> Vec<String> {
    let texts = events.try_iter().filter_map(|event| match event {
        Event::Log(text) => Some(text),
        _ => None,
    });
    texts.collect()
}

impl<P: Place> ToTv<P> {
    /// The one that shows it already: that ends. Another one takes over.
    fn choose(&mut self, core: &mut Core, id: &str) {
        let had = self.cast.as_ref().is_some_and(|c| c.tv.id == id);
        self.end_cast(core);
        let tvs = self.finder.tvs();
        let Some(tv) = tvs.into_iter().find(|tv| tv.id == id && !had && fits(tv)) else {
            return;
        };
        // the address may be ours since it was found
        if (self.own.has)((*tv.address.ip()).into()) {
            return;
        }
        let ours = core.network().map(|n| n.name.clone());
        let is_feed = HAS_FEED && core.setting(PICTURE) == PICTURES[1];
        let picture = if is_feed {
            Picture::Feed
        } else {
            Picture::View
        };
        let job = Job {
            tv,
            // an Apple TV shows no code without one
            name: ours.unwrap_or_else(|| name::NAME.into()),
            ring: self.ring.clone(),
            media: self.media[picture as usize].clone(),
            to: To::ItsWay,
            tell: self.tell.clone(),
            trace: self.trace.clone(),
        };
        match Cast::start(job) {
            Ok(cast) => self.cast = Some(cast),
            Err(e) => core.log(&format!("not started: {e}")),
        }
    }

    /// What it said last is still for the log.
    fn end_cast(&mut self, core: &mut Core) {
        for text in self.let_go() {
            core.log(&text);
        }
    }

    /// Not named `end`: in `stop` that would be the plugin's own, which calls `stop` again.
    fn let_go(&mut self) -> Vec<String> {
        // it has ended when this is back: nothing more comes
        self.cast = None;
        self.now = Now::default();
        last_words(&self.events)
    }

    fn show(&mut self, core: &mut Core) {
        let new = (self.status(), self.page());
        if self.said.as_ref() != Some(&new) {
            core.status(new.0 .0, &new.0 .1, &new.0 .2);
            core.page(new.1.clone());
            self.said = Some(new);
        }
    }

    fn status(&self) -> Said {
        let said = |tone, text: &str, detail: &str| (tone, text.to_string(), detail.to_string());
        let Some(cast) = &self.cast else {
            return match &self.now.why {
                Some(why) => said(Tone::Warning, "Ended", why),
                // nobody uses it: Home gives a warning an orange dot and a notice
                None if self.finder.is_deaf() => {
                    said(Tone::Quiet, "No devices found", "No devices on this Wi-Fi")
                }
                None => said(Tone::Quiet, "Ready", "Select a device"),
            };
        };
        let name = &cast.tv.name;
        match self.now.size {
            _ if self.now.code => {
                said(Tone::Warning, "Enter code", &format!("Streaming to {name}"))
            }
            Some(size) => {
                let detail = format!("{} x {}", size.width, size.height);
                said(Tone::Good, &format!("On {name}"), &detail)
            }
            None => said(Tone::Quiet, "Connecting", name),
        }
    }

    fn page(&self) -> Page {
        let chosen = self.cast.as_ref().map(|c| c.tv.id.as_str());
        let tvs = self.finder.tvs();
        let stop = self.cast.as_ref().map(|c| Row {
            id: STOP.into(),
            label: "Stop".into(),
            state: c.tv.name.clone(),
            ..Row::default()
        });
        let found = tvs.iter().map(|tv| Row {
            label: label(tv, &tvs),
            ..row(tv, chosen, &self.now)
        });
        let mut rows: Vec<Row> = stop.into_iter().chain(found).collect();
        if tvs.is_empty() {
            rows.extend(ON_THE_MAC.map(|(label, value)| Row {
                id: label.into(),
                label: label.into(),
                help: "Mac: System Settings, General, AirDrop & Handoff".into(),
                value: value.into(),
                ..Row::default()
            }));
        }
        rows.push(Row {
            id: FORGET.into(),
            label: "Forget paired devices".into(),
            help: "New code required".into(),
            value: self.ring.count().to_string(),
            ..Row::default()
        });
        let note = if self.finder.is_deaf() {
            DEAF
        } else if tvs.is_empty() {
            "No devices found. Mac on the same Wi-Fi, with these settings:"
        } else {
            ""
        };
        Page {
            note: note.into(),
            rows,
        }
    }
}

/// Two may have the same name: then its address, too.
fn label(tv: &Tv, all: &[Tv]) -> String {
    let same = all.iter().filter(|other| other.name == tv.name);
    if same.count() < 2 {
        return tv.name.clone();
    }
    format!("{} ({})", tv.name, tv.address.ip())
}

fn row(tv: &Tv, chosen: Option<&str>, now: &Now) -> Row {
    let ours = chosen == Some(&tv.id);
    let (help, state) = match (fits(tv), ours) {
        (false, _) => ("", "Not supported"),
        (_, true) => ("Press: disconnect", ""),
        (_, false) => ("Press: connect", ""),
    };
    let value = match (ours, now.size) {
        (false, _) => "",
        (true, None) => "Connecting",
        (true, Some(_)) => "Connected",
    };
    Row {
        id: format!("{TV_ROW}{}", tv.id),
        label: tv.name.clone(),
        help: help.into(),
        state: state.into(),
        value: value.into(),
    }
}

fn fits(tv: &Tv) -> bool {
    tv.features & SCREEN != 0 && tv.features & PAIRING != 0
}
