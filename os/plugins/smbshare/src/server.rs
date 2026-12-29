//! The server: a few clients at once, on one address, in a thread of its own that steps back for all others.

use std::fs;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use plugin_airdrop::may::{May, Sources};
use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::net::sockopt;
use tg_nearby::announce::{Announcer, Told};
use tg_nearby::{mdns, subnet::Subnet};

use crate::changes::{self, Changes};
use crate::conn::{self, Conn, Failed, Share};
use crate::files::Files;
use crate::ntlm::Users;
use crate::rest::{Glance, Looked};

/// Clients at once. A Mac or a PC takes one or two.
const PLACES: usize = 6;
/// From one device, before the login: the others find a place too.
const STRANGERS_MAX: usize = 3;
/// After the system had no room for a new one.
const FULL_FOR: Duration = Duration::from_secs(1);
/// One that has not logged in by then has to go, however often it says something.
const STRANGER_MAX: Duration = Duration::from_secs(15);
/// One that takes nothing, or sends half a message, for this long.
const STUCK_MAX: Duration = Duration::from_secs(30);
/// One that says nothing for this long gives its place to a new one. It comes back by itself.
const QUIET_MAX: Duration = Duration::from_secs(60);
const PIECE: usize = 16 * 1024;
/// How much the system keeps on its way to a client.
const ON_THE_WAY: usize = 256 * 1024;
/// While a receiver runs, for all clients together: its picture goes first.
const SLOW_BYTES_PER_S: u32 = 4 * 1024 * 1024;
/// Behind everything else that wants to run. The card's queue goes by this, too.
const NICE: i32 = 15;

#[derive(Clone)]
pub struct Config {
    /// The goggles', for the lists.
    pub name: String,
    /// For `<host>.local`, and the server's name in a Windows network: 15 characters at most.
    pub host: String,
    pub address: Ipv4Addr,
    pub port: u16,
    /// The recordings, and what is asked before they are read.
    pub card: Sources,
    pub users: Users,
    /// Whether the clients may change something.
    pub changes: bool,
    /// How often it looks whether it may go on. With no client most of these looks are short ([`crate::rest`]).
    pub look: Duration,
    /// Where the network is told about it.
    pub group: Option<SocketAddrV4>,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Log(String),
    /// So many are logged in.
    Clients(usize),
    /// It ended by itself.
    Over(May),
    Broken(String),
}

/// It serves until this is dropped.
pub struct Server {
    pub events: Receiver<Event>,
    pub address: SocketAddr,
    /// Closed to end it.
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
    announcer: Option<Announcer>,
}

/// [`Glance::at`]. The tests have a card that shows nothing.
type Glances = fn(&Path) -> Option<Glance>;

impl Server {
    pub fn start(config: Config) -> io::Result<Self> {
        Self::start_with(config, Glance::at)
    }

    fn start_with(config: Config, glance: Glances) -> io::Result<Self> {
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
        let (tell, events) = mpsc::channel();
        let mut random = fs::File::open("/dev/urandom")?;
        let mut id = [0; 16];
        random.read_exact(&mut id)?;
        let announcer = match config.group {
            Some(group) => Some(announce(&config, address.port(), group, tell.clone())?),
            None => None,
        };
        let files = Files::new(config.card.folder.clone());
        // also when changes are off now: they may have been on when the goggles lost their power
        changes::sweep(&files);
        let changes = config.changes;
        let share = Share {
            changes: changes.then(|| Changes::new(config.card.processes.clone())),
            files,
            litter: Default::default(),
            host: config.host.clone(),
            users: config.users.clone(),
            id,
            started: conn::now(),
            random,
            failed: Failed::default(),
            log: vec![],
        };
        let serving = Serving {
            config,
            glance,
            share,
            listener,
            ended,
            tell,
            clients: Default::default(),
            inside: 0,
            slowly: false,
            waits: Instant::now(),
            full: None,
        };
        let thread = std::thread::Builder::new()
            .name("smb".into())
            .spawn(move || serving.run())?;
        Ok(Server {
            events,
            address,
            end: Some(end),
            thread: Some(thread),
            announcer,
        })
    }

    /// Its last events may still be waiting.
    pub fn is_over(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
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
    tell: Sender<Event>,
) -> io::Result<Announcer> {
    let service = mdns::Service {
        name: config.name.clone(),
        kind: "_smb._tcp",
        host: config.host.clone(),
        address: config.address,
        port,
        text: vec![],
    };
    let root = config.card.root.clone().unwrap_or_else(|| "/".into());
    let near = Subnet::of(config.address, &root);
    let log = tell.clone();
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
    conn: Conn,
    since: Instant,
    /// When it last sent or took something.
    last: Instant,
    /// With the length in front.
    message: Vec<u8>,
    answer: Vec<u8>,
    sent: usize,
}

struct Serving {
    config: Config,
    glance: Glances,
    share: Share,
    listener: TcpListener,
    ended: UnixStream,
    tell: Sender<Event>,
    clients: [Option<Client>; PLACES],
    inside: usize,
    slowly: bool,
    /// Until then nobody is heard.
    waits: Instant,
    /// When a new one could not be let in.
    full: Option<Instant>,
}

impl Serving {
    fn run(mut self) {
        // it works without, only less politely
        if let Err(e) = rustix::process::nice(NICE) {
            self.tell(Event::Log(format!("it cannot step back for others: {e}")));
        }
        if let Err(event) = self.serve() {
            self.tell(event);
        }
    }

