//! The server: a few browsers at once, over the USB cable and, while there is a network, on one address of it, in a thread of its own.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use plugin_share::client::Share;
use plugin_share::rules::{Mode, Picture, Who};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::net::sockopt::set_socket_send_buffer_size;
use tg_nearby::announce::{Announcer, Told};
use tg_nearby::{mdns, subnet::Subnet};
use tg_plugin::{login::Login, name, Trusted};

use crate::answer::{self, Answer, Site};
use crate::cable;
use crate::checks::{Around, Checks, Places};
use crate::delay::{self, Delay};
use crate::door::{Door, Entry, Way, CABLE};
use crate::feed::Feed;
use crate::film::Film;
use crate::home;
use crate::http::{self, Out, Parsed, Request, PHOTO};
use crate::may::{May, Sources};
use crate::pace::Pace;
use crate::page::{FEED, FILES, FILM, LINK, LINK_FEED, LIVE, LOGIN, LOGOUT, PLAY, RECORDINGS};
use crate::public;
use crate::remote::{self, Turn};
use crate::shown::Shown;
use crate::watch::{Show, Viewer};

#[path = "link.rs"]
mod link;
#[path = "place.rs"]
mod place;
#[path = "streams.rs"]
mod streams;
#[path = "visit.rs"]
mod visit;
#[cfg(test)]
pub use link::VIEWERS;
use link::{Comes, PATIENT};
pub use plugin_share::MOST;
use streams::ENDED;
pub use streams::{Line, VIEWER};
use visit::NONE;
#[cfg(test)]
pub use visit::VISITORS;

/// Browsers at once over the network. One more takes the place of somebody who is not in: see [`place`].
pub const PLACES: usize = 16;
/// More of them for the USB cable, which nobody in the network can take. A browser opens so many at once.
pub const CABLE_PLACES: usize = 6;
/// So many more stand in line, as the kernel lets them for `adb`.
const CABLE_WAITS: usize = 16;
/// Behind the address on the cable, while the goggles are no network there: without one of both nothing answers.
const NO_USB_NETWORK: &str = ", Mac app or USB network required";
const ALL_PLACES: usize = PLACES + CABLE_PLACES;
/// Of them, so many can watch the screen's small pictures, which are made for them. The video: `link.rs`.
pub const WATCHERS: usize = 3;
pub const REQUEST_MAX: usize = 4096;
/// Of a photo, read in one turn.
const PHOTO_PIECE: usize = 16 * 1024;
/// So little of the live picture waits on its way: what waits is old when it arrives. Linux doubles it. Beside Analog's noise DJI's video
/// has 13.6 Mbit/s: then this is 75 ms, or two pictures.
const LIVE_BUFFER: usize = 64 * 1024;
/// While no browser is there it looks so many times less often, and at the card while nothing of it is loaded: that goes through the open
/// files of all programs.
const AT_REST: u32 = 10;
/// After DJI's video service refused or ended. After a page was loaded again, the video before may not be given back yet.
const FILM_AGAIN: Duration = Duration::from_secs(1);
/// What the sharing service hears while there is no door in a network: then it has no links.
const NO_PORT: u16 = 0;

#[derive(Clone)]
pub struct Config {
    /// The goggles', for the pages and the lists of the network.
    pub name: String,
    /// These three: as in [`tg_plugin::Network`]. See also [`Server::named`].
    pub host: String,
    pub device: String,
    pub names: Vec<String>,
    /// `None`: there is no network, and nothing listens in one. See also [`Server::moves`].
    pub address: Option<Ipv4Addr>,
    pub port: u16,
    /// The socket for browsers on the USB cable: `adb` connects them to it. `None`: not over the cable.
    pub cable: Option<PathBuf>,
    /// Where it is announced. `None`: nowhere.
    pub group: Option<SocketAddrV4>,
    /// The recordings, and what is asked before they are read.
    pub card: Sources,
    /// Whether the goggles are a network on the cable now: then their address there needs no program on the computer.
    pub usb: Arc<AtomicBool>,
    /// See [`crate::Places::app`].
    pub app: PathBuf,
    /// `None`: over the cable alone.
    pub login: Option<Login>,
    /// As in [`tg_plugin::Network`]. See also [`Server::trusts`].
    pub trusted: Option<Trusted>,
    /// Where the video of the screen comes from, and who may see it.
    pub share: Share,
    /// How often it looks whether it may go on.
    pub look: Duration,
    /// A browser that takes nothing for this long is dropped.
    pub idle: Duration,
    /// One whose request is not whole after this, however it comes.
    pub whole: Duration,
    /// Who has no login gets a receiver's picture, and nothing else.
    pub video: bool,
    /// Bytes a second of the video for all together over the network, see [`MOST`].
    pub most: usize,
}

impl Config {
    /// What the user may type, for the pages.
    fn addresses(&self) -> Vec<String> {
        let mut all = name::addresses(&self.names, &self.device);
        all.extend(self.address.map(|a| a.to_string()));
        let needs = if self.usb.load(Ordering::Acquire) {
            ""
        } else {
            NO_USB_NETWORK
        };
        all.push(format!("USB: {CABLE}{needs}"));
        all
    }

    fn root(&self) -> PathBuf {
        self.card.root.clone().unwrap_or_else(|| "/".into())
    }
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Log(String),
    /// Why it may not read the card now, for the user. `None`: it may again.
    Paused(Option<String>),
    /// So many browsers show the screen.
    Watched(usize),
    /// What is shared, and who watches it.
    Shared(Vec<Line>),
    /// It ended by itself.
    Broken(String),
}

/// What is another one now, while browsers are there.
enum News {
    Names(Vec<String>),
    /// A browser that came over the cable's network.
    Cable(TcpStream),
    /// The user sends this viewer away.
    End(u32),
    /// Another network, or none. The last one is dropped when it was heard, and nothing listens in the network before any more.
    Moved(Box<Config>, Option<Lan>, Sender<()>),
}

/// The door in the network.
struct Lan {
    listener: TcpListener,
    address: SocketAddr,
    near: Subnet,
}

impl Lan {
    /// `None`: there is no network.
    fn open(config: &Config) -> io::Result<Option<Self>> {
        let Some(address) = config.address else {
            return Ok(None);
        };
        if address.is_unspecified() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "not the address of one network",
            ));
        }
        let listener = TcpListener::bind((address, config.port))?;
        listener.set_nonblocking(true)?;
        Ok(Some(Lan {
            address: listener.local_addr()?,
            listener,
            near: Subnet::of(address, &config.root()),
        }))
    }

    fn door(lan: Option<&Self>, config: &Config) -> Door {
        let Some((lan, address)) = lan.zip(config.address) else {
            return Door::without_network(config.login.as_ref());
        };
        let mut door = Door::new(
            config.login.as_ref(),
            address,
            lan.address.port(),
            &config.host,
        );
        door.named(&config.names);
        door
    }
}

