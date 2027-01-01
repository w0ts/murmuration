//! The goggles' whole view, and the receiver's picture alone, for all who show them elsewhere: the web page's browsers, players such as VLC
//! and OBS, the PC program and a TV. Each is read once here, however many watch, and here are the settings for who may see it, and the one
//! list of what was tried beside which receiver ([`bench`]). This program has no port in the network:
//! the others ask it over a socket ([`client`]). It runs with them, and has no switch of its own.

mod ahead;
pub mod bench;
pub mod client;
mod guard;
pub mod kept;
pub mod lack;
mod link;
mod may;
mod receiver;
mod reel;
pub mod rules;
mod seat;
mod serve;
#[cfg(any(test, feature = "testing"))]
pub mod source;
mod switch;
#[cfg(any(test, feature = "testing"))]
pub mod testing;
pub mod trust;

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use tg_plugin::{name, Core, Info, Page, Plugin, Result, Row, Setting, Tone};
use tg_sys::mdc::{Dji, Media};

use lack::Lack;
use link::Link;
use may::Now;
use rules::{modes, Mode, Picture, Rules};
pub use serve::{Config, Event, Server, Set, Ticket, MOST};
use switch::Switch;

/// Whether viewers see the front cameras, or Home closes them meanwhile. `root`: `/` of the goggles.
pub fn has_camera(root: &Path) -> bool {
    tg_panel::camera_share::is_on(&root.join("data/tinkerglass"))
}

/// What viewers get. The program that has the front cameras' picture is in the package with the feed. `own`: the plugin's folder.
///
/// `with`: whether they may see those cameras, and why there is no video of them.
fn seen(
    dji: Arc<dyn Media>,
    own: &Path,
    root: &Path,
    with: (Arc<AtomicBool>, Arc<Lack>),
) -> Arc<dyn Media> {
    if HAS_FEED && has_camera(root) {
        Arc::new(Switch::new(dji, own, root, with))
    } else {
        dji
    }
}

/// Its name among the plugins, and of its folder.
pub const ID: &str = "share";
/// In its folder.
pub const SOCKET: &str = "share.sock";
/// The link's path on the web page: this, its word, [`PLAYS`].
pub const LINKS: &str = "/live/";
pub const PLAYS: &str = ".mp4";
/// The same for everybody, when the setting is "Open", and for who logs in.
pub const LIVE: &str = "/live.mp4";
pub const LIVE_FEED: &str = "/feed.mp4";
/// Whether the program that makes the feed is in this package. Without it nobody sees a word of the feed.
pub const HAS_FEED: bool = cfg!(feature = "feed");

const TICK: Duration = Duration::from_millis(200);
const VIEW: &str = "view";
const FEED: &str = "feed";
const LINK: &str = "link";
const LASTS: [&str; 2] = ["Until restart", "Lasting"];
/// The core sets it once, on goggles that had other settings before there were these (os/core/src/before_share.rs).
const BEFORE: &str = "before";
/// The rows of a picture. Home treats the links as login data (`rust/home/src/web.rs`).
struct Rows {
    link: &'static str,
    new: &'static str,
    label: &'static str,
    new_label: &'static str,
    live: &'static str,
}

const fn rows(picture: Picture) -> Rows {
    match picture {
        Picture::View => Rows {
            link: "link",
            new: "new",
            label: "VLC, OBS link",
            new_label: "New link",
            live: LIVE,
        },
        Picture::Feed => Rows {
            link: "link-feed",
            new: "new-feed",
            label: "VLC, OBS link: Drone view",
            new_label: "New link: Drone view",
            live: LIVE_FEED,
        },
    }
}

fn setting(picture: Picture) -> &'static str {
    match picture {
        Picture::View => VIEW,
        Picture::Feed => FEED,
    }
}

fn pictures() -> impl Iterator<Item = Picture> {
    let is_there = |picture: &Picture| HAS_FEED || *picture == Picture::View;
    Picture::ALL.into_iter().filter(is_there)
}

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// `/` of the goggles.
    pub root: PathBuf,
    pub media: Arc<dyn Media>,
    pub look: Duration,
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
            media: Arc::new(Dji(c"tinkerglass_share")),
            look: Duration::from_secs(1),
        }
    }
}

/// The link of a picture.
struct Door {
    /// `None`: it is not shared, or a word could not be made.
    link: Option<Link>,
    number: u32,
}

pub struct Sharing<P = Goggles> {
    server: Server,
    root: PathBuf,
    doors: [Door; 2],
    /// Where the web page serves.
    web: Option<u16>,
    now: Option<Now>,
    /// Why there is no feed beside this receiver, by its own program.
    feed: Option<String>,
    is_viewed: bool,
    /// Whether viewers may see the front cameras, see [`Rules::has_room`].
    has_room: Arc<AtomicBool>,
    lack: Arc<Lack>,
    /// Told last.
    lacks: Option<&'static str>,
    place: PhantomData<P>,
}