    /// Nobody listens any more: the end is near.
    fn tell(&self, event: Event) {
        let _ = self.tell.send(event);
    }

    /// `Err`: it ended by itself.
    fn serve(&mut self) -> Result<(), Event> {
        let mut next_look = Instant::now();
        let mut looked: Option<Looked> = None;
        loop {
            let now = Instant::now();
            if now >= next_look {
                next_look = now + self.config.look;
                match self.look(&mut looked, now) {
                    May::Yes => self.slowly = false,
                    May::Slowly => self.slowly = true,
                    not => return Err(Event::Over(not)),
                }
                self.rest(now);
            }
            self.report();
            let ready = self
                .wait(next_look)
                .map_err(|e| Event::Broken(e.to_string()))?;
            if ready.end {
                return Ok(());
            }
            for (i, _) in ready
                .clients
                .iter()
                .enumerate()
                .filter(|(_, ready)| **ready)
            {
                self.serve_client(i);
            }
            if ready.new {
                let rested = self.rests();
                self.greet();
                if let Some(looked) = looked.as_ref().filter(|_| rested && !self.rests()) {
                    // before its first word is heard
                    next_look = next_look.min(looked.for_a_client(self.config.look));
                }
            }
        }
    }

    /// Nobody is connected.
    fn rests(&self) -> bool {
        self.clients.iter().all(Option::is_none)
    }

    /// Whether an aircraft may be in the air each time, and whether something writes to the card when that is due.
    fn look(&self, looked: &mut Option<Looked>, now: Instant) -> May {
        let (card, beat) = (&self.config.card, self.config.look);
        // before the whole look: what is written meanwhile shows at the next one
        let glance = (self.glance)(&card.folder);
        let is_due = |l: &Looked| l.is_due(now, beat, self.rests(), glance.as_ref());
        if !looked.as_ref().is_none_or(is_due) {
            return May::around(card);
        }
        *looked = Some(Looked::now(now, glance));
        May::look(card)
    }

    fn rest(&mut self, now: Instant) {
        for client in &mut self.clients {
            client.take_if(|c| {
                let is_stuck = !c.message.is_empty() || !c.answer.is_empty();
                (!c.conn.is_in() && now.duration_since(c.since) > STRANGER_MAX)
                    || (is_stuck && now.duration_since(c.last) > STUCK_MAX)
            });
            if let Some(client) = client {
                client.conn.rest();
            }
        }
    }

    fn report(&mut self) {
        for line in std::mem::take(&mut self.share.log) {
            self.tell(Event::Log(line));
        }
        let inside = self
            .clients
            .iter()
            .flatten()
            .filter(|c| c.conn.is_in())
            .count();
        if inside != self.inside {
            self.inside = inside;
            self.tell(Event::Clients(inside));
        }
    }

    /// The one that was quiet longest, if it was long enough.
    fn quietest(&self) -> Option<usize> {
        let quiet = |(i, c): (usize, &Option<Client>)| {
            let quiet = c.as_ref()?.last.elapsed();
            (quiet > QUIET_MAX).then_some((quiet, i))
        };
        self.clients
            .iter()
            .enumerate()
            .filter_map(quiet)
            .max()
            .map(|(_, i)| i)
    }

    /// The first that came from this device, when it has as many without a login as it may.
    fn oldest_stranger(&self, peer: &str) -> Option<usize> {
        let stranger = |(i, c): (usize, &Option<Client>)| {
            let c = c.as_ref().filter(|c| c.conn.is_stranger(peer))?;
            Some((c.since, i))
        };
        let all: Vec<_> = self
            .clients
            .iter()
            .enumerate()
            .filter_map(stranger)
            .collect();
        let first = all.iter().min().map(|(_, i)| *i);
        first.filter(|_| all.len() >= STRANGERS_MAX)
    }