/// For browsers on the USB cable that `adb` does not bring: [`tg_usbnet`] takes them on the cable's network alone.
#[derive(Clone)]
pub struct Entrance {
    news: Sender<News>,
    ring: Arc<UnixStream>,
}

impl Entrance {
    pub fn enter(&self, stream: TcpStream) {
        // when the server has ended the browser is told so: its connection ends
        if self.news.send(News::Cable(stream)).is_ok() {
            // when it is full, it rings already
            let _ = (&*self.ring).write(&[1]);
        }
    }
}

/// It serves until this is dropped.
pub struct Server {
    pub events: Receiver<Event>,
    /// In the network. `None`: there is none.
    pub address: Option<SocketAddr>,
    /// Why nobody can come over the cable. `None`: they can.
    pub no_cable: Option<String>,
    /// Closed to end it.
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
    announcer: Option<Announcer>,
    news: Sender<News>,
    /// Rung for news that cannot wait.
    ring: Arc<UnixStream>,
    tell: Sender<Event>,
    port: Arc<AtomicU16>,
    trusted: Arc<Mutex<Option<Trusted>>>,
}

impl Server {
    /// Over the cable only, whatever `config` says of a network: see [`Self::moves`].
    pub fn start(config: Config) -> io::Result<Self> {
        let config = nowhere(config);
        let (end, ended) = UnixStream::pair()?;
        let (bell, rung) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        rung.set_nonblocking(true)?;
        let (tell, events) = mpsc::channel();
        let (news, heard) = mpsc::channel();
        let (cable, no_cable) = match config.cable.as_deref().map(cable::open).transpose() {
            Ok(cable) => (cable, None),
            // the Wi-Fi works without it
            Err(e) => {
                let _ = tell.send(Event::Log(format!("not over USB: {e}")));
                (None, Some(e.to_string()))
            }
        };
        let door = Lan::door(None, &config);
        let port = Arc::new(AtomicU16::new(NO_PORT));
        let root = config.root();
        let trusted = Arc::new(Mutex::new(config.trusted.clone()));
        let places = Places {
            card: config.card.clone(),
            share: config.share.clone(),
            port: port.clone(),
            trusted: trusted.clone(),
        };
        let ring = Arc::new(bell.try_clone()?);
        let own_ring = ring.clone();
        // when it is full, it rings already
        let told = move || drop((&*ring).write(&[1]));
        let checks = Checks::start(places, config.look, told)?;
        let serving = Serving {
            checks,
            around: Around::closed(),
            heard_at: None,
            too_much: None,
            silent: None,
            begun: Instant::now(),
            token: home::token()?,
            door,
            heard,
            config,
            lan: None,
            cable,
            at_cable: VecDeque::new(),
            ended,
            bell,
            rung,
            tell: tell.clone(),
            clients: std::array::from_fn(|_| None),
            paused: None,
            show: None,
            guests: None,
            next_guests: Instant::now(),
            films: [None, None],
            shown: Shown::new(root),
            delay: Delay::default(),
            next_film: [Instant::now(); 2],
            no_film_why: Default::default(),
            film_said: String::new(),
            next_look: Instant::now(),
            watched: 0,
            number: 0,
            ended_ones: vec![],
            told: vec![],
            page_now: None,
            pace: Pace::new(Instant::now()),
            turn: Turn::default(),
            last_word: None,
        };
        let thread = std::thread::Builder::new().spawn(move || serving.run())?;
        Ok(Server {
            events,
            address: None,
            no_cable,
            end: Some(end),
            thread: Some(thread),
            announcer: None,
            news,
            ring: own_ring,
            tell,
            port,
            trusted,
        })
    }

    pub fn entrance(&self) -> Entrance {
        Entrance {
            news: self.news.clone(),
            ring: self.ring.clone(),
        }
    }

    /// The goggles have others now. Browsers stay.
    pub fn named(&self, names: &[String]) {
        // when it has ended by itself, it was said
        let _ = self.news.send(News::Names(names.into()));
    }

    pub fn ends(&self, viewer: u32) {
        let _ = self.news.send(News::End(viewer));
        let _ = (&*self.ring).write(&[1]);
    }

    /// Into another network, or out of one: with `config`, whose cable and card count no more. Who is there over the network has to go, who
    /// is there over the cable stays. `Err`: in no network now, and the cable goes on.
    pub fn moves(&mut self, config: Config) -> io::Result<()> {
        (self.announcer, self.address) = (None, None);
        self.trusts(None);
        self.port.store(NO_PORT, Ordering::Relaxed);
        // first the old door is shut: the new one may be at the same place
        self.hands_over(nowhere(config.clone()), None);
        let Some(lan) = Lan::open(&config)? else {
            return Ok(());
        };
        self.announcer = announce(&config, Some(&lan), &self.tell)?;
        self.address = Some(lan.address);
        self.port.store(lan.address.port(), Ordering::Relaxed);
        // before anybody can come in: the answer to who asks is never the one for the network before
        self.trusts(config.trusted.clone());
        self.hands_over(config, Some(lan));
        Ok(())
    }

    fn hands_over(&self, config: Config, lan: Option<Lan>) {
        let (done, is_done) = mpsc::channel();
        // when it has ended by itself, it was said, and nothing listens any more
        let _ = self.news.send(News::Moved(Box::new(config), lan, done));
        let _ = (&*self.ring).write(&[1]);
        let _ = is_done.recv();
    }

    /// Whether anybody may come in without a login. Who did so before, and may not now, is sent away.
    pub fn trusts(&self, trusted: Option<Trusted>) {
        let mut now = self.trusted.lock().unwrap_or_else(PoisonError::into_inner);
        *now = trusted;
    }

    /// Afterwards its address is free.
    pub fn end(&mut self) {
        self.announcer = None;
        self.end = None;
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the server crashed");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end();
    }
}

/// The same in no network.
fn nowhere(config: Config) -> Config {
    Config {
        address: None,
        trusted: None,
        names: vec![],
        ..config
    }
}

/// `None`: nowhere.
fn announce(
    config: &Config,
    lan: Option<&Lan>,
    tell: &Sender<Event>,
) -> io::Result<Option<Announcer>> {
    let (Some(lan), Some(address), Some(group)) = (lan, config.address, config.group) else {
        return Ok(None);
    };
    let service = mdns::Service {
        name: config.name.clone(),
        kind: "_http._tcp",
        host: config.device.clone(),
        address,
        port: lan.address.port(),
        text: vec![],
    };
    let (log, tell) = (tell.clone(), tell.clone());
    let told = move |what: Told| {
        if let Told::Announced(name) = what {
            // the plugin may be gone already
            let _ = log.send(Event::Log(format!("announced as {name:?}")));
        }
    };
    // the address still works without it
    let broken = move |e| {
        let _ = tell.send(Event::Log(format!(
            "no longer in the lists of the network: {e}"
        )));
    };
    Announcer::start(service, group, lan.near, told, broken).map(Some)
}

