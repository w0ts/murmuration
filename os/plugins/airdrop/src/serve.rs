//! The server: a few browsers at once, on one address and over the USB cable, in a thread of its own.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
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
use crate::door::{Door, Entry};
use crate::film::Film;
use crate::home;
use crate::http::{self, Parsed, Request};
use crate::may::{May, Sources};
use crate::pace::Pace;
use crate::page::{FEED, FILES, FILM, LINK, LINK_FEED, LIVE, LOGIN, PLAY, RECORDINGS};
use crate::remote::{self, Turn};
use crate::shown::Shown;
use crate::watch::{Show, Viewer};

#[path = "link.rs"]
mod link;
#[path = "place.rs"]
mod place;
#[path = "visit.rs"]
mod visit;
#[cfg(test)]
pub use link::VIEWERS;
use link::{Comes, PATIENT};
pub use plugin_share::MOST;
#[cfg(test)]
pub use visit::VISITORS;

/// Browsers at once over the network. One more takes the place of somebody who is not in: see [`place`].
pub const PLACES: usize = 16;
/// More of them for the USB cable, which nobody in the network can take. A browser opens so many at once.
pub const CABLE_PLACES: usize = 6;
const ALL_PLACES: usize = PLACES + CABLE_PLACES;
/// Of them, so many can watch the screen's small pictures, which are made for them. The video: `link.rs`.
pub const WATCHERS: usize = 3;
pub const REQUEST_MAX: usize = 4096;
/// So little of the live picture waits on its way: what waits is old when it arrives. Linux doubles it. Beside Analog's noise DJI's video
/// has 13.6 Mbit/s: then this is 75 ms, or two pictures.
const LIVE_BUFFER: usize = 64 * 1024;
/// While no browser is there it looks so many times less often, and at the card while nothing of it is loaded: that goes through the open
/// files of all programs.
const AT_REST: u32 = 10;
/// After DJI's video service refused or ended. After a page was loaded again, the video before may not be given back yet.
const FILM_AGAIN: Duration = Duration::from_secs(1);
const HIDDEN: &str = "Login data on screen. Hidden";

#[derive(Clone)]
pub struct Config {
    /// The goggles', for the pages and the lists of the network.
    pub name: String,
    /// These three: as in [`tg_plugin::Network`]. See also [`Server::named`].
    pub host: String,
    pub device: String,
    pub names: Vec<String>,
    pub address: Ipv4Addr,
    pub port: u16,
    /// The socket for browsers on the USB cable: `adb` connects them to it. `None`: not over the cable.
    pub cable: Option<PathBuf>,
    /// Where it is announced. `None`: nowhere.
    pub group: Option<SocketAddrV4>,
    /// The recordings, and what is asked before they are read.
    pub card: Sources,
    pub login: Login,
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
    /// The buttons may be pressed from the page "Screen".
    pub remote: bool,
    /// Who has no login gets a receiver's picture, and nothing else.
    pub video: bool,
    /// Bytes a second of the video for all together over the network, see [`MOST`].
    pub most: usize,
}