    fn wait(&self, until: Instant) -> io::Result<Ready> {
        let now = Instant::now();
        let is_heard = now >= self.waits;
        let until = if is_heard {
            until
        } else {
            until.min(self.waits)
        };
        // with every place taken a new one waits, it is not turned away
        let has_place = self.full.is_none_or(|at| at.elapsed() > FULL_FOR)
            && (self.clients.iter().any(Option::is_none) || self.quietest().is_some());
        let when = |is: bool, flag| if is { flag } else { PollFlags::empty() };
        let mut all = vec![
            PollFd::new(&self.ended, PollFlags::IN),
            PollFd::new(&self.listener, when(has_place, PollFlags::IN)),
        ];
        let mut places = vec![];
        for (i, client) in self.clients.iter().enumerate() {
            let Some(client) = client else { continue };
            let wants = if client.answer.is_empty() {
                when(is_heard, PollFlags::IN)
            } else {
                PollFlags::OUT
            };
            all.push(PollFd::new(&client.stream, wants));
            places.push(i);
        }
        let longest =
            Timespec::try_from(until.saturating_duration_since(now)).map_err(io::Error::other)?;
        let mut ready = Ready::default();
        match poll(&mut all, Some(&longest)) {
            Err(rustix::io::Errno::INTR) => return Ok(ready),
            done => done?,
        };
        let mut is = all.iter().map(|fd| !fd.revents().is_empty());
        ready.end = is.next().unwrap_or_default();
        ready.new = is.next().unwrap_or_default();
        for (is, place) in is.zip(places) {
            ready.clients[place] = is;
        }
        Ok(ready)
    }

    /// One that is gone leaves its place free.
    fn serve_client(&mut self, i: usize) {
        let Some(mut client) = self.clients[i].take() else {
            return;
        };
        let stays = if client.answer.is_empty() {
            self.listen_to(&mut client)
        } else {
            client.give()
        };
        if stays.is_ok() {
            self.clients[i] = Some(client);
        }
    }

    fn greet(&mut self) {
        let free = self.clients.iter().position(Option::is_none);
        let Some(place) = free.or_else(|| self.quietest()) else {
            return;
        };
        let (stream, from) = match self.listener.accept() {
            Ok(new) => new,
            Err(e) => {
                // it would be ready again at once
                if e.kind() != ErrorKind::WouldBlock {
                    self.full = Some(Instant::now());
                    self.tell(Event::Log(format!("nobody new gets in for a second: {e}")));
                }
                return;
            }
        };
        let peer = from.ip().to_string();
        let place = self.oldest_stranger(&peer).unwrap_or(place);
        if set_up(&stream).is_ok() {
            let now = Instant::now();
            self.clients[place] = Some(Client {
                stream,
                conn: Conn::new(peer),
                since: now,
                last: now,
                message: vec![],
                answer: vec![],
                sent: 0,
            });
        }
    }

    /// One piece, and the answer when the message is whole.
    fn listen_to(&mut self, client: &mut Client) -> io::Result<()> {
        let mut piece = [0; PIECE];
        let missing = client.missing()?.min(PIECE);
        let Some(n) = later(client.stream.read(&mut piece[..missing]))? else {
            return Ok(());
        };
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        client.last = Instant::now();
        client.message.extend_from_slice(&piece[..n]);
        if client.message.len() < 4 || client.missing()? > 0 {
            return Ok(());
        }
        let message = std::mem::take(&mut client.message);
        // a message of no length says only that somebody is there
        if message.len() == 4 {
            return Ok(());
        }
        let answer = client
            .conn
            .hear(&mut self.share, &message[4..])
            .map_err(|_| ErrorKind::InvalidData)?;
        if answer.is_empty() {
            return Ok(());
        }
        if self.slowly && client.conn.read > 0 {
            let bytes = u32::try_from(client.conn.read).unwrap_or(u32::MAX);
            self.waits = Instant::now() + Duration::from_secs(1) * bytes / SLOW_BYTES_PER_S;
        }
        client.answer = [&crate::bytes::len32(&answer).to_be_bytes(), &answer[..]].concat();
        client.sent = 0;
        client.give()
    }
}

#[derive(Default)]
struct Ready {
    end: bool,
    new: bool,
    clients: [bool; PLACES],
}

fn set_up(stream: &TcpStream) -> io::Result<()> {
    stream.set_nonblocking(true)?;
    stream.set_nodelay(true)?;
    // one that is gone without a word is found out
    sockopt::set_socket_keepalive(stream, true)?;
    sockopt::set_tcp_keepidle(stream, QUIET_MAX)?;
    sockopt::set_socket_send_buffer_size(stream, ON_THE_WAY)?;
    Ok(())
}

impl Client {
    /// How many bytes the message still needs, or else its length. An error: longer than any that we understand.
    fn missing(&self) -> io::Result<usize> {
        let Some((front, rest)) = self.message.split_first_chunk::<4>() else {
            return Ok(4 - self.message.len());
        };
        let long = u32::from_be_bytes(*front) as usize;
        if long > self.conn.longest() {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(long.saturating_sub(rest.len()))
    }

    /// Sends what it takes.
    fn give(&mut self) -> io::Result<()> {
        while let Some(rest) = self.answer.get(self.sent..).filter(|r| !r.is_empty()) {
            let Some(n) = later(self.stream.write(rest))? else {
                return Ok(());
            };
            self.sent += n;
            self.last = Instant::now();
        }
        self.answer = vec![];
        Ok(())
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

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
