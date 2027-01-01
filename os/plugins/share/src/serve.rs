//! One thread for all who want a picture. A slow one never holds up the others: what waits for it stays little, and it goes on at the
//! next key picture.

use std::fs::{self, Permissions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};
use rustix::net::sockopt::set_socket_send_buffer_size;
use tg_sys::mdc::Media;

use crate::ahead::Ahead;
use crate::client::{Feed, PICTURE, SECRET};
use crate::guard::Guard;
use crate::kept::Kept;
use crate::lack::Lack;
use crate::may::{self, Now};
use crate::receiver::Receiver as Beside;
use crate::reel::Source;
use crate::rules::{Mode, Picture, Rules, Wanted, Who};
use crate::seat::{later, put, Client, Does};

/// Ours, and more than there are services.
const PLACES: usize = 16;
const LINE_MAX: usize = 128;
/// So little of the picture waits on its way: what waits is old when it arrives. Beside Analog's noise DJI's video has 13.6 Mbit/s and
/// 57 kB in a picture: then this is one picture, and a key picture goes in a few steps.
const BUFFER: usize = 64 * 1024;
const NICE: i32 = 19;
/// Bytes a second for all copies over the Wi-Fi, 60 Mbit/s: ten of Home's picture (3 Mbit/s each), four of one like noise (13.6). What
/// the goggles' Wi-Fi carries beside its other work was not measured yet.
pub const MOST: usize = 60_000_000 / 8;
/// Beside a receiver, whose antennas are near: 24 Mbit/s, one whole view (20 at most) or a few feeds. A guess, too.
const MOST_BESIDE: usize = 24_000_000 / 8;
/// So many looks it may be more.
const PATIENT: u32 = 5;
const TOO_MUCH: &str = "Too much for the Wi-Fi";
/// Pictures a second that are asked of the feed.
const RATE: u32 = 30;
const RATE_LESS: u32 = 15;

pub struct Config {
    /// Where the others find it.
    pub socket: PathBuf,
    /// `/` of the goggles.
    pub root: PathBuf,
    pub media: Arc<dyn Media>,
    /// Why there is no video of the front cameras.
    pub lack: Arc<Lack>,
    /// How often it looks whether it may go on.
    pub look: Duration,
    /// Somebody who takes nothing for this long is dropped.
    pub idle: Duration,
    /// After the last viewer it goes on reading for so long: one who comes back has the picture at once.
    pub lingers: Duration,
    /// So long after the last viewer the view counts as watched: who comes and goes does not change the list each time.
    pub stays: Duration,
    /// After it had to stop for want of memory, coolness or the processor.
    pub rests: Duration,
    /// Bytes a second over the Wi-Fi: with nothing beside, and beside a receiver.
    pub most: [usize; 2],
}

impl Config {
    /// All but where it is.
    pub fn usual(socket: PathBuf, root: PathBuf, media: Arc<dyn Media>, look: Duration) -> Self {
        Config {
            socket,
            root,
            media,
            lack: Arc::default(),
            look,
            idle: Duration::from_secs(2),
            lingers: Duration::from_secs(5),
            stays: Duration::from_secs(60),
            rests: Duration::from_secs(60),
            most: [MOST, MOST_BESIDE],
        }
    }
}

/// What the user has set, and what is made of it.
#[derive(Clone, Default)]
pub struct Set {
    pub rules: Rules,
    pub view: Ticket,
    pub feed: Ticket,
}

impl Set {
    fn ticket(&self, picture: Picture) -> &Ticket {
        match picture {
            Picture::View => &self.view,
            Picture::Feed => &self.feed,
        }
    }
}

/// The link that opens one of the pictures.
#[derive(Clone, Default)]
pub struct Ticket {
    /// Of the link. Empty: there is none. Never in a log.
    pub word: String,
    /// Another one with each new word.
    pub link: u32,
    /// The whole link.
    pub address: String,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Log(String),
    /// The web page serves on this port, or no more.
    Web(Option<u16>),
    /// Whether there are pictures now.
    Now(Now),
    /// Why there would be no feed now, by its own program.
    Feed(Option<String>),
    /// Whether somebody watches the whole view, or did a moment ago.
    Viewed(bool),
    /// It ended by itself.
    Broken(String),
}