impl Config {
    /// What the user may type, for the pages.
    fn addresses(&self) -> Vec<String> {
        let mut all = name::addresses(&self.names, &self.device);
        all.push(self.address.to_string());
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
    /// It ended by itself.
    Broken(String),
}

/// What is another one now, while browsers are there.
struct Names(Vec<String>);

/// It serves until this is dropped.
pub struct Server {
    pub events: Receiver<Event>,
    pub address: SocketAddr,
    /// Closed to end it.
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
    announcer: Option<Announcer>,
    news: Sender<Names>,
    trusted: Arc<Mutex<Option<Trusted>>>,
}

impl Server {
    pub fn start(config: Config) -> io::Result<Self> {
        if config.address.is_unspecified() {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "not the address of one network",
            ));
        }
        let listener = TcpListener::bind((config.address, config.port))?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let (end, ended) = UnixStream::pair()?;
        let (bell, rung) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        rung.set_nonblocking(true)?;
        let (tell, events) = mpsc::channel();
        let (news, heard) = mpsc::channel();
        let near = Subnet::of(config.address, &config.root());
        let announcer = match config.group {
            Some(group) => Some(announce(&config, address.port(), group, near, &tell)?),
            None => None,
        };
        let cable = match config.cable.as_deref().map(cable::open).transpose() {
            Ok(cable) => cable,
            // the Wi-Fi works without it
            Err(e) => {
                let _ = tell.send(Event::Log(format!("not over USB: {e}")));
                None
            }
        };
        let mut door = Door::new(&config.login, config.address, address.port(), &config.host);
        door.named(&config.names);
        let root = config.root();
        let trusted = Arc::new(Mutex::new(config.trusted.clone()));
        let places = Places {
            card: config.card.clone(),
            root: root.clone(),
            share: config.share.clone(),
            port: address.port(),
            trusted: trusted.clone(),
        };
        let ring = Arc::new(bell.try_clone()?);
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
            near,
            config,
            listener,
            cable,
            ended,
            bell,
            rung,
            tell,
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
            pace: Pace::new(Instant::now()),
            turn: Turn::default(),
        };
        let thread = std::thread::Builder::new().spawn(move || serving.run())?;
        Ok(Server {
            events,
            address,
            end: Some(end),
            thread: Some(thread),
            announcer,
            news,
            trusted,
        })
    }

    /// The goggles have others now. Browsers stay.
    pub fn named(&self, names: &[String]) {
        // when it has ended by itself, it was said
        let _ = self.news.send(Names(names.into()));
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

fn announce(
    config: &Config,
    port: u16,
    group: SocketAddrV4,
    near: Subnet,
    tell: &Sender<Event>,
) -> io::Result<Announcer> {
    let service = mdns::Service {
        name: config.name.clone(),
        kind: "_http._tcp",
        host: config.device.clone(),
        address: config.address,
        port,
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
    Announcer::start(service, group, near, told, broken)
}

struct Client {
    stream: TcpStream,
    /// When it connected, or last took a part of its answer.
    last: Instant,
    peer: IpAddr,
    over_cable: bool,
    /// Nobody is known until the request was looked at.
    comes: Comes,
    request: Vec<u8>,
    does: Does,
}

enum Does {
    Ask,
    /// First it is looked whether it may be answered.
    Look(Asks),
    Take(Answer),
    Watch(Viewer),
    /// Without a login: only what [`Serving::guests`] makes.
    Visit(Viewer),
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
    heard: Receiver<Names>,
    near: Subnet,
    listener: TcpListener,
    cable: Option<UnixListener>,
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
    pace: Pace,
    /// Whose buttons count.
    turn: Turn,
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
                self.hear_news();
                self.mind_trust();
                self.mind_card();
                self.look_at_watchers();
                self.look_at_visitors();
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
            let ready = self.wait(early.map_or(longest, |e| e.min(longest)), early.is_some())?;
            if ready.end {
                return Ok(());
            }
            if ready.picture {
                while matches!(self.rung.read(&mut [0; 64]), Ok(1..)) {}
                self.hear_checks();
            }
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
            PollFd::new(&self.listener, listens(false)),
            PollFd::new(&self.rung, PollFlags::IN),
        ];
        let fixed = all.len() + usize::from(self.cable.is_some());
        all.extend(self.cable.iter().map(|c| PollFd::new(c, listens(true))));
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
                Does::Watch(_) | Does::Visit(_) | Does::Ask | Does::Leave | Does::Wait(_) => {
                    PollFlags::IN
                }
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
        (ready.end, ready.new, ready.picture) = (is(&all[0]), is(&all[1]), is(&all[2]));
        ready.cable = all[3..fixed].iter().any(is);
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
        let video = match &client.does {
            Does::Watch(viewer) => viewer.video,
            _ => None,
        };
        let film = video.and_then(|p| self.films[p as usize].as_ref());
        // Home's pages are not in the feed: nothing is clicked there
        let page = page.filter(|_| video != Some(Picture::Feed));
        client.show(self.show.as_ref(), film, page.as_deref())
    }

    /// Only for devices in our own network: not over the goggles' other ones, such as the USB cable's.
    fn greet(&mut self) {
        let Ok((stream, from)) = self.listener.accept() else {
            return;
        };
        if self.near.has(from.ip()) {
            self.seat(stream, from.ip(), false);
        }
    }

    /// The computer on the cable: who may use `adb` there may do everything already.
    fn greet_cable(&mut self) {
        let Some(Ok((stream, _))) = self.cable.as_ref().map(UnixListener::accept) else {
            return;
        };
        // both are only a file number, and nothing is asked of it that only TCP has
        let stream = TcpStream::from(OwnedFd::from(stream));
        self.seat(stream, Ipv4Addr::LOCALHOST.into(), true);
    }

    fn seat(&mut self, stream: TcpStream, peer: IpAddr, over_cable: bool) {
        let Some(place) = self.place(over_cable) else {
            return;
        };
        if stream.set_nonblocking(true).is_ok() {
            self.next_look = self.next_look.min(Instant::now() + self.config.look);
            self.clients[place] = Some(Client {
                stream,
                last: Instant::now(),
                peer,
                over_cable,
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
                let since = Instant::now();
                let entry = None;
                client.does = Does::Look(Asks {
                    request,
                    since,
                    entry,
                });
                self.checks.around.ask();
                Ok(())
            }
            bad => {
                client.does = Does::Take(answer::bad(&bad));
                client.give(&mut self.pace)
            }
        }
    }

    fn hear_news(&mut self) {
        while let Ok(Names(names)) = self.heard.try_recv() {
            self.door.named(&names);
            self.config.names = names;
        }
    }

    /// In another network, or without the user's trust, who is there without a login has to go, also in the middle of a download.
    fn mind_trust(&mut self) {
        // one silent answer does not count
        if self.around.trust == Some(false) {
            let is_guest = |c: &mut Client| c.comes == Comes::Trust && !c.over_cable;
            for client in &mut self.clients {
                client.take_if(is_guest);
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
            Does::Wait(_) | Does::Look(_) => Ok(()),
            _ => client.give(&mut self.pace),
        }
    }

    /// Whether the screen shows now what only somebody with the login may see.
    fn is_hidden(&self, client: &Client) -> bool {
        self.around.is_secret && client.comes != Comes::Login
    }

    fn answer(&mut self, asks: &Asks, client: &mut Client) -> Does {
        let request = &asks.request;
        self.hear_news();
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
            self.door.ask_cable(request, client.peer, now)
        } else {
            self.door.ask(request, client.peer, is_trusted, now)
        };
        if let Entry::Wrong { is_told: true } = entry {
            self.tell(Event::Log(format!("a wrong login from {}", client.peer)));
        }
        let asks = &Asks {
            entry: Some(entry.clone()),
            ..asks.clone()
        };
        client.comes = match entry {
            Entry::In => Comes::Login,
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
            return Does::Take(answer::closed(request.head, &entry, self.way_in()));
        }
        if request.path == LOGIN.as_bytes() && self.has_visitors_page() {
            return Does::Take(answer::inside(request.head));
        }
        if let Some(picture) = Self::file(request) {
            return self.play(request, client, picture);
        }
        let of = [(LINK, Picture::View), (LINK_FEED, Picture::Feed)];
        let of = of.iter().find(|(path, _)| request.path == path.as_bytes());
        if let Some((_, picture)) = of.filter(|_| request.is_ours) {
            // a guest of the network would keep it when it goes
            let may = client.comes == Comes::Login || client.over_cable;
            let link = Some(self.around.rights.of(*picture).address.clone())
                .filter(|a| may && !a.is_empty());
            return Does::Take(answer::link(request.head, link));
        }
        if request.path == LIVE.as_bytes() {
            return self.live(request, client, false, None);
        }
        for (path, wants) in [(FILM, None), (FEED, Some(Picture::Feed))] {
            if request.path == path.as_bytes() {
                return self.live(request, client, true, wants);
            }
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
            remote: config.remote,
            feed: Picture::ALL
                .iter()
                .all(|p| self.around.rights.of(*p).mode != Mode::Off),
            name: &config.name,
            addresses: &config.addresses(),
            folder: &config.card.folder,
            root: &config.root(),
            peer: client.peer,
        };
        let mut answer = Answer::new(request, &site, &card);
        if let Some(note) = answer.note.take() {
            self.tell(Event::Log(note));
        }
        Does::Take(answer)
    }

    /// For Settings and Logs.
    fn ask_home(&mut self, now: &Asks, body: &[u8], client: &Client) -> Does {
        let request = &now.request;
        if !home::is_token(&self.token, &request.token) {
            return Does::Take(answer::refused("Page expired. Reload"));
        }
        let Some((password, asks)) = home::parts(body) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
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
        let sure = !password.is_empty();
        if sure {
            match self.door.again(password, client.peer, Instant::now()) {
                Entry::In => {}
                Entry::Wait(seconds) => {
                    let why = format!("Too many attempts. Wait {seconds} s");
                    return Does::Take(answer::refused(&why));
                }
                entry => {
                    if entry == (Entry::Wrong { is_told: true }) {
                        self.tell(Event::Log(format!("a wrong password from {}", client.peer)));
                    }
                    return Does::Take(answer::refused("Wrong password"));
                }
            }
        }
        match home::Question::ask(&self.config.root(), &may, sure, asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
        }
    }

    /// The goggles' buttons. Home asks once more, and knows what each press would do.
    fn keys(&mut self, asks: &[u8], client: &Client) -> Does {
        if !self.config.remote {
            return Does::Take(answer::refused("Remote control off"));
        }
        let Some(word) = remote::Word::parse(asks) else {
            return Does::Take(answer::bad(&Parsed::Bad));
        };
        match self.turn.take(&word, client.peer, Instant::now()) {
            remote::Took::New => {
                self.tell(Event::Log(format!("remote control: {}", client.peer)));
            }
            remote::Took::Own => {}
            remote::Took::Others => {
                return Does::Take(answer::refused("Remote control in use"));
            }
        }
        match home::Question::keys(&self.config.root(), &self.around.may, asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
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
            return Does::Take(answer::busy(request.head, &why));
        }
        // the feed has nothing of Home in it
        if self.is_hidden(client) && video != Some(Picture::Feed) {
            return Does::Take(answer::busy(request.head, HIDDEN));
        }
        let has_video = video.is_some() && !self.is_without_video();
        if !has_video && self.small() >= WATCHERS && !self.has_small_place(client, request.head) {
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
        let may_small = may_small && !self.is_hidden(client);
        if !has_film && !(may_small && self.has_show()) && !waits {
            let why = video.map_or("Not available", |p| self.film_why(p));
            return Does::Take(answer::busy(request.head, why));
        }
        self.is_live(client);
        let mut viewer = Viewer::new(answer::live_head().bytes, plays);
        viewer.is_known = client.comes == Comes::Login;
        (viewer.wants, viewer.may_small) = (wants, may_small);
        viewer.sees(video);
        Does::Watch(viewer)
    }

    /// Who is in takes the place of somebody who is not. `only_asks`: that one stays for now.
    fn has_small_place(&mut self, client: &Client, only_asks: bool) -> bool {
        let goes = |c: &Client| c.has_small() && !c.comes.is_in();
        let is_it = |c: &&mut Option<Client>| c.as_ref().is_some_and(goes);
        let last = self.clients.iter_mut().rfind(is_it);
        match last.filter(|_| client.comes.is_in()) {
            Some(_) if only_asks => true,
            last => last.and_then(Option::take).is_some(),
        }
    }

    /// Without it there is only more on its way.
    fn is_live(&self, client: &Client) {
        if let Err(e) = set_socket_send_buffer_size(&client.stream, LIVE_BUFFER) {
            self.tell(Event::Log(format!("the screen may come late: {e}")));
        }
    }

    fn has_show(&mut self) -> bool {
        if self.show.is_none() {
            let slowly = self.around.may == May::Slowly;
            let started = self
                .bell
                .try_clone()
                .and_then(|bell| Show::start(self.config.root(), slowly, bell));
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
        if why != self.film_said {
            self.tell(Event::Log(format!("no video of the screen: {why}")));
            self.film_said = why;
        }
    }

    /// Video for those that play it, as long as it comes, and pictures for the others: they are made only when needed.
    fn choose(&mut self) {
        let runs = [0, 1].map(|at| self.films[at].as_ref().is_some_and(Film::runs));
        let (mut needs_show, mut is_silent) = (false, false);
        for client in self.clients.iter_mut().flatten() {
            if let Does::Watch(viewer) = &mut client.does {
                let gets = viewer.takes(viewer.video.is_some_and(|p| runs[p as usize]));
                needs_show |= !gets && viewer.may_small;
                is_silent |= !gets && viewer.plays;
            }
        }
        if !is_silent {
            self.silent = None;
        } else {
            self.silent.get_or_insert_with(Instant::now);
        }
        if !needs_show {
            self.show = None;
        } else if self.show.is_none() {
            self.has_show();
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
            show.slowly(self.around.may == May::Slowly);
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
        // who is not in goes first
        for is_in in [false, true] {
            for client in self.clients.iter_mut().rev() {
                let goes = |c: &mut Client| c.has_small() && c.comes.is_in() == is_in;
                many -= usize::from(many > 0 && client.take_if(goes).is_some());
            }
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
                self.stop_downloads("no card");
                None
            }
            May::Yes | May::Slowly => None,
        };
        if why != self.paused {
            let is_new = self.paused.is_none();
            self.paused.clone_from(&why);
            self.tell(Event::Paused(why.clone()));
            if let Some(why) = why.filter(|_| is_new) {
                self.stop_downloads(&why);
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

    fn stop_downloads(&mut self, why: &str) {
        let mut stopped = 0;
        for client in &mut self.clients {
            let gone = client
                .take_if(|c| matches!(&c.does, Does::Take(answer) if answer.download.is_some()));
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
            if viewer.is_out {
                // its page asks again, and gets the reason
                return Err(ErrorKind::NotConnected.into());
            }
        }
        Ok(())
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

/// `None`: not now.
fn later(done: io::Result<usize>) -> io::Result<Option<usize>> {
    match done {
        Ok(n) => Ok(Some(n)),
        Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => Ok(None),
        Err(e) => Err(e),
    }
}