struct Client {
    stream: TcpStream,
    /// When it connected, or last took a part of its answer.
    last: Instant,
    peer: IpAddr,
    over_cable: bool,
    way: Way,
    /// Of this server's: what the page "Streaming" calls it by, and since when it is there.
    number: u32,
    since: Instant,
    /// Nobody is known until the request was looked at.
    comes: Comes,
    request: Vec<u8>,
    does: Does,
}

/// A drone's photo on its way.
struct Photo {
    /// Who sends it, as it was found before the photo was read.
    who: home::Who,
    got: Vec<u8>,
    /// So much is to come.
    left: usize,
}

enum Does {
    Ask,
    /// First it is looked whether it may be answered.
    Look(Asks),
    Take(Answer),
    Watch(Viewer),
    /// Without a login: only what [`Serving::guests`] makes.
    Visit(Viewer),
    Fill(Photo),
    /// Home is asked, and answers soon.
    Wait(home::Question),
    /// It has its answer: closing before it does could cost it the end of the answer (RFC 9112, 9.6).
    Leave,
}

#[derive(Clone)]
struct Asks {
    request: Request,
    /// Only an answer to a later question counts.
    since: Instant,
    /// It was at the door already, and only the card is still looked at.
    entry: Option<Entry>,
}

struct Serving {
    config: Config,
    checks: Checks,
    /// The last answer.
    around: Around,
    /// When it was asked. `None`: too long ago.
    heard_at: Option<Instant>,
    /// Since when all viewers together need more than [`MOST`].
    too_much: Option<Instant>,
    /// Since when no video comes for those that play it.
    silent: Option<Instant>,
    begun: Instant,
    /// In our pages, and nowhere else.
    token: String,
    door: Door,
    heard: Receiver<News>,
    lan: Option<Lan>,
    cable: Option<UnixListener>,
    /// From the cable's network, until there is a place.
    at_cable: VecDeque<TcpStream>,
    ended: UnixStream,
    /// Rung for each new picture.
    bell: UnixStream,
    rung: UnixStream,
    tell: Sender<Event>,
    /// Those of the network, then those of the cable.
    clients: [Option<Client>; ALL_PLACES],
    paused: Option<String>,
    /// Only while somebody watches.
    show: Option<Show>,
    /// The same for visitors: a receiver's picture, never the whole screen.
    guests: Option<Show>,
    /// Not earlier again.
    next_guests: Instant,
    /// The whole view and the feed: each only while somebody watches it, and the sharing service allows it.
    films: [Option<Film>; 2],
    /// For the video.
    shown: Shown,
    delay: Delay,
    next_film: [Instant; 2],
    /// Why the last one ended, for the user.
    no_film_why: [String; 2],
    /// Why there was no video, for the log once.
    film_said: String,
    next_look: Instant,
    watched: usize,
    /// Of the last browser that came.
    number: u32,
    /// Whom the user has sent away a moment ago.
    ended_ones: Vec<streams::Ended>,
    /// What Home was told last.
    told: Vec<Line>,
    /// Home's page in the picture, once it was looked in this turn.
    page_now: Option<Option<String>>,
    pace: Pace,
    /// Whose buttons count.
    turn: Turn,
    /// Home was told to let a button go. Kept open: it may not have read it yet.
    last_word: Option<home::Question>,
}

impl Serving {
    fn run(mut self) {
        if let Err(e) = self.serve() {
            self.tell(Event::Broken(e.to_string()));
        }
    }

    /// Nobody listens any more: the end is near.
    fn tell(&self, event: Event) {
        let _ = self.tell.send(event);
    }

    /// `Err`: it ended by itself.
    fn serve(&mut self) -> io::Result<()> {
        loop {
            self.hear_checks();
            let now = Instant::now();
            if now >= self.next_look {
                let rests = self.clients.iter().all(Option::is_none) && self.around.is_there;
                let look = self.config.look * if rests { AT_REST } else { 1 };
                self.next_look = now + look;
                self.checks.around.every(look);
                self.mind_trust();
                self.mind_card();
                self.look_at_watchers();
                self.look_at_visitors();
                self.tell_shared();
            }
            for client in &mut self.clients {
                client.take_if(|c| {
                    // there is nothing for a player while login data is on the screen
                    let waits =
                        matches!(&c.does, Does::Watch(v) if v.is_player() && v.rest().is_empty());
                    if waits {
                        c.last = now;
                    }
                    let asks = matches!(c.does, Does::Ask);
                    let longest = if asks {
                        self.config.whole
                    } else {
                        self.config.idle
                    };
                    now.duration_since(c.last) > longest
                });
            }
            self.count();
            let now = Instant::now();
            let early = self.pace.waits(now);
            let longest = self.next_look.saturating_duration_since(now);
            self.page_now = None;
            let ready = self.wait(early.map_or(longest, |e| e.min(longest)), early.is_some())?;
            if ready.end {
                return Ok(());
            }
            if ready.picture {
                while matches!(self.rung.read(&mut [0; 64]), Ok(1..)) {}
                self.hear_checks();
            }
            self.hear_news();
            self.choose();
            self.mind_visitors();
            for i in 0..ALL_PLACES {
                let watches =
                    |c: &Client| matches!(c.does, Does::Watch(_) | Does::Visit(_) | Does::Look(_));
                if ready.clients[i]
                    || ready.picture && self.clients[i].as_ref().is_some_and(watches)
                {
                    self.serve_client(i);
                }
            }
            if ready.new {
                self.greet();
            }
            if ready.cable {
                self.greet_cable();
            }
            // they come many at once: nobody goes for them who had no time to ask yet
            while self.clients[PLACES..].iter().any(Option::is_none) {
                let Some(stream) = self.at_cable.pop_front() else {
                    break;
                };
                // the number that this browser has come to. Without one nobody knows what it may call us
                if let Ok(SocketAddr::V4(ours)) = stream.local_addr() {
                    self.seat(stream, Ipv4Addr::LOCALHOST.into(), Way::Cable(*ours.ip()));
                }
            }
        }
    }