struct Shared {
    set: Mutex<Set>,
}

impl Shared {
    fn set(&self) -> MutexGuard<'_, Set> {
        self.set.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// It serves until this is dropped.
pub struct Server {
    pub events: Receiver<Event>,
    shared: Arc<Shared>,
    /// Rung for another setting.
    bell: UnixStream,
    end: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    pub fn start(config: Config, set: Set) -> io::Result<Self> {
        let listener = open(&config.socket)?;
        let (end, ended) = UnixStream::pair()?;
        let (bell, rung) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        rung.set_nonblocking(true)?;
        let (tell, events) = mpsc::channel();
        let shared = Arc::new(Shared {
            set: Mutex::new(set),
        });
        let (root, ring) = (config.root.clone(), bell.try_clone()?);
        let mut guard = Guard::new(&root, config.rests);
        let mut beside = Beside::new(&root, config.rests);
        let is_made = Arc::new(AtomicBool::new(false));
        let makes = is_made.clone();
        let kept = Kept::start(
            config.look,
            NICE,
            move || {
                let is_made = makes.load(Ordering::Relaxed);
                Now::look(&root, &mut guard, |id| {
                    beside.look(Instant::now(), id, is_made)
                })
            },
            // when it is full, it rings already
            move || drop((&ring).write(&[1])),
        )?;
        let feed = Feed::beside(config.socket.parent().unwrap_or(Path::new("/")));
        let serving = Serving {
            kept,
            ahead: Ahead::start(feed.clone(), config.look, NICE)?,
            no_feed: None,
            viewed: None,
            is_made,
            feed,
            shared: shared.clone(),
            bell: bell.try_clone()?,
            config,
            listener,
            ended,
            rung,
            tell,
            clients: vec![],
            sources: Picture::ALL.map(|_| Reading {
                source: None,
                next: Instant::now(),
                why: String::new(),
                watched: Instant::now(),
            }),
            said: String::new(),
            now: Now::UNKNOWN,
            rate: RATE,
            too_much: None,
            web: None,
            web_uses: 0,
            next_look: Instant::now(),
        };
        let thread = std::thread::Builder::new().spawn(move || serving.run())?;
        Ok(Server {
            events,
            shared,
            bell,
            end: Some(end),
            thread: Some(thread),
        })
    }

    /// It counts at once, also for who watches.
    pub fn set(&self, set: Set) {
        *self.shared.set() = set;
        // when it is full, it rings already
        let _ = (&self.bell).write(&[1]);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end = None;
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the sharing thread crashed");
        }
    }
}

