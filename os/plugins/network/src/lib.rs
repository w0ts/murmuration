//! The goggles' Wi-Fi: a hotspot of their own, or one of the networks they know. Other plugins learn about it from the core.
//!
//! DJI's own Wi-Fi uses the same radio. While that is on, this refuses to start and touches nothing.

mod again;
mod air;
mod band;
mod channel;
mod clock;
pub mod command;
mod control;
mod ear;
mod hotspot;
mod join;
mod known;
mod lease;
mod link;
mod names;
mod neighbours;
mod own;
mod run;
mod settings;
mod sntp;
mod system;
mod video;

use std::marker::PhantomData;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tg_plugin::{name, Core, Info, Need, Network, Page, Plugin, Result, Row, Tone};

use clock::{Clock, Way};
use known::Note;
use link::{Event, Worker};
use names::Named;
use run::Stop;
use settings::Link;
use system::System;
use video::Video;

const TICK: Duration = Duration::from_millis(200);
/// A name and its password are changed one after the other: only then the link starts again.
const SETTLES: Duration = Duration::from_secs(1);

/// Where things are and how long they may take. Only the tests have others than [`Goggles`].
pub struct Places {
    pub root: PathBuf,
    pub poll: Duration,
    /// To connect to a network, at first and when it is lost.
    pub patience: Duration,
    /// From the end of a video until 5 GHz comes back.
    pub calm: Duration,
    /// Before the link is made anew when its program ended by itself: longer than DJI's software takes to load the Wi-Fi driver again.
    pub again: Duration,
    /// Where the goggles answer to their names.
    pub group: SocketAddrV4,
    /// Two that know the time.
    pub time: [SocketAddrV4; 2],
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
            poll: Duration::from_secs(1),
            patience: Duration::from_secs(20),
            calm: Duration::from_secs(60),
            again: Duration::from_secs(5),
            group: tg_nearby::announce::GROUP,
            time: clock::SERVERS,
        }
    }
}

pub struct Wifi<P = Goggles> {
    /// Ends before the link: it says goodbye.
    named: Named,
    link: Link,
    running: Running,
    changed: Option<Instant>,
    /// As the link said it: without the goggles' name.
    up: Option<Network>,
    /// The name of that network, when it was joined.
    up_name: String,
    /// Of that network.
    router: Option<Ipv4Addr>,
    clock: Clock,
    /// The clock's minute on the page.
    minute: i64,
    /// The network it is on, when it joins one.
    joined: String,
    notes: Vec<Note>,
    /// A network is only on 5 GHz, which the user left out: a row allows it.
    may_allow: bool,
    /// Of the link, without the known networks.
    page: Page,
    /// It runs with an older list of networks. The new one counts when this connection ends.
    older: bool,
    /// The user wants this one now: it is tried first, this time.
    now: Option<String>,
    video: Video,
    place: PhantomData<P>,
}

/// The thread that has the link. It ends with this.
struct Running {
    events: Receiver<Event>,
    stop: Stop,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    fn start<P: Place>(core: &Core, link: Link, now: Option<String>, video: Video) -> Result<Self> {
        let folder = core.folder().to_path_buf();
        let Places {
            root,
            poll,
            patience,
            again,
            ..
        } = P::find(&folder);
        let (tell, events) = mpsc::channel();
        let stop = Stop::default();
        let worker = Worker {
            system: System {
                root,
                folder,
                name: name::clean(core.setting(settings::NAME)),
                stop: stop.clone(),
            },
            link,
            now,
            poll,
            patience,
            again,
            video,
            tell,
        };
        let thread = thread::Builder::new().spawn(move || worker.run())?;
        Ok(Running {
            events,
            stop,
            thread: Some(thread),
        })
    }
}

fn read(core: &Core) -> std::result::Result<Link, String> {
    let own = || {
        own::password(core.folder()).map_err(|e| {
            eprintln!("the hotspot's password: {e}");
            "Hotspot password not saved".to_string()
        })
    };
    let login = core.login().map(|login| login.password);
    Link::read(|key| core.setting(key), login, own)
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.set();
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the link's thread crashed");
        }
    }
}

