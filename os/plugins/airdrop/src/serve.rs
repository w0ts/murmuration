//! The server: a few browsers at once, on one address and over the USB cable, in a thread of its own.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::fd::OwnedFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::net::sockopt::set_socket_send_buffer_size;
use tg_nearby::announce::{Announcer, Told};
use tg_nearby::{mdns, subnet::Subnet};
use tg_plugin::{login::Login, name, Trusted};
use tg_sys::mdc::Media;

use crate::answer::{self, Answer, Site};
use crate::cable;
use crate::delay::{self, Delay};
use crate::door::{Door, Entry};
use crate::film::Film;
use crate::home;
use crate::http::{self, Parsed, Request};
use crate::may::{May, Sources};
use crate::pace::Pace;
use crate::page::{FILM, LIVE, LOGIN, RECORDINGS};
use crate::remote::{self, Turn};
use crate::shown::Shown;
use crate::trust;
use crate::watch::{Show, Viewer};

#[path = "place.rs"]
mod place;
#[path = "visit.rs"]
mod visit;
#[cfg(test)]
pub use visit::VISITORS;

/// Browsers at once over the network. One more takes the place of somebody who is not in: see [`place`].
pub const PLACES: usize = 8;
/// More of them for the USB cable, which nobody in the network can take. A browser opens so many at once.
pub const CABLE_PLACES: usize = 6;
const ALL_PLACES: usize = PLACES + CABLE_PLACES;
/// Of them, so many can watch the screen: the others still get their recordings.
pub const WATCHERS: usize = 3;
pub const REQUEST_MAX: usize = 4096;
/// So little of the live picture waits on its way: what waits is old when it arrives.
const LIVE_BUFFER: usize = 64 * 1024;
/// While no browser is there it looks so many times less often: it goes through the open files of all programs.
const AT_REST: u32 = 10;
/// After DJI's video service refused or ended. After a page was loaded again, the video before may not be given back yet.
const FILM_AGAIN: Duration = Duration::from_secs(1);
/// Home makes this file, below `/` of the goggles, before it shows a password or the user name (`rust/app/src/secret.rs`).
const SECRET: &str = "data/tinkerglass/run/home/secret";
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
    /// Where the video of the screen comes from.
    pub media: Arc<dyn Media>,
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
enum News {
    Names(Vec<String>),
    Trusted(Option<Trusted>),
}

/// It serves until this is dropped.
pub struct Server {
    pub events: Receiver<Event>,
    pub address: SocketAddr,
    /// Closed to end it.
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
    announcer: Option<Announcer>,
    news: Sender<News>,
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
        let serving = Serving {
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
            film: None,
            shown: Shown::new(root),
            delay: Delay::default(),
            next_film: Instant::now(),
            film_said: String::new(),
            next_look: Instant::now(),
            is_silent: false,
            is_secret: false,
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
        })
    }

    /// The goggles have others now. Browsers stay.
    pub fn named(&self, names: &[String]) {
        // when it has ended by itself, it was said
        let _ = self.news.send(News::Names(names.into()));
    }

    /// Whether anybody may come in without a login. Who did so before, and may not now, is sent away.
    pub fn trusts(&self, trusted: Option<Trusted>) {
        // when it has ended by itself, it was said
        let _ = self.news.send(News::Trusted(trusted));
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
    /// It was let in without a login: it never sees one.
    is_free: bool,
    /// With the login, over the cable or in a trusted network. Nobody is until the request was looked at.
    is_in: bool,
    request: Vec<u8>,
    does: Does,
}

enum Does {
    Ask,
    Take(Answer),
    Watch(Viewer),
    /// Without a login: only what [`Serving::guests`] makes.
    Visit(Viewer),
    /// Home is asked, and answers soon.
    Wait(home::Question),
    /// It has its answer: closing before it does could cost it the end of the answer (RFC 9112, 9.6).
    Leave,
}