    /// `early`: no recording is sent now.
    fn wait(&self, longest: Duration, early: bool) -> io::Result<Ready> {
        // when all are busy a new browser waits, it is not turned away
        let listens = |over_cable| match self.place(over_cable) {
            Some(_) => PollFlags::IN,
            None => PollFlags::empty(),
        };
        let mut all = vec![
            PollFd::new(&self.ended, PollFlags::IN),
            PollFd::new(&self.rung, PollFlags::IN),
        ];
        let lan = all.len();
        let doors = self.lan.iter().map(|l| &l.listener);
        all.extend(doors.map(|l| PollFd::new(l, listens(false))));
        let cable = all.len();
        all.extend(self.cable.iter().map(|c| PollFd::new(c, listens(true))));
        let fixed = all.len();
        let mut places = vec![];
        for (i, client) in self.clients.iter().enumerate() {
            let Some(client) = client else { continue };
            let wants = match &client.does {
                Does::Take(answer) if early && answer.is_download() => continue,
                // the bell rings for it
                Does::Look(_) => continue,
                Does::Take(_) => PollFlags::OUT,
                // also whether it is still there
                Does::Watch(viewer) | Does::Visit(viewer) if !viewer.rest().is_empty() => {
                    PollFlags::IN | PollFlags::OUT
                }
                Does::Wait(question) if question.is_sending() => PollFlags::OUT,
                Does::Watch(_)
                | Does::Visit(_)
                | Does::Ask
                | Does::Fill(_)
                | Does::Leave
                | Does::Wait(_) => PollFlags::IN,
            };
            all.push(match &client.does {
                Does::Wait(question) => PollFd::new(&question.line, wants),
                _ => PollFd::new(&client.stream, wants),
            });
            places.push(i);
        }
        let longest = Timespec::try_from(longest).map_err(io::Error::other)?;
        let mut ready = Ready::default();
        match poll(&mut all, Some(&longest)) {
            Err(rustix::io::Errno::INTR) => return Ok(ready),
            done => done?,
        };
        let is = |fd: &PollFd| !fd.revents().is_empty();
        (ready.end, ready.picture) = (is(&all[0]), is(&all[1]));
        ready.new = all[lan..cable].iter().any(is);
        ready.cable = all[cable..fixed].iter().any(is);
        for (fd, place) in all[fixed..].iter().zip(places) {
            ready.clients[place] = is(fd);
        }
        Ok(ready)
    }

    /// A browser that is gone, or was dropped because of a pause meanwhile, leaves its place free.
    fn serve_client(&mut self, i: usize) {
        let Some(mut client) = self.clients[i].take() else {
            return;
        };
        let stays = match client.does {
            Does::Ask => self.listen_to(&mut client),
            Does::Look(_) => self.go_on(&mut client),
            Does::Fill(_) => self.fill(&mut client),
            Does::Take(_) => client.give(&mut self.pace),
            Does::Watch(_) => self.picture_to(&mut client),
            Does::Visit(_) => self.feed_to(&mut client),
            Does::Wait(_) => client.hear(),
            Does::Leave => client.see_off(),
        };
        if stays.is_ok() {
            self.clients[i] = Some(client);
        }
    }

    fn picture_to(&mut self, client: &mut Client) -> io::Result<()> {
        let page = self.page_for(client);
        let video = match &client.does {
            Does::Watch(viewer) => viewer.video,
            _ => None,
        };
        let film = video.and_then(|p| self.films[p as usize].as_ref());
        client.show(self.show.as_ref(), film, page.as_deref())
    }

    /// Home's page in the picture: only for who may click in it. It is in a file, which is read once for all of them.
    fn page_for(&mut self, client: &Client) -> Option<String> {
        let clicks = |v: &Viewer| v.video == Some(Picture::View) && !v.is_player();
        let is_for = matches!(&client.does, Does::Watch(v) if clicks(v));
        if !is_for || !client.comes.is_in() {
            return None;
        }
        if self.page_now.is_none() {
            self.page_now = Some(self.look_at_page());
        }
        self.page_now.clone().flatten()
    }

    fn look_at_page(&mut self) -> Option<String> {
        let now = Instant::now();
        let page = self.shown.page(self.delay.long(), now).map(str::to_string);
        if let Some(film) = &self.films[Picture::View as usize] {
            let large = |at| film.large(at, at + delay::MOST);
            let before = self.delay.long();
            self.delay.look(self.shown.turned(), now, large);
            let long = self.delay.long();
            if long != before {
                let long = long.as_millis();
                self.tell(Event::Log(format!(
                    "video: clicks count {long} ms after a new page"
                )));
            }
        }
        page
    }

    /// Only for devices in our own network: not over the goggles' other ones, such as the USB cable's.
    fn greet(&mut self) {
        let Some(lan) = &self.lan else { return };
        let Ok((stream, from)) = lan.listener.accept() else {
            return;
        };
        if lan.near.has(from.ip()) {
            self.seat(stream, from.ip(), Way::Network);
        }
    }

    /// The computer on the cable: who may use `adb` there may do everything already.
    fn greet_cable(&mut self) {
        let Some(Ok((stream, _))) = self.cable.as_ref().map(UnixListener::accept) else {
            return;
        };
        // both are only a file number, and nothing is asked of it that only TCP has
        let stream = TcpStream::from(OwnedFd::from(stream));
        self.seat(stream, Ipv4Addr::LOCALHOST.into(), Way::Adb);
    }

    fn seat(&mut self, stream: TcpStream, peer: IpAddr, way: Way) {
        let over_cable = way.is_cable();
        let Some(place) = self.place(over_cable) else {
            return;
        };
        if let Err(e) = if over_cable { Ok(()) } else { at_once(&stream) } {
            self.tell(Event::Log(format!("the screen may come late: {e}")));
        }
        if stream.set_nonblocking(true).is_ok() {
            self.number = self.number.wrapping_add(1);
            self.next_look = self.next_look.min(Instant::now() + self.config.look);
            self.clients[place] = Some(Client {
                stream,
                last: Instant::now(),
                peer,
                over_cable,
                way,
                number: self.number,
                since: Instant::now(),
                comes: Comes::Unknown,
                request: vec![],
                does: Does::Ask,
            });
        }
    }

    fn listen_to(&mut self, client: &mut Client) -> io::Result<()> {
        let mut bytes = [0; REQUEST_MAX];
        let Some(n) = later(client.stream.read(&mut bytes[client.request.len()..]))? else {
            return Ok(());
        };
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        let from = client.request.len();
        client.request.extend_from_slice(&bytes[from..from + n]);
        // its time goes on: the whole request has to come within it, however slowly
        let parsed = http::parse(&client.request, REQUEST_MAX);
        if parsed == Parsed::More {
            return Ok(());
        }
        // the login is in it
        client.request = vec![];
        client.last = Instant::now();
        match parsed {
            Parsed::Request(request) => {
                let known = self.known_for(&request, client);
                client.does = Does::Look(Asks {
                    request: *request,
                    since: known.unwrap_or_else(Instant::now),
                    entry: None,
                });
                if known.is_some() {
                    return self.go_on(client);
                }
                self.checks.around.ask();
                Ok(())
            }
            bad => {
                client.does = Does::Take(answer::bad(&bad));
                client.give(&mut self.pace)
            }
        }
    }