/// Also over what a killed run left. Only programs with the system's rights reach it.
pub(crate) fn open(file: &Path) -> io::Result<UnixListener> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(file)?;
    fs::set_permissions(file, Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

struct Serving {
    config: Config,
    shared: Arc<Shared>,
    listener: UnixListener,
    ended: UnixStream,
    /// Rung for each picture and each setting.
    bell: UnixStream,
    rung: UnixStream,
    tell: Sender<Event>,
    clients: Vec<Client>,
    sources: [Reading; 2],
    feed: Feed,
    ahead: Ahead,
    /// What it said last.
    no_feed: Option<String>,
    /// Who watched the whole view last, and when.
    viewed: Option<(Who, Instant)>,
    /// DJI makes the whole view for somebody: then it is watched what the receiver loses.
    is_made: Arc<AtomicBool>,
    /// Why there was no video, for the log once.
    said: String,
    /// Whether there is a receiver or a drone is asked in a thread of its own.
    kept: Kept<Now>,
    now: Now,
    /// What the feed was asked for.
    rate: u32,
    /// Since when all copies together are more than the Wi-Fi may carry.
    too_much: Option<Instant>,
    web: Option<u16>,
    /// Bytes a second that its browsers get over the Wi-Fi.
    web_uses: usize,
    next_look: Instant,
}

/// One of the two pictures.
struct Reading {
    /// Only while somebody watches, and a little longer.
    source: Option<Source>,
    /// Not earlier again, and why.
    next: Instant,
    why: String,
    /// When there was a viewer.
    watched: Instant,
}

impl Serving {
    fn run(mut self) {
        #[cfg(any(target_os = "linux", target_os = "android"))]
        if let Err(e) = rustix::process::nice(NICE) {
            eprintln!("the picture is shared with full right to the processor: {e}");
        }
        if let Err(e) = self.serve() {
            self.tell(Event::Broken(e.to_string()));
        }
        // before this process ends
        for reading in &mut self.sources {
            if let Some(source) = reading.source.take() {
                source.close();
            }
        }
        // a later run clears up what is left
        let _ = fs::remove_file(&self.config.socket);
    }

    /// Nobody listens any more: the end is near.
    fn tell(&self, event: Event) {
        let _ = self.tell.send(event);
    }

    fn serve(&mut self) -> io::Result<()> {
        loop {
            let now = Instant::now();
            if now >= self.next_look {
                self.next_look = now + self.config.look;
                self.look();
            }
            let Some(ready) = self.wait()? else {
                return Ok(());
            };
            if ready.bell {
                let mut some = [0; 256];
                while matches!(self.rung.read(&mut some), Ok(1..)) {}
                // a setting may be another one: before any picture goes out
                self.mind_why();
                self.mind_rules();
                self.mind_source();
            }
            let clients = std::mem::take(&mut self.clients);
            for (i, client) in clients.into_iter().enumerate() {
                let is_due = ready.clients.get(i) == Some(&true);
                let watches = ready.bell && matches!(client.does, Does::Watch(..));
                if !(is_due || watches) {
                    self.clients.push(client);
                } else if let Ok(client) = self.turn(client) {
                    self.clients.push(client);
                }
            }
            self.mind_web();
            if ready.new {
                self.greet();
            }
        }
    }

    /// `None`: the end.
    fn wait(&self) -> io::Result<Option<Ready>> {
        let is_full = self.clients.len() >= PLACES;
        let new = if is_full {
            PollFlags::empty()
        } else {
            PollFlags::IN
        };
        let mut all = vec![
            PollFd::new(&self.ended, PollFlags::IN),
            PollFd::new(&self.listener, new),
            PollFd::new(&self.rung, PollFlags::IN),
        ];
        all.extend(self.clients.iter().map(|c| {
            let is_done = c.sent == c.bytes.len();
            // also whether it is still there
            let wants = if is_done {
                PollFlags::IN
            } else {
                PollFlags::IN | PollFlags::OUT
            };
            PollFd::new(&c.stream, wants)
        }));
        let longest = self.next_look.saturating_duration_since(Instant::now());
        let longest = Timespec::try_from(longest).map_err(io::Error::other)?;
        match poll(&mut all, Some(&longest)) {
            Err(rustix::io::Errno::INTR) => return Ok(Some(Ready::default())),
            done => done?,
        };
        let is = |fd: &PollFd| !fd.revents().is_empty();
        Ok((!is(&all[0])).then(|| Ready {
            new: is(&all[1]),
            bell: is(&all[2]),
            clients: all[3..].iter().map(is).collect(),
        }))
    }

    fn look(&mut self) {
        let now = Instant::now();
        if self.rate != RATE {
            // it may have begun since it was said
            self.feed.say(&format!("rate {}", self.rate));
        }
        let idle = self.config.idle;
        self.clients.retain(|c| {
            let waits = matches!(c.does, Does::Ask | Does::Leave) || c.sent < c.bytes.len();
            !waits || now.duration_since(c.last) <= idle
        });
        self.mind_why();
        self.mind_rules();
        self.mind_rate();
        self.mind_source();
    }

    fn mind_why(&mut self) {
        // nobody knows it any more
        let now = self.kept.now().unwrap_or(Now::UNKNOWN);
        let lack = self.config.lack.refuses(&self.config.root, Instant::now());
        let now = now.without_view(lack);
        if now.is_bench && !self.now.is_bench {
            let beside = now.beside.map_or("", |one| one.is_tested);
            self.tell(Event::Log(format!("unlocked from the cable: {beside}")));
        }
        if now != self.now {
            self.now = now;
            self.tell(Event::Now(now));
        }
        let rate = if now.is_less { RATE_LESS } else { RATE };
        if rate != self.rate {
            self.rate = rate;
            self.feed.say(&format!("rate {rate}"));
        }
    }

    /// What all copies over the Wi-Fi may have together.
    fn most(&self) -> usize {
        self.config.most[usize::from(self.now.beside.is_some())]
    }

    fn reading(&mut self, picture: Picture) -> &mut Reading {
        &mut self.sources[picture as usize]
    }

    fn rate_of(&self, picture: Picture) -> usize {
        let source = self.sources[picture as usize].source.as_ref();
        source.map_or(0, Source::rate)
    }

    /// What all but the web page's browsers get over the Wi-Fi.
    fn far(&self) -> usize {
        let one = |c: &Client| match c.does {
            Does::Watch(who, picture, _) if who.is_far() => self.rate_of(picture),
            _ => 0,
        };
        self.clients.iter().map(one).sum()
    }

    /// The web page keeps to what the others leave. When these alone are too much, the last one goes.
    fn mind_rate(&mut self) {
        let is_far = |c: &Client| matches!(c.does, Does::Watch(who, ..) if who.is_far());
        let many = self.clients.iter().filter(|c| is_far(c)).count();
        // with no receiver nothing is too much for one alone
        let is_alone = many < 2 && self.now.beside.is_none();
        if is_alone || self.far() <= self.most() {
            self.too_much = None;
            return;
        }
        let since = *self.too_much.get_or_insert_with(Instant::now);
        if since.elapsed() >= self.config.look * PATIENT {
            self.too_much = None;
            if let Some(last) = self.clients.iter_mut().rfind(|c| is_far(c)) {
                last.end(TOO_MUCH);
            }
        }
    }

    /// `Err`: why this one may not see it now.
    fn may(&self, who: Who, picture: Picture) -> Result<(), &'static str> {
        let rules = self.shared.set().rules;
        rules.shows(who, picture)?;
        let why = self.now.why_not(picture);
        match why.filter(|_| rules.is_bound(who, picture)) {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }

    fn mind_rules(&mut self) {
        for i in 0..self.clients.len() {
            let Does::Watch(who, picture, _) = self.clients[i].does else {
                continue;
            };
            if let Err(why) = self.may(who, picture) {
                self.clients[i].end(why);
            }
        }
    }

    /// It is read while somebody watches.
    fn mind_source(&mut self) {
        for picture in Picture::ALL {
            self.mind_source_of(picture);
        }
        self.mind_viewed();
        let is_made = self.reading(Picture::View).source.is_some();
        self.is_made.store(is_made, Ordering::Relaxed);
        let is_on = self.shared.set().rules.feed != Mode::Off;
        let may = is_on && self.now.why_not(Picture::Feed).is_none();
        let is_read = self.reading(Picture::Feed).source.is_some();
        let comes = self.rate_of(Picture::Feed) > 0;
        self.ahead
            .mind(may && !is_read, comes, self.now.why_not(Picture::Feed));
        let why = self.ahead.why();
        if why != self.no_feed {
            self.no_feed.clone_from(&why);
            self.tell(Event::Feed(why));
        }
    }

    /// The user sees it in the list. Not a moment longer than the last one may see it.
    fn mind_viewed(&mut self) {
        let was = self.viewed.is_some();
        let watching = self.clients.iter().rev().find_map(|c| match c.does {
            Does::Watch(who, Picture::View, _) => Some((who, Instant::now())),
            _ => None,
        });
        let stays = self.config.stays;
        let before = self
            .viewed
            .filter(|(who, at)| at.elapsed() < stays && self.may(*who, Picture::View).is_ok());
        self.viewed = watching.or(before);
        if self.viewed.is_some() != was {
            self.tell(Event::Viewed(!was));
        }
        if self.viewed.is_none() {
            // the cameras may open again, and be tried again
            self.config.lack.nobody_watches();
        }
    }

    fn mind_source_of(&mut self, picture: Picture) {
        let now = Instant::now();
        let watches = |c: &Client| matches!(c.does, Does::Watch(_, one, _) if one == picture);
        let is_watched = self.clients.iter().any(watches);
        // nobody may see it now: it does not go on for the next one either
        let is_open = self.now.why_not(picture).is_none();
        let (lingers, look) = (self.config.lingers, self.config.look);
        let reading = self.reading(picture);
        if is_watched {
            reading.watched = now;
        } else if !is_open || now >= reading.watched + lingers {
            reading.source = None;
        }
        if let Some(why) = reading.source.as_ref().and_then(Source::trouble) {
            reading.source = None;
            (reading.next, reading.why) = (now + look, why.clone());
            for client in self.clients.iter_mut().filter(|c| watches(c)) {
                client.end(&why);
            }
            self.once(&why);
        }
    }

    fn once(&mut self, why: &str) {
        if self.said != why {
            self.said = why.into();
            self.tell(Event::Log(format!("no video of the screen: {why}")));
        }
    }

    fn mind_web(&mut self) {
        let is_there = self.clients.iter().any(|c| c.does == Does::Web);
        if !is_there && self.web.take().is_some() {
            self.web_uses = 0;
            self.tell(Event::Web(None));
        }
    }

    fn greet(&mut self) {
        let Ok((stream, _)) = self.listener.accept() else {
            return;
        };
        if stream.set_nonblocking(true).is_ok() {
            self.clients.push(Client::new(stream));
        }
    }

    /// `Err`: it is gone.
    fn turn(&mut self, mut client: Client) -> io::Result<Client> {
        let mut some = [0; LINE_MAX];
        match later(client.stream.read(&mut some))? {
            Some(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Some(n) if client.does == Does::Ask => client.line.extend_from_slice(&some[..n]),
            Some(n) if client.does == Does::Web => {
                client.line.extend_from_slice(&some[..n]);
                self.hear_web(&mut client)?;
            }
            _ => {}
        }
        if client.does == Does::Ask {
            match client.line.iter().position(|b| *b == b'\n') {
                Some(end) => self.answer(&mut client, end),
                None if client.line.len() >= LINE_MAX => return Err(ErrorKind::InvalidData.into()),
                None => {}
            }
        }
        for _ in 0..2 {
            if !client.give()? {
                return Ok(client);
            }
            if client.does == Does::Leave {
                return Err(ErrorKind::UnexpectedEof.into());
            }
            self.fill(&mut client);
        }
        Ok(client)
    }

    /// Each second: how much its browsers get.
    fn hear_web(&mut self, client: &mut Client) -> io::Result<()> {
        while let Some(end) = client.line.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = client.line.drain(..=end).collect();
            let line = String::from_utf8_lossy(&line[..end]);
            if let Some(Ok(uses)) = line.strip_prefix("uses ").map(str::parse) {
                self.web_uses = uses;
            }
        }
        if client.line.len() >= LINE_MAX {
            return Err(ErrorKind::InvalidData.into());
        }
        Ok(())
    }

    /// Of one picture, for the web page.
    fn right(&self, set: &Set, picture: Picture) -> String {
        let feed = self.ahead.why().filter(|_| picture == Picture::Feed);
        let feed = feed.unwrap_or_default();
        let why = self.may(Who::Page, picture).err().unwrap_or(&feed);
        let (mode, ticket) = (set.rules.mode(picture), set.ticket(picture));
        // off is off for the link, too
        let (word, address) = if mode == Mode::Off {
            ("", "")
        } else {
            (&*ticket.word, &*ticket.address)
        };
        let (mode, link) = (mode.name(), ticket.link);
        // the video goes on, or is about to
        let note = self.config.lack.why();
        let note = note.filter(|_| picture == Picture::View && mode != Mode::Off.name());
        let note = note.unwrap_or_default();
        format!("{mode}\t{link}\t{word}\t{address}\t{why}\t{note}")
    }

    fn answer(&mut self, client: &mut Client, end: usize) {
        let line = std::mem::take(&mut client.line);
        let line = String::from_utf8_lossy(&line[..end]).into_owned();
        let mut words = line.split(' ');
        let (what, first, second) = (words.next(), words.next(), words.next());
        client.does = Does::Leave;
        let set = self.shared.set().clone();
        let who = first.and_then(Who::of);
        let said = match (what, first, who) {
            (Some("rights"), None, _) => {
                let room = self.most().saturating_sub(self.far());
                let [view, feed] = Picture::ALL.map(|picture| self.right(&set, picture));
                format!("{room}\t{view}\t{feed}")
            }
            (Some("web"), Some(port), _) if port.parse::<u16>().is_ok() => {
                client.does = Does::Web;
                self.web = port.parse().ok();
                self.tell(Event::Web(self.web));
                "yes".into()
            }
            (Some("may"), Some(_), Some(who)) => {
                let may = second.and_then(Wanted::of).map(|wanted| match wanted {
                    Wanted::Of(picture) => self.may(who, picture),
                    Wanted::Camera => {
                        let is_bound = set.rules.is_camera_bound(who);
                        let why = self.now.why_not(Picture::View).filter(|_| is_bound);
                        set.rules.lets_in(who).and(why.map_or(Ok(()), Err))
                    }
                });
                match may {
                    Some(Ok(())) => "yes".into(),
                    Some(Err(why)) => format!("no {why}"),
                    None => "no".into(),
                }
            }
            (Some("view"), Some(_), Some(who)) => {
                let picture = second.and_then(Picture::of);
                match picture.map(|picture| self.begin(client, who, picture)) {
                    Some(Ok(())) => "yes".into(),
                    Some(Err(why)) => format!("no {why}"),
                    None => "no".into(),
                }
            }
            _ => "no".into(),
        };
        client.bytes = format!("{said}\n").into();
    }

    fn begin(&mut self, client: &mut Client, who: Who, picture: Picture) -> Result<(), String> {
        self.may(who, picture)?;
        let others = self.far() + self.web_uses;
        if who.is_far() && others > 0 && others + self.rate_of(picture) > self.most() {
            return Err(TOO_MUCH.into());
        }
        if self.reading(picture).source.is_none() {
            if Instant::now() < self.reading(picture).next {
                return Err(self.reading(picture).why.clone());
            }
            let source = self.start(picture).map_err(|e| e.to_string())?;
            self.reading(picture).source = Some(source);
        } else if picture == Picture::Feed {
            self.feed.say("key");
        }
        self.reading(picture).watched = Instant::now();
        if let Err(e) = set_socket_send_buffer_size(&client.stream, BUFFER) {
            self.once(&format!("the video may come late: {e}"));
        }
        client.does = Does::Watch(who, picture, 0);
        Ok(())
    }

    fn start(&mut self, picture: Picture) -> io::Result<Source> {
        let bell = self.bell.try_clone()?;
        match picture {
            Picture::View => {
                let root = self.config.root.clone();
                let is_secret = move || may::is_secret(&root);
                Source::start(self.config.media.clone(), bell, is_secret)
            }
            // it is the receiver's own layer, below all that Home shows. It is asked for as much as before when it begins
            Picture::Feed => {
                self.rate = RATE;
                Source::start(Arc::new(self.feed.clone()), bell, || false)
            }
        }
    }

    /// The pictures since the last one that it has.
    fn fill(&mut self, client: &mut Client) {
        let Does::Watch(who, picture, has) = &mut client.does else {
            return;
        };
        let Some(source) = &self.sources[*picture as usize].source else {
            return;
        };
        let bytes = &mut client.bytes;
        *has = source.after(*has, who.sees_all(), |extra, data, is_secret| {
            let letter = if is_secret { SECRET } else { PICTURE };
            put(bytes, letter, &[&extra.to_le_bytes(), data]);
        });
        client.last = Instant::now();
    }
}

#[derive(Default)]
struct Ready {
    new: bool,
    bell: bool,
    clients: Vec<bool>,
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