impl<P: Place> Plugin for Sharing<P> {
    fn info() -> Info {
        let who = |picture, label| {
            let names: Vec<_> = modes(picture).iter().map(|(_, name)| *name).collect();
            Setting {
                default: Mode::Password.name().into(),
                ..Setting::choice(setting(picture), label, &names).unsure(Mode::Off.name())
            }
        };
        let link = Setting::choice(LINK, "Link valid", &LASTS).help("Goggles view: login too");
        let info = Info::new("Sharing", "Goggles view for browser, PC, TV, players")
            .follows(&["airdrop", "airplaytv", "screencast"])
            .setting(who(Picture::View, "Goggles view").help("Login or USB. Not encrypted"));
        let info = if HAS_FEED {
            // one for both links
            info.setting(who(Picture::Feed, "Drone view").help("Receiver's picture, without menus"))
                .setting(link)
        } else {
            info.setting(link.only_with(VIEW, Mode::Password.name()))
        };
        info.setting(
            Setting::switch(BEFORE, "PC, TV as before", false)
                .help("USB and TV, also in flight")
                .only_with(BEFORE, "on")
                .goes_with(VIEW)
                .unsure("off"),
        )
        .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let place = P::find(core.folder());
        let socket = core.folder().join(SOCKET);
        let has_room = Arc::new(AtomicBool::new(false));
        let lack = Arc::new(Lack::default());
        let media = seen(
            place.media,
            core.folder(),
            &place.root,
            (has_room.clone(), lack.clone()),
        );
        let config = Config {
            lack: lack.clone(),
            ..Config::usual(socket, place.root.clone(), media, place.look)
        };
        // closed until all is read
        let server = Server::start(config, Set::default())?;
        let mut this = Sharing {
            server,
            root: place.root,
            doors: Picture::ALL.map(|_| Door {
                link: None,
                number: std::process::id(),
            }),
            web: None,
            now: None,
            feed: None,
            is_viewed: false,
            has_room,
            lack,
            lacks: None,
            place: PhantomData,
        };
        pictures().for_each(|picture| this.make_link(core, picture));
        this.tell(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        while let Ok(event) = self.server.events.try_recv() {
            match event {
                Event::Log(text) => core.log(&text),
                Event::Web(port) => self.web = port,
                Event::Now(now) => self.now = Some(now),
                Event::Feed(why) => self.feed = why,
                Event::Viewed(is) => self.is_viewed = is,
                Event::Broken(why) => return core.fail(&why),
            }
            self.tell(core);
        }
        if self.lack.why() != self.lacks {
            self.lacks = self.lack.why();
            self.tell(core);
        }
    }

    fn setting(&mut self, core: &mut Core, key: &str) {
        match key {
            VIEW => self.make_link(core, Picture::View),
            FEED if HAS_FEED => self.make_link(core, Picture::Feed),
            LINK => {
                for link in self.doors.iter().filter_map(|door| door.link.as_ref()) {
                    log(core, link.keep(is_lasting(core)));
                }
            }
            _ => {}
        }
        self.tell(core);
    }

    fn network(&mut self, core: &mut Core) {
        self.tell(core);
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        let Some(picture) = pictures().find(|p| rows(*p).new == row) else {
            return;
        };
        let door = &mut self.doors[picture as usize];
        if let Some(link) = &mut door.link {
            let kept = link.renew(is_lasting(core));
            // also when it is not kept: the one before does not count any more
            door.number = door.number.wrapping_add(1);
            log(core, kept);
            self.tell(core);
        }
    }

    fn stop(self) {
        drop(self.server);
        tg_sys::mdc::leave();
    }
}

fn is_lasting(core: &Core) -> bool {
    core.setting(LINK) == LASTS[1]
}

/// Never the word.
fn log(core: &mut Core, kept: std::io::Result<()>) {
    if let Err(e) = kept {
        core.log(&format!("the link is not kept: {e}"));
    }
}

impl<P: Place> Sharing<P> {
    /// Off ends the link for good.
    fn make_link(&mut self, core: &mut Core, picture: Picture) {
        let door = &mut self.doors[picture as usize];
        if Mode::of(core.setting(setting(picture))) == Mode::Off {
            door.link = None;
            door.number = door.number.wrapping_add(1);
            return log(core, Link::forget(&self.root, picture));
        }
        if door.link.is_some() {
            return;
        }
        match Link::open(&self.root, picture, is_lasting(core)) {
            Ok((link, kept)) => {
                door.link = Some(link);
                log(core, kept);
            }
            Err(e) => core.log(&format!("no link: {e}")),
        }
    }