    /// A press does not wait for another look at the goggles: the last regular one counts, as for a picture that is watched. Home
    /// looks itself whether a drone is about, before each press. Only on the cable and with the login: whether the network is still
    /// trusted has to be asked anew.
    fn known_for(&self, request: &Request, client: &Client) -> Option<Instant> {
        if !client.over_cable && !self.door.has_login(request, client.peer, Instant::now()) {
            return None;
        }
        let asks = home::parts(request.body.as_deref()?)?.asks;
        let is_new = |at: &Instant| at.elapsed() < self.config.look * 3 / 2;
        self.heard_at
            .filter(|at| asks.starts_with(remote::KEYS) && is_new(at))
    }

    fn hear_news(&mut self) {
        while let Ok(news) = self.heard.try_recv() {
            match news {
                News::Names(names) => {
                    self.door.named(&names);
                    self.config.names = names;
                }
                News::Cable(stream) if self.at_cable.len() < CABLE_WAITS => {
                    self.at_cable.push_back(stream)
                }
                News::Cable(_) => {}
                News::End(viewer) => self.send_off(viewer),
                News::Moved(config, lan, _done) => {
                    for client in &mut self.clients {
                        client.take_if(|c| !c.over_cable);
                    }
                    self.let_go(|_, over_cable| !over_cable);
                    self.door = Lan::door(lan.as_ref(), &config);
                    (self.config, self.lan) = (*config, lan);
                }
            }
        }
    }

    /// In another network, or without the user's trust, who is there without a login has to go, also in the middle of a download.
    fn mind_trust(&mut self) {
        // one silent answer does not count
        if self.around.trust == Some(false) {
            for client in &mut self.clients {
                client.take_if(|c| c.comes == Comes::Trust);
            }
        }
    }

    /// Another answer counts at once, also for who is there.
    fn hear_checks(&mut self) {
        let last = self.checks.around.last();
        let at = last.as_ref().map(|(at, _)| *at);
        if at != self.heard_at {
            self.heard_at = at;
            // too old: nobody knows it any more
            self.around = last.map_or_else(Around::closed, |(_, around)| around);
            self.next_look = Instant::now();
        }
    }

    /// The request, once it was looked whether it may be answered.
    fn go_on(&mut self, client: &mut Client) -> io::Result<()> {
        let asks = match &client.does {
            Does::Look(asks) if self.heard_at.is_some_and(|at| at >= asks.since) => asks.clone(),
            _ => return Ok(()),
        };
        client.does = self.answer(&asks, client);
        if !matches!(client.does, Does::Look(_)) {
            client.last = Instant::now();
        }
        match client.does {
            Does::Watch(_) => self.picture_to(client),
            Does::Visit(_) => self.feed_to(client),
            Does::Wait(_) | Does::Look(_) | Does::Fill(_) => Ok(()),
            _ => client.give(&mut self.pace),
        }
    }

    fn answer(&mut self, asks: &Asks, client: &mut Client) -> Does {
        let asks = &self.mind_out(asks);
        let request = &asks.request;
        if let Some(number) = client.way.leads(request) {
            return Does::Take(answer::leads(request.head, &number));
        }
        if Self::word(request).is_some() {
            return self.by_link(request, client);
        }
        let now = Instant::now();
        let is_trusted = client.over_cable || self.around.trust == Some(true);
        // a wrong login in a trusted network counts once
        let known = asks.entry.clone();
        let known = known.filter(|e| *e == Entry::In || *e == Entry::Free && is_trusted);
        let entry = if let Some(entry) = known {
            entry
        } else if client.over_cable {
            self.door.ask_cable(request, client.way, client.peer, now)
        } else {
            self.door.ask(request, client.peer, is_trusted, now)
        };
        self.log_wrong(&entry, client);
        let asks = &Asks {
            entry: Some(entry.clone()),
            ..asks.clone()
        };
        client.comes = match entry {
            Entry::In => Comes::Login,
            Entry::Free if client.over_cable => Comes::Cable,
            Entry::Free => Comes::Trust,
            _ => Comes::Unknown,
        };
        if !client.comes.is_in() {
            // the login page has them, too
            let letters = matches!(entry, Entry::Ask).then(|| answer::letters(request));
            if let Some(letters) = letters.flatten() {
                return Does::Take(letters);
            }
            if let Some(does) = Some(&entry)
                .filter(|e| **e == Entry::Ask)
                .and_then(|_| self.openly(request, client))
            {
                return does;
            }
            if entry == Entry::Ask && self.config.video {
                if let Some(does) = self.visit(request, client) {
                    return does;
                }
            }
            return Does::Take(self.outside(request, &entry));
        }
        if request.path == LOGIN.as_bytes() {
            if !client.is_known() {
                // in a trusted network nobody has to, but only then the login can be changed
                let waits = self.door.waits(client.peer, now);
                return Does::Take(self.outside(request, &waits.map_or(Entry::Ask, Entry::Wait)));
            }
            let is_shared = !self.cards(client).is_empty();
            return Does::Take(answer::inside(request.head, is_shared));
        }
        if request.path == LOGOUT.as_bytes() && request.is_ours && client.comes == Comes::Login {
            self.log_out(client);
            return Does::Take(answer::logged_out(request.head));
        }
        if let Some(picture) = Self::file(request) {
            return self.play(request, client, picture);
        }
        let of = [(LINK, Picture::View), (LINK_FEED, Picture::Feed)];
        let of = of.iter().find(|(path, _)| request.path == path.as_bytes());
        if let Some((_, picture)) = of.filter(|_| request.is_ours) {
            // a guest of the network would keep it when it goes
            let may = client.is_known();
            let link = Some(self.around.rights.of(*picture).address.clone())
                .filter(|a| may && !a.is_empty());
            return Does::Take(answer::link(request.head, link));
        }
        if request.path == LIVE.as_bytes() {
            return self.live(request, client, false, None);
        }
        if let Some((picture, true)) = public::watched(&request.path) {
            return self.live(request, client, true, Some(picture));
        }
        for (path, wants) in [(FILM, None), (FEED, Some(Picture::Feed))] {
            if request.path == path.as_bytes() {
                return self.live(request, client, true, wants);
            }
        }
        if request.path == PHOTO.as_bytes() {
            return self.begin_photo(request, client);
        }
        if let Some(body) = &request.body {
            return self.ask_home(asks, body, client);
        }
        if let Some(letters) = answer::letters(request) {
            return Does::Take(letters);
        }
        let is_file = [PLAY, FILES]
            .iter()
            .any(|p| request.path.starts_with(p.as_bytes()));
        let card = match self.card_for(asks) {
            None if is_file => return Does::Look(asks.clone()),
            card => card.unwrap_or(May::NoCard),
        };
        let config = self.config.clone();
        let site = Site {
            token: &self.token.clone(),
            remote: client.is_known(),
            over_cable: client.over_cable,
            cards: self.cards(client),
            has_login: client.comes == Comes::Login,
            is_guest: !client.is_known(),
            // for a guest there is only the one
            feed: client.is_known()
                && Picture::ALL
                    .iter()
                    .all(|p| self.around.rights.of(*p).mode != Mode::Off),
            name: &config.name,
            addresses: &config.addresses(),
            folder: &config.card.folder,
            root: &config.root(),
            app: &config.app,
            around: &self.around.may.clone(),
            peer: client.peer,
        };
        let mut answer = Answer::new(request, &site, &card);
        if let Some(note) = answer.note.take() {
            self.tell(Event::Log(note));
        }
        Does::Take(answer)
    }