struct Serving {
    config: Config,
    /// In our pages, and nowhere else.
    token: String,
    door: Door,
    heard: Receiver<News>,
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
    /// Only while somebody watches who can play it, and no receiver runs.
    film: Option<Film>,
    /// For the video.
    shown: Shown,
    delay: Delay,
    next_film: Instant,
    /// Why there was no video, for the log once.
    film_said: String,
    next_look: Instant,
    /// The Wi-Fi's program gave no answer at the last look.
    is_silent: bool,
    /// See [`SECRET`].
    is_secret: bool,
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
            let now = Instant::now();
            if now >= self.next_look {
                let rests = self.clients.iter().all(Option::is_none);
                self.next_look = now + self.config.look * if rests { AT_REST } else { 1 };
                self.hear_news();
                self.mind_trust();
                self.is_hidden(false);
                self.look();
                self.look_at_watchers();
                self.look_at_visitors();
            }
            for client in &mut self.clients {
                client.take_if(|c| {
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
            }
            self.choose();
            self.mind_visitors();
            for i in 0..ALL_PLACES {
                let watches = |c: &Client| matches!(c.does, Does::Watch(_) | Does::Visit(_));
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
        if matches!(client.does, Does::Watch(_)) && self.is_hidden(client.is_free) {
            // its page asks again, and gets the reason
            return;
        }
        let stays = match client.does {
            Does::Ask => self.listen_to(&mut client),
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
        if let Some(film) = &self.film {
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
        client.show(self.show.as_ref(), self.film.as_ref(), page.as_deref())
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
                is_free: false,
                is_in: false,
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
        client.does = match parsed {
            Parsed::Request(request) => self.answer(&request, client),
            bad => Does::Take(answer::bad(&bad)),
        };
        match client.does {
            Does::Watch(_) => self.picture_to(client),
            Does::Visit(_) => self.feed_to(client),
            Does::Wait(_) => Ok(()),
            _ => client.give(&mut self.pace),
        }
    }

    fn hear_news(&mut self) {
        while let Ok(news) = self.heard.try_recv() {
            match news {
                News::Names(names) => {
                    self.door.named(&names);
                    self.config.names = names;
                }
                News::Trusted(trusted) => self.config.trusted = trusted,
            }
        }
    }

    /// In another network, or without the user's trust, who is there without a login has to go, also in the middle of a download.
    fn mind_trust(&mut self) {
        let is_guest = |c: &Client| c.is_free && !c.over_cable;
        let has_guests = self.clients.iter().flatten().any(is_guest);
        // it may only have been busy
        let was_silent = std::mem::take(&mut self.is_silent);
        if !has_guests {
            return;
        }
        let now = trust::now(self.config.trusted.as_ref());
        self.is_silent = now.is_none();
        if now == Some(false) || self.is_silent && was_silent {
            for client in &mut self.clients {
                client.take_if(|c| is_guest(c));
            }
        }
    }

    /// Whether the screen shows now what only somebody with the login may see. After it nobody gets the pictures from before.
    fn is_hidden(&mut self, is_free: bool) -> bool {
        let is_secret = self.config.root().join(SECRET).exists();
        if std::mem::replace(&mut self.is_secret, is_secret) && !is_secret {
            (self.show, self.film) = (None, None);
        }
        is_free && is_secret
    }

    fn answer(&mut self, request: &Request, client: &mut Client) -> Does {
        self.hear_news();
        let now = Instant::now();
        let entry = if client.over_cable {
            self.door.ask_cable(request, client.peer, now)
        } else {
            let trusted = self.config.trusted.as_ref();
            let is_trusted = || trust::holds(trusted);
            self.door.ask(request, client.peer, is_trusted, now)
        };
        if let Entry::Wrong { is_told: true } = entry {
            self.tell(Event::Log(format!("a wrong login from {}", client.peer)));
        }
        client.is_free = entry == Entry::Free;
        client.is_in = matches!(entry, Entry::In | Entry::Free);
        if !matches!(entry, Entry::In | Entry::Free) {
            // the login page has them, too
            let letters = matches!(entry, Entry::Ask).then(|| answer::letters(request));
            if let Some(letters) = letters.flatten() {
                return Does::Take(letters);
            }
            if entry == Entry::Ask && self.config.video {
                if let Some(does) = self.visit(request, client) {
                    return does;
                }
            }
            return Does::Take(answer::closed(request.head, &entry, self.way_in()));
        }
        if self.config.video && request.path == LOGIN.as_bytes() {
            return Does::Take(answer::inside(request.head));
        }
        let plays = request.path == FILM.as_bytes();
        if plays || request.path == LIVE.as_bytes() {
            return self.live(request, client, plays);
        }
        if let Some(body) = &request.body {
            return self.ask_home(request, body, client);
        }
        if let Some(letters) = answer::letters(request) {
            return Does::Take(letters);
        }
        let config = self.config.clone();
        let site = Site {
            token: &self.token.clone(),
            remote: config.remote,
            name: &config.name,
            addresses: &config.addresses(),
            folder: &config.card.folder,
            root: &config.root(),
            peer: client.peer,
        };
        let mut answer = Answer::new(request, &site, &mut || self.look());
        if let Some(note) = answer.note.take() {
            self.tell(Event::Log(note));
        }
        Does::Take(answer)
    }

    /// For Settings and Logs.
    fn ask_home(&mut self, request: &Request, body: &[u8], client: &Client) -> Does {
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
            self.look()
        } else {
            May::around(&self.config.card)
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
        let may = May::around(&self.config.card);
        match home::Question::keys(&self.config.root(), &may, asks) {
            Ok(question) => Does::Wait(question),
            Err(_) => Does::Take(answer::refused("Home closed on the goggles")),
        }
    }

    /// The screen, or why not. `plays`: this browser can play the video.
    fn live(&mut self, request: &Request, client: &Client, plays: bool) -> Does {
        // it costs work, so another site's page cannot begin it
        if !request.is_ours {
            return Does::Take(answer::closed(request.head, &Entry::Foreign, RECORDINGS));
        }
        let may = May::around(&self.config.card);
        if let May::Not(why) = may {
            return Does::Take(answer::busy(request.head, &why));
        }
        if self.is_hidden(client.is_free) {
            return Does::Take(answer::busy(request.head, HIDDEN));
        }
        if self.watchers() >= WATCHERS {
            let why = format!("Viewer limit reached ({WATCHERS}).");
            return Does::Take(answer::busy(request.head, &why));
        }
        if request.head {
            return Does::Take(answer::live_head());
        }
        self.make_room();
        if plays {
            self.film_for(&may);
        }
        // until the video comes it gets pictures
        let has_film = plays && self.film.as_ref().is_some_and(Film::runs);
        if !has_film && !self.has_show(&may) {
            return Does::Take(answer::busy(request.head, "Not available."));
        }
        self.is_live(client);
        Does::Watch(Viewer::new(answer::live_head().bytes, plays))
    }

    /// Without it there is only more on its way.
    fn is_live(&self, client: &Client) {
        if let Err(e) = set_socket_send_buffer_size(&client.stream, LIVE_BUFFER) {
            self.tell(Event::Log(format!("the screen may come late: {e}")));
        }
    }

    fn has_show(&mut self, may: &May) -> bool {
        if self.show.is_none() {
            let started = self
                .bell
                .try_clone()
                .and_then(|bell| Show::start(self.config.root(), *may == May::Slowly, bell));
            match started {
                Ok(show) => self.show = Some(show),
                Err(e) => self.tell(Event::Log(format!("the screen cannot be shown: {e}"))),
            }
        }
        self.show.is_some()
    }

    /// While a receiver runs there is none: the few pictures take less of the radio and the processor.
    fn film_for(&mut self, may: &May) {
        if let Some(why) = self.film.as_ref().and_then(Film::trouble) {
            self.no_film(why);
        }
        if *may != May::Yes {
            self.film = None;
        } else if self.film.is_none() && Instant::now() >= self.next_film {
            let bell = self.bell.try_clone();
            match bell.and_then(|bell| Film::start(self.config.media.clone(), bell)) {
                Ok(film) => self.film = Some(film),
                Err(e) => self.no_film(e.to_string()),
            }
        }
    }

    fn no_film(&mut self, why: String) {
        self.film = None;
        self.next_film = Instant::now() + FILM_AGAIN;
        if why != self.film_said {
            self.tell(Event::Log(format!("no video of the screen: {why}")));
            self.film_said = why;
        }
    }

    /// Video for those that play it, as long as it comes, and pictures for the others: they are made only when needed.
    fn choose(&mut self) {
        let runs = self.film.as_ref().is_some_and(Film::runs);
        let mut needs_show = false;
        for client in self.clients.iter_mut().flatten() {
            if let Does::Watch(viewer) = &mut client.does {
                needs_show |= !viewer.takes(runs);
            }
        }
        if !needs_show {
            self.show = None;
        } else if self.show.is_none() {
            let may = May::around(&self.config.card);
            self.has_show(&may);
        }
    }

    fn watchers(&self) -> usize {
        let watches = |c: &&Client| matches!(c.does, Does::Watch(_));
        self.clients.iter().flatten().filter(watches).count()
    }

    /// The last one is gone: nothing is made any more.
    fn count(&mut self) {
        let now = self.watchers();
        if now == 0 {
            (self.show, self.film) = (None, None);
        }
        let now = now + self.visitors();
        if now != self.watched {
            self.watched = now;
            self.tell(Event::Watched(now));
        }
    }

    fn look_at_watchers(&mut self) {
        let plays = |c: &Client| matches!(&c.does, Does::Watch(viewer) if viewer.plays);
        if self.watchers() == 0 {
            return;
        }
        let may = May::around(&self.config.card);
        if let Some(show) = &self.show {
            show.slowly(may == May::Slowly);
        }
        if self.clients.iter().flatten().any(plays) {
            self.film_for(&may);
        } else {
            self.film = None;
        }
        for client in &mut self.clients {
            if matches!(may, May::Not(_)) {
                // its page asks again, and gets the reason
                client.take_if(|c| matches!(c.does, Does::Watch(_)));
            } else if let Some(Does::Watch(viewer)) = client.as_mut().map(|c| &mut c.does) {
                viewer.beat();
            }
        }
    }

    /// Whoever finds out that it has to pause, the regular look or a request: it stops the downloads.
    fn look(&mut self) -> May {
        let may = May::look(&self.config.card);
        self.pace.slowly(may == May::Slowly);
        let why = match &may {
            May::Not(why) => Some(why.clone()),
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
        may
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
        let is_visitor = matches!(self.does, Does::Visit(_));
        let (Does::Watch(viewer) | Does::Visit(viewer)) = &mut self.does else {
            return Err(ErrorKind::NotConnected.into());
        };
        // it has nothing more to say
        let said = later(self.stream.read(&mut [0; 256]))?;
        // a visitor who goes on talking would only keep us busy
        if said == Some(0) || is_visitor && said.is_some() {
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