    /// The server what counts now, and the user what there is.
    fn tell(&self, core: &mut Core) {
        let at = self.web.and_then(|port| address(core, port));
        let mode = |picture| match picture {
            Picture::Feed if !HAS_FEED => Mode::Off,
            _ => Mode::of(core.setting(setting(picture))),
        };
        let ticket = |picture| {
            let door = &self.doors[picture as usize];
            let word = door.link.as_ref().map_or("", Link::word);
            let link = at.as_ref().filter(|_| !word.is_empty());
            Ticket {
                word: word.into(),
                link: door.number,
                address: link.map_or(String::new(), |at| {
                    format!("http://{at}{LINKS}{word}{PLAYS}")
                }),
            }
        };
        let set = Set {
            rules: Rules {
                view: mode(Picture::View),
                feed: mode(Picture::Feed),
                as_before: core.is_on(BEFORE),
            },
            view: ticket(Picture::View),
            feed: ticket(Picture::Feed),
        };
        let shared: Vec<_> = pictures().filter(|p| mode(*p) != Mode::Off).collect();
        // Home knows it by this name and closes the cameras (rust/home/src/services.rs, lacks_room)
        let lacks = self
            .lacks
            .map(|why| row("no-room", "Front camera", why.into()));
        let rows: Vec<_> = match &at {
            _ if shared.is_empty() => vec![],
            None => vec![row("no-web", PLAYERS, self.no_link().into())],
            Some(at) => shared
                .iter()
                .flat_map(|p| players(*p, mode(*p), &ticket(*p).address, at))
                .collect(),
        };
        // the most open one
        let all = shared.iter().map(|p| mode(*p));
        let first = all.max_by_key(|m| *m == Mode::Open).unwrap_or(Mode::Off);
        let feed = self
            .feed
            .as_deref()
            .filter(|_| mode(Picture::Feed) != Mode::Off);
        let detail = self
            .now
            .as_ref()
            .map_or("", |now| detail(now, &shared, feed));
        self.has_room.store(set.rules.has_room(), Ordering::Relaxed);
        let detail = Some(detail)
            .filter(|why| !why.is_empty())
            .or(self.lacks)
            .unwrap_or("");
        let rows = lacks.into_iter().chain(rows).collect();
        self.server.set(set);
        core.page(Page {
            note: String::new(),
            rows,
        });
        let tone = if self.is_viewed {
            Tone::Good
        } else {
            Tone::Quiet
        };
        core.status(tone, first.name(), detail);
    }

    fn no_link(&self) -> &'static str {
        match self.web {
            None => "Web page is off",
            Some(_) => "Web page over USB only",
        }
    }
}

const PLAYERS: &str = rows(Picture::View).label;

fn row(id: &str, label: &str, value: String) -> Row {
    Row {
        id: id.into(),
        label: label.into(),
        value,
        ..Row::default()
    }
}

/// How a player opens this picture.
fn players(picture: Picture, mode: Mode, link: &str, at: &str) -> Vec<Row> {
    let ours = rows(picture);
    match mode {
        Mode::Off => vec![],
        Mode::Open => vec![row(
            &format!("address-{}", picture.name()),
            ours.label,
            format!("http://{at}{}", ours.live),
        )],
        Mode::Password if link.is_empty() => vec![row(
            &format!("no-link-{}", picture.name()),
            ours.label,
            "Not available".into(),
        )],
        Mode::Password => vec![
            row(ours.link, ours.label, link.into()),
            Row {
                help: "Old link ends".into(),
                ..row(ours.new, ours.new_label, String::new())
            },
        ],
    }
}

/// Why there is none of what is shared now, or that a test runs. `feed`: what its own program says.
fn detail<'a>(now: &Now, shared: &[Picture], feed: Option<&'a str>) -> &'a str {
    let mut why = shared.iter().filter_map(|p| now.why_not(*p));
    let test = now.beside.filter(|_| now.is_bench).map(|one| one.is_tested);
    // with no receiver there is nothing to say
    let feed = feed.filter(|_| now.beside.is_some());
    feed.or(test).or_else(|| why.next()).unwrap_or("")
}

/// The easiest name, with the port where it is needed. `None`: the web page is in no network. Its port is 0 then.
fn address(core: &Core, port: u16) -> Option<String> {
    let network = core.network().filter(|_| port != 0)?;
    let names = name::addresses(&network.names, &network.device);
    let host = names.into_iter().next().unwrap_or(network.address.clone());
    Some(match port {
        80 => host,
        port => format!("{host}:{port}"),
    })
}