    fn log_wrong(&self, entry: &Entry, client: &Client) {
        if let Entry::Wrong { is_told: true } = entry {
            self.tell(Event::Log(format!("a wrong login from {}", client.peer)));
        }
    }

    /// For Settings and Logs.
    fn ask_home(&mut self, now: &Asks, body: &[u8], client: &Client) -> Does {
        let request = &now.request;
        if !home::is_token(&self.token, &request.token) {
            return Does::Take(answer::refused("Page expired. Reload"));
        }
        let Some(sent) = home::parts(body) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
        let asks = sent.asks;
        // a photo has its own way in, with its own rules; who is a guest is said to Home below, by nobody else
        if asks.starts_with(home::PHOTO) || asks.starts_with(home::GUEST) {
            return Does::Take(answer::bad(&Parsed::Bad));
        }
        if asks.starts_with(remote::KEYS) {
            return self.keys(asks, client);
        }
        // with the recordings comes whether they can be had now
        let may = if asks == b"clips" {
            match self.card_for(now) {
                Some(may) => may,
                None => return Does::Look(now.clone()),
            }
        } else {
            self.around.may.clone()
        };
        let who = match self.who_asks(sent.password, client) {
            Ok(home::Who::Proven) if sent.is_kept => home::Who::Kept,
            Ok(who) => who,
            Err(why) => return Does::Take(answer::refused(&why)),
        };
        if let Some(does) = self.streams(asks, client, who) {
            return does;
        }
        // Home knows what is not for a guest of a trusted network, and draws his page
        let of_guest = [home::GUEST, asks].concat();
        let asks = if client.sees_all() { asks } else { &of_guest };
        match home::Question::ask(&self.config.root(), &may, who, asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
        }
    }

    /// The right password counts as a login for the one change that it came with. Only here is it looked at, and what a page says of itself
    /// counts for nothing. `Err`: it was a wrong one, or came too soon after one.
    fn who_asks(&mut self, password: &[u8], client: &Client) -> Result<home::Who, String> {
        if password.is_empty() {
            return Ok(client.who());
        }
        match self.door.again(password, client.peer, Instant::now()) {
            Entry::In => Ok(home::Who::Proven),
            Entry::Wait(seconds) => Err(format!("Too many attempts. Wait {seconds} s")),
            entry => {
                if entry == (Entry::Wrong { is_told: true }) {
                    self.tell(Event::Log(format!("a wrong password from {}", client.peer)));
                }
                Err("Wrong password".into())
            }
        }
    }

    /// Before the most of it is there: only our page, only who has logged in, is on the cable or gives the password with it, and one at a
    /// time. Nothing else closes it to them, whatever flies. Home has the other rules.
    fn begin_photo(&mut self, request: &Request, client: &Client) -> Does {
        let refused = |why: &str| Does::Take(answer::refused(why));
        if !home::is_token(&self.token, &request.token) {
            return refused("Page expired. Reload");
        }
        let who = match self.who_asks(&request.password, client) {
            Ok(home::Who::Guest) => return refused(streams::LOG_IN),
            Ok(who) => who,
            Err(why) => return refused(&why),
        };
        // this one is not among them now
        let fills = |c: &Client| matches!(c.does, Does::Fill(_));
        if self.clients.iter().flatten().any(fills) {
            return refused("Other upload active");
        }
        let mut got = request.body.clone().unwrap_or_default();
        got.reserve_exact(request.left);
        self.goes_on(
            Photo {
                who,
                got,
                left: request.left,
            },
            client,
        )
    }

    /// The rest of a photo. Its time goes on, too: all of it has to come within it.
    fn fill(&mut self, client: &mut Client) -> io::Result<()> {
        let Does::Fill(photo) = &mut client.does else {
            return Ok(());
        };
        let mut bytes = [0; PHOTO_PIECE];
        let most = bytes.len().min(photo.left);
        let Some(n) = later(client.stream.read(&mut bytes[..most]))? else {
            return Ok(());
        };
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        photo.got.extend_from_slice(&bytes[..n]);
        photo.left -= n;
        let photo = Photo {
            got: std::mem::take(&mut photo.got),
            ..*photo
        };
        client.does = self.goes_on(photo, client);
        if matches!(client.does, Does::Fill(_)) {
            return Ok(());
        }
        client.last = Instant::now();
        match client.does {
            Does::Take(_) => client.give(&mut self.pace),
            _ => Ok(()),
        }
    }

    /// After each piece: Home gets all of it at once.
    fn goes_on(&self, photo: Photo, client: &Client) -> Does {
        if photo.left > 0 {
            return Does::Fill(photo);
        }
        let guest = if client.sees_all() { b"" } else { home::GUEST };
        let asks = [guest, home::PHOTO, &photo.got].concat();
        match home::Question::ask(&self.config.root(), &self.around.may, photo.who, &asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
        }
    }

    /// The goggles' buttons, only for who has logged in or is on the cable. A guest of a trusted network only
    /// looks. Home knows what each press would do.
    fn keys(&mut self, asks: &[u8], client: &Client) -> Does {
        if !client.is_known() {
            return Does::Take(answer::refused(remote::NEEDED));
        }
        let Some(word) = remote::Word::parse(asks) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
        let place = (client.peer, client.over_cable);
        if self.turn.take(&word, place, Instant::now()) {
            self.tell(Event::Log(format!(
                "remote control: {}, {}",
                client.peer,
                remote::button(asks)
            )));
        }
        if let Some(show) = &self.show {
            show.pressed();
        }
        match home::Question::keys(&self.config.root(), &self.around.may, client.who(), asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
        }
    }

    /// The login of who was there has ended: what it holds is let go at once, not only when Home hears nothing more of it.
    pub(super) fn let_go(&mut self, is_its: impl Fn(IpAddr, bool) -> bool) {
        let Some(words) = self.turn.let_go(is_its) else {
            return;
        };
        let nobody = May::Not("Login ended".into());
        let root = self.config.root();
        match home::Question::ask(&root, &nobody, home::Who::Guest, &words) {
            Ok(question) => self.last_word = Some(question),
            // Home is closed, and holds nothing
            Err(e) => self.tell(Event::Log(format!("no button to let go: {e}"))),
        }
    }