impl<P: Place> Plugin for Wifi<P> {
    fn info() -> Info {
        settings::describe(Info::new("Wi-Fi", "Hotspot or Wi-Fi client"))
            .gives(Need::Network)
            .wants_login()
            .clears()
            .tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let link = read(core)?;
        let video = Video::new(P::find(core.folder()).calm);
        let running = Running::start::<P>(core, link.clone(), None, video.clone())?;
        Ok(Wifi {
            named: Named::default(),
            link,
            running,
            changed: None,
            up: None,
            up_name: String::new(),
            router: None,
            clock: Clock::new(core.folder()),
            minute: clock::minute(),
            joined: String::new(),
            notes: vec![],
            may_allow: false,
            page: Page::default(),
            older: false,
            now: None,
            video,
            place: PhantomData,
        }
        .shown(core))
    }

    fn tick(&mut self, core: &mut Core) {
        while let Ok(event) = self.running.events.try_recv() {
            match event {
                Event::Status(s) => core.status(s.tone, &s.text, &s.detail),
                Event::Page(page) => {
                    self.page = page;
                    self.show(core);
                }
                Event::Joined(name, notes) => {
                    (self.joined, self.notes, self.may_allow) = (name, notes, false);
                    self.show(core);
                }
                Event::Waits(waits) => self.wait(core, waits),
                // the others may have got other numbers meanwhile
                Event::Lost | Event::Nothing(..) | Event::Only(..) if self.older => {
                    return self.restart(core)
                }
                Event::Nothing(why, notes) => {
                    self.may_allow = false;
                    self.nothing(core, None, &why, notes);
                }
                Event::Only(on, helps, why, notes) => {
                    self.may_allow = helps;
                    self.nothing(core, Some(&on), &why, notes);
                }
                Event::Lost => {}
                Event::Up(network, name, router) => {
                    (self.up_name, self.router) = (name, router);
                    let host = self.host(core, &network);
                    self.named.start(&network, host, P::find(core.folder()));
                    self.give(core, Some(network));
                }
                Event::Log(text) => core.log(&text),
                Event::Failed(_) if self.older => return self.restart(core),
                Event::Failed(why) => {
                    self.give(core, None);
                    return core.fail(&why);
                }
            }
        }
        self.look_at_the_clock(core);
        let news = self.named.news();
        if !news.is_empty() {
            news.iter().for_each(|line| core.log(line));
            self.give(core, self.up.clone());
        }
        if self.changed.is_some_and(|at| at.elapsed() >= SETTLES) {
            self.changed = None;
            // the name may be new, and the link the same
            self.give(core, self.up.clone());
            match read(core) {
                Ok(link) if link == self.link => self.show(core),
                Ok(link) if self.link.stays(&link, &self.joined) => {
                    self.link = link;
                    self.older = true;
                    self.show(core);
                }
                _ => self.restart(core),
            }
        }
    }

    fn setting(&mut self, core: &mut Core, key: &str) {
        self.changed = Some(Instant::now());
        if known::is_login(key) {
            self.give(core, self.up.clone());
        }
    }

    /// One of the known networks is joined now, or changes its place in the order. Or the clock is set.
    fn pressed(&mut self, core: &mut Core, row: &str) {
        if row == clock::SET && matches!(self.link, Link::Join { .. }) {
            let way = self.up.as_ref().map(|up| Way {
                interface: up.interface.clone(),
                router: self.router,
            });
            let Places { root, time, .. } = P::find(core.folder());
            self.clock.press(root, way, time);
            return self.show(core);
        }
        if let Some(changes) = known::moved(row, |key| core.setting(key)) {
            return core.change(changes);
        }
        if let Some(changes) = known::allowed(row).filter(|_| self.may_allow) {
            return core.change(changes);
        }
        let Some(one) = known::pressed(row, |key| core.setting(key)) else {
            return;
        };
        if one.name == self.joined {
            return;
        }
        self.now = Some(one.name);
        self.restart(core);
    }

    fn clear(folder: &Path) -> Result<()> {
        let system = System {
            root: P::find(folder).root,
            folder: folder.into(),
            name: String::new(),
            stop: Stop::default(),
        };
        // ELRS Backpack may have the interface by now
        let _held = system.hold_now().map_err(|_| "Wi-Fi in use")?;
        system.clear_up();
        Ok(())
    }

    fn called(args: &[String]) -> Result<()> {
        lease::event(args.first().map_or("", String::as_str))
    }
}