    /// The screen, or why not. `plays`: this browser can play the video. `wants`: this one, else the best there is.
    fn live(
        &mut self,
        request: &Request,
        client: &Client,
        plays: bool,
        wants: Option<Picture>,
    ) -> Does {
        // it costs work, so another site's page cannot begin it
        if !request.is_ours {
            return Does::Take(answer::closed(request.head, &Entry::Foreign, RECORDINGS));
        }
        let video = self.pick(client.comes, wants).filter(|_| plays);
        let may_small = self.may_small(client.comes, wants);
        if video.is_none() && !may_small {
            let why = match &self.around.may {
                May::Not(why) if wants.is_none() => why.clone(),
                _ => self.why_no_video(client.comes, wants),
            };
            return Does::Take(answer::busy(request.head, &client.comes.told(&why)));
        }
        if self.was_ended(client, false, video.unwrap_or(Picture::View)) {
            return Does::Take(answer::busy(request.head, ENDED));
        }
        let has_video = video.is_some() && !self.is_without_video();
        if !has_video && self.small() >= WATCHERS {
            let why = format!("Viewer limit reached ({WATCHERS}).");
            return Does::Take(answer::busy(request.head, &why));
        }
        if let Some(why) = self.is_full(client, request.head, video) {
            return Does::Take(answer::busy(request.head, &why));
        }
        if request.head {
            return Does::Take(answer::live_head());
        }
        self.make_room();
        if let Some(picture) = video {
            self.film_for(picture);
        }
        // until the video comes it gets pictures
        let film = video.and_then(|p| self.films[p as usize].as_ref());
        let (has_film, waits) = (film.is_some_and(Film::runs), film.is_some());
        if !has_film && !(may_small && self.has_show()) && !waits {
            let why = video.map_or("Not available", |p| self.film_why(p));
            return Does::Take(answer::busy(request.head, &client.comes.told(why)));
        }
        self.is_live(client);
        let mut viewer = Viewer::new(answer::live_head().bytes, plays);
        viewer.sees_all = client.sees_all();
        (viewer.wants, viewer.may_small) = (wants, may_small);
        viewer.sees(video);
        Does::Watch(viewer)
    }

    /// Without it there is only more on its way.
    fn is_live(&self, client: &Client) {
        if let Err(e) = set_socket_send_buffer_size(&client.stream, LIVE_BUFFER) {
            self.tell(Event::Log(format!("the screen may come late: {e}")));
        }
    }

    /// Beside a receiver, and with a drone about, the small pictures come seldom.
    fn is_slowly(&self) -> bool {
        matches!(self.around.may, May::Slowly | May::Not(_))
    }

    /// Its own drone may be armed. Without one the display says when something was drawn.
    fn is_beside(&self) -> bool {
        self.around.may == May::Slowly
            || self.is_slowly() && Feed::find(&self.config.root()).is_some()
    }

    fn has_show(&mut self) -> bool {
        if self.show.is_none() {
            let (slowly, beside) = (self.is_slowly(), self.is_beside());
            let started = self
                .bell
                .try_clone()
                .and_then(|bell| Show::start(self.config.root(), slowly, beside, bell));
            match started {
                Ok(show) => self.show = Some(show),
                Err(e) => self.tell(Event::Log(format!("the screen cannot be shown: {e}"))),
            }
        }
        self.show.is_some()
    }

    /// The sharing service says whether there is one now: beside a receiver only what was tried beside it.
    fn film_for(&mut self, picture: Picture) {
        let at = picture as usize;
        if let Some(why) = self.films[at].as_ref().and_then(Film::trouble) {
            self.no_film(picture, why);
        }
        if !self.around.rights.of(picture).is_there() {
            self.films[at] = None;
        } else if self.films[at].is_none() && Instant::now() >= self.next_film[at] {
            let bell = self.bell.try_clone();
            let media = Arc::new(self.config.share.view(Who::Page, picture));
            match bell.and_then(|bell| Film::start(media, bell, self.begun)) {
                Ok(film) => self.films[at] = Some(film),
                Err(e) => self.no_film(picture, e.to_string()),
            }
        }
    }

    pub(super) fn film_why(&self, picture: Picture) -> &str {
        match &self.no_film_why[picture as usize][..] {
            "" => "Not available",
            why => why,
        }
    }

    fn no_film(&mut self, picture: Picture, why: String) {
        self.films[picture as usize] = None;
        self.next_film[picture as usize] = Instant::now() + FILM_AGAIN;
        self.no_film_why[picture as usize].clone_from(&why);
        self.log_no_film(why);
    }

    pub(super) fn log_no_film(&mut self, why: String) {
        if why != self.film_said {
            self.tell(Event::Log(format!("no video of the screen: {why}")));
            self.film_said = why;
        }
    }

    /// Video for those that play it, as long as it comes, and pictures for the others: they are made only when needed.
    fn choose(&mut self) {
        let runs = [0, 1].map(|at| self.films[at].as_ref().is_some_and(Film::runs));
        let (mut needs_small, mut needs_over, mut is_silent) = (false, false, false);
        for client in self.clients.iter_mut().flatten() {
            if let Does::Watch(viewer) = &mut client.does {
                let gets = viewer.takes(viewer.video.is_some_and(|p| runs[p as usize]));
                needs_small |= !gets && viewer.may_small;
                needs_over |= viewer.has_over();
                is_silent |= !gets && viewer.plays;
            }
        }
        if !is_silent {
            self.silent = None;
        } else {
            self.silent.get_or_insert_with(Instant::now);
        }
        if !needs_small && !needs_over {
            self.show = None;
        } else if self.show.is_none() {
            self.has_show();
        }
        if let Some(show) = &self.show {
            show.under(needs_small);
        }
    }

    /// It did not come for a while, and not only for a moment.
    fn is_without_video(&self) -> bool {
        let longest = self.config.look * PATIENT;
        self.silent.is_some_and(|since| since.elapsed() >= longest)
    }

    fn watchers(&self) -> usize {
        let watches = |c: &&Client| matches!(c.does, Does::Watch(_));
        self.clients.iter().flatten().filter(watches).count()
    }

    /// Of them, those with small pictures.
    fn small(&self) -> usize {
        let all = self.clients.iter().flatten();
        all.filter(|c| c.has_small()).count()
    }

    /// The last one is gone: nothing is made any more.
    fn count(&mut self) {
        let now = self.watchers();
        if now == 0 {
            (self.show, self.films) = (None, [None, None]);
        }
        let now = now + self.visitors();
        if now != self.watched {
            self.watched = now;
            self.next_look = Instant::now();
            self.tell(Event::Watched(now));
        }
    }

    fn look_at_watchers(&mut self) {
        self.checks.uses.store(self.uses(), Ordering::Relaxed);
        if self.watchers() == 0 {
            return;
        }
        self.mind_rights();
        self.mind_rate();
        if let Some(show) = &self.show {
            show.slowly(self.is_slowly());
            show.beside(self.is_beside());
        }
        for picture in Picture::ALL {
            let sees = |c: &Client| matches!(&c.does, Does::Watch(v) if v.video == Some(picture));
            if self.clients.iter().flatten().any(sees) {
                self.film_for(picture);
            } else {
                self.films[picture as usize] = None;
            }
        }
        // its video has ended and there is nothing else for it: its page asks again, and gets the reason
        for client in &mut self.clients {
            let films = &self.films;
            client.take_if(|c| match &c.does {
                Does::Watch(v) if !v.is_player() && !v.may_small => {
                    v.video.is_none_or(|p| films[p as usize].is_none())
                }
                _ => false,
            });
        }
        // the video has ended for all of them, and each small picture is one more copy over the Wi-Fi
        let mut many = if self.is_without_video() {
            self.small().saturating_sub(WATCHERS)
        } else {
            0
        };
        for client in self.clients.iter_mut().rev() {
            many -= usize::from(many > 0 && client.take_if(|c| c.has_small()).is_some());
        }
        for client in &mut self.clients {
            if let Some(Does::Watch(viewer)) = client.as_mut().map(|c| &mut c.does) {
                viewer.beat();
            }
        }
    }

    /// Whether it has to pause: that stops the downloads.
    fn mind_card(&mut self) {
        self.pace.slowly(self.around.may == May::Slowly);
        let loads = |c: &Client| matches!(&c.does, Does::Take(answer) if answer.is_download());
        let loads = self.clients.iter().flatten().any(loads);
        self.checks
            .card
            .every(self.config.look * if loads { 1 } else { AT_REST });
        let may = if loads {
            self.checks.card.now()
        } else {
            self.checks.card.latest()
        };
        let may = match may.unwrap_or(May::Not("Starting".into())) {
            May::Yes => self.around.may.clone(),
            card => card,
        };
        let why = match may {
            May::Not(why) => Some(why),
            // what is still open would keep the card from its computer
            May::NoCard => {
                self.stop_downloads("no card", Answer::is_from_card);
                None
            }
            May::Yes | May::Slowly => None,
        };
        if why != self.paused {
            let is_new = self.paused.is_none();
            self.paused.clone_from(&why);
            self.tell(Event::Paused(why.clone()));
            if let Some(why) = why.filter(|_| is_new) {
                self.stop_downloads(&why, Answer::is_download);
            }
        }
    }

    /// Whether the card may be read for this request. `None`: it is still looked.
    fn card_for(&mut self, asks: &Asks) -> Option<May> {
        let may = self.checks.card.since(asks.since);
        if may.is_none() {
            self.checks.card.ask();
        } else {
            self.mind_card();
        }
        // the card's own reason goes first
        may.map(|card| match card {
            May::Yes => self.around.may.clone(),
            card => card,
        })
    }

    /// `which`: of the answers.
    fn stop_downloads(&mut self, why: &str, which: impl Fn(&Answer) -> bool) {
        let mut stopped = 0;
        for client in &mut self.clients {
            let gone = client.take_if(|c| matches!(&c.does, Does::Take(answer) if which(answer)));
            stopped += usize::from(gone.is_some());
        }
        if stopped > 0 {
            self.tell(Event::Log(format!("downloads stopped: {stopped}. {why}")));
        }
    }
}

#[derive(Default)]
struct Ready {
    end: bool,
    new: bool,
    cable: bool,
    picture: bool,
    clients: [bool; ALL_PLACES],
}

impl Client {
    /// It has the login, or the cable: more than a guest of a trusted network.
    fn who(&self) -> home::Who {
        if self.is_known() {
            home::Who::Known
        } else {
            home::Who::Guest
        }
    }

    fn is_known(&self) -> bool {
        self.comes == Comes::Login || self.over_cable
    }

    /// It gets small pictures now.
    fn has_small(&self) -> bool {
        matches!(&self.does, Does::Watch(viewer) if viewer.is_small())
    }

    /// Sends what it takes, one piece of a download at most.
    fn give(&mut self, pace: &mut Pace) -> io::Result<()> {
        let Does::Take(answer) = &mut self.does else {
            return Ok(());
        };
        while answer.sent < answer.bytes.len() {
            let Some(n) = later(self.stream.write(&answer.bytes[answer.sent..]))? else {
                return Ok(());
            };
            answer.sent += n;
            if answer.is_download() {
                pace.sent(n);
            }
            self.last = Instant::now();
        }
        if !answer.next_piece()? {
            self.does = Does::Leave;
            self.stream.shutdown(Shutdown::Write)?;
        }
        Ok(())
    }

    /// Sends what it takes of the picture, and then of the next one.
    fn show(
        &mut self,
        show: Option<&Show>,
        film: Option<&Film>,
        page: Option<&str>,
    ) -> io::Result<()> {
        let is_in = self.comes.is_in();
        let (Does::Watch(viewer) | Does::Visit(viewer)) = &mut self.does else {
            return Err(ErrorKind::NotConnected.into());
        };
        // it has nothing more to say
        let said = later(self.stream.read(&mut [0; 256]))?;
        // who is not in and goes on talking would only keep us busy
        if said == Some(0) || !is_in && said.is_some() {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        for _ in 0..2 {
            while !viewer.rest().is_empty() {
                let Some(n) = later(self.stream.write(viewer.rest()))? else {
                    return Ok(());
                };
                viewer.took(n);
                self.last = Instant::now();
            }
            viewer.fill(show, film, page);
        }
        Ok(())
    }

    /// Whether it gets the pictures while a password or the user name is on the goggles' screen. By a link nobody is known: it can be
    /// passed on. A guest of a trusted network does not know them either. Who has the cable may do everything already.
    fn sees_all(&self) -> bool {
        self.comes == Comes::Login || self.over_cable
    }

    /// Home's answer, once it is whole.
    fn hear(&mut self) -> io::Result<()> {
        let Does::Wait(question) = &mut self.does else {
            return Ok(());
        };
        let Some(said) = question.hear()? else {
            return Ok(());
        };
        self.last = Instant::now();
        self.does = Does::Take(answer::said(said));
        // it is sent as soon as the browser takes it
        Ok(())
    }

    fn see_off(&mut self) -> io::Result<()> {
        match later(self.stream.read(&mut [0; 1024]))? {
            Some(0) => Err(ErrorKind::UnexpectedEof.into()),
            _ => Ok(()),
        }
    }
}

/// Nothing small waits until more is there: the end of a picture would come late by the time the other side takes to say that it has the
/// rest (Nagle's algorithm).
pub fn at_once(stream: &TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)
}

/// `None`: not now.
fn later(done: io::Result<usize>) -> io::Result<Option<usize>> {
    match done {
        Ok(n) => Ok(Some(n)),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(None),
        Err(e) => Err(e),
    }
}