impl<P: Place> Wifi<P> {
    fn look_at_the_clock(&mut self, core: &mut Core) {
        let news = self.clock.news();
        if let Some(text) = &news {
            core.log(text);
        }
        let minute = clock::minute();
        if news.is_some() || minute != self.minute {
            self.minute = minute;
            self.show(core);
        }
    }

    /// To the other plugins, with the name of now. The core tells them only what is new.
    fn give(&mut self, core: &mut Core, up: Option<Network>) {
        let named = up.clone().map(|network| {
            let host = self.host(core, &network);
            self.named.rename(&host);
            // while the settings change one after the other, a network can have another one's "off" for a moment
            let is_trusted = self.changed.is_none()
                && self.link.is_trusted(|key| core.setting(key), &self.up_name);
            Network {
                trusted: network.trusted.clone().filter(|_| is_trusted),
                name: name::clean(core.setting(settings::NAME)),
                names: self.named.names(),
                device: name::host("", &network.host),
                host,
                ..network
            }
        });
        if up.is_none() {
            self.named = Named::default();
        }
        self.up = up;
        core.give_network(named);
    }

    /// What they want to be called. `network`: as the link said it.
    fn host(&self, core: &Core, network: &Network) -> String {
        let name = name::clean(core.setting(settings::NAME));
        name::host(&name, &network.host)
    }

    fn wait(&mut self, core: &mut Core, waits: bool) {
        self.joined.clear();
        self.may_allow = false;
        self.page = Page::default();
        if waits {
            self.give(core, None);
            core.status(Tone::Warning, "Waiting", air::WHY);
            self.page.note = air::WHY.into();
        } else {
            core.status(Tone::Quiet, self.link.starting(), &self.link.title());
        }
        self.show(core);
    }

    /// It goes on searching. `only`: a network is only on a band that the user left out.
    fn nothing(&mut self, core: &mut Core, only: Option<&str>, why: &str, notes: Vec<Note>) {
        (self.joined, self.notes) = (String::new(), notes);
        self.page = Page {
            note: format!("{}. Retrying", only.unwrap_or(why)),
            rows: vec![],
        };
        self.give(core, None);
        let text = only.unwrap_or(match self.link {
            Link::Join { .. } => "Not connected",
            Link::Hotspot { .. } => "Hotspot down",
        });
        core.status(Tone::Warning, text, why);
        self.show(core);
    }

    fn shown(self, core: &mut Core) -> Self {
        self.show(core);
        self
    }

    fn show(&self, core: &mut Core) {
        let mut rows = match &self.link {
            Link::Join { .. } => {
                let known = known::rows(|key| core.setting(key), &self.notes, &self.joined);
                let allow = self.may_allow.then(known::allow_row);
                allow.into_iter().chain(known).collect()
            }
            Link::Hotspot { password, .. } if password.is_empty() => vec![],
            // only here, and only its own one: a status is shown and logged in other places too
            Link::Hotspot { password, own, .. } => vec![Row {
                id: "password".into(),
                label: "Password".into(),
                help: "For hotspot clients".into(),
                state: String::new(),
                value: if *own {
                    password.clone()
                } else {
                    "Device password".into()
                },
            }],
        };
        rows.extend(self.page.rows.iter().cloned());
        // a hotspot of the goggles has no internet
        if matches!(self.link, Link::Join { .. }) {
            rows.extend(self.clock.rows());
        }
        core.page(Page {
            note: self.page.note.clone(),
            rows,
        });
    }

    fn restart(&mut self, core: &mut Core) {
        self.give(core, None);
        if let Err(e) = self.again(core) {
            core.fail(&e.to_string());
        }
    }

    /// With the settings of now.
    fn again(&mut self, core: &mut Core) -> Result<()> {
        let link = read(core)?;
        core.status(Tone::Quiet, "Restarting", &link.title());
        self.running.stop.set();
        // the old one is gone before the new one starts
        if self
            .running
            .thread
            .take()
            .is_some_and(|t| t.join().is_err())
        {
            return Err("Wi-Fi stopped".into());
        }
        (self.joined, self.notes, self.page) = Default::default();
        self.may_allow = false;
        self.older = false;
        self.running =
            Running::start::<P>(core, link.clone(), self.now.take(), self.video.clone())?;
        self.link = link;
        self.show(core);
        Ok(())
    }
}
