//! One phone's connection: who it is, what it wants to send, and the end of it.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::ops::Deref;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crate::codes::Codes;
use crate::display::{Display, Over, Size};
use crate::fairplay;
use crate::info;
use crate::keyring::Keyring;
use crate::line::Line;
use crate::pairing::{Pairing, Refused, Reply};
use crate::plist::{self, dict, int, Value};
use crate::rtsp::{Answer, Request, BYTES, LIST, PARAMETERS};
use crate::side::Side;
use crate::stop::Stop;
use crate::trace::{self, Trace};
use crate::video;
use tg_screen::Guard;

/// A device that nobody knows yet, until it begins to pair.
const STRANGER_IN: Duration = Duration::from_secs(20);
/// Long enough to put the goggles on and read the code.
const PAIRS_IN: Duration = Duration::from_secs(150);
/// While it sends its screen it says something every few seconds.
const SILENCE_MAX: Duration = Duration::from_secs(30);
const WRITES_IN: Duration = Duration::from_secs(5);
const NAME_MAX: usize = 40;
const LOGGED_MAX: u32 = 60;

const SCREEN: i128 = 110;
const SOUND: i128 = 96;
const REMOTE: i128 = 130;

/// Not paired
const WHO_ARE_YOU: u16 = 470;
/// Another one is connected
const NO_ROOM: u16 = 453;

pub enum Event {
    Log(String),
    /// It comes, with this name.
    Connected(String),
    Picture(Size),
    /// It asked for something that the goggles do not do. It may go on without.
    Refused(String),
    /// It went. With the reason when it was not its own wish.
    Over(Option<String>),
    /// The server cannot go on.
    Broken(String),
}

/// 0 for one that is free.
#[derive(Clone, Copy, Default)]
pub struct Ports {
    pub control: u16,
    pub picture: u16,
    pub events: u16,
    pub timing: u16,
    pub sound: [u16; 2],
}

pub struct Shared {
    pub ring: Arc<Keyring>,
    pub codes: Arc<Codes>,
    pub display: Arc<dyn Display>,
    pub guard: Guard,
    pub address: Ipv4Addr,
    /// The goggles', for the lists.
    pub name: String,
    pub host: String,
    pub ports: Ports,
    /// One phone has the screen.
    pub busy: AtomicBool,
    pub trace: Trace,
    pub tell: Sender<Event>,
}

impl Shared {
    /// The plugin may be gone already.
    fn say(&self, event: Event) {
        let _ = self.tell.send(event);
    }
}

/// How far a device got, for the server: it does not keep a place for everybody.
pub struct Standing(AtomicU8);

impl Standing {
    pub const STRANGER: u8 = 0;
    pub const PAIRING: u8 = 1;
    pub const PAIRED: u8 = 2;

    pub fn new() -> Self {
        Standing(Self::STRANGER.into())
    }
}

impl Deref for Standing {
    type Target = AtomicU8;

    fn deref(&self) -> &AtomicU8 {
        &self.0
    }
}

pub struct Connection {
    line: Line,
    stream: TcpStream,
    phone: SocketAddr,
    shared: Arc<Shared>,
    pairing: Pairing,
    /// What the pairing gave: with it the phone may do everything.
    secret: Option<Vec<u8>>,
    session: Option<Session>,
    standing: Arc<Standing>,
    logged: u32,
    /// In the closer look.
    number: u32,
}

impl Connection {
    pub fn new(stream: TcpStream, phone: SocketAddr, shared: Arc<Shared>) -> io::Result<Self> {
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_read_timeout(Some(STRANGER_IN))?;
        stream.set_write_timeout(Some(WRITES_IN))?;
        let (trace, number) = (&shared.trace, shared.trace.connection());
        trace.say(|| format!("#{number} connected, device {}", trace.device(phone.ip())));
        Ok(Connection {
            line: Line::new(stream.try_clone()?),
            stream,
            phone,
            pairing: Pairing::new(shared.ring.clone(), shared.codes.clone(), phone.ip()),
            shared,
            secret: None,
            session: None,
            standing: Arc::new(Standing::new()),
            logged: 0,
            number,
        })
    }

    pub fn standing(&self) -> Arc<Standing> {
        self.standing.clone()
    }

    /// Until one side has enough. The server has the same connection until its next turn: so it is closed here.
    pub fn run(self) {
        let stream = self.stream.try_clone();
        self.talk();
        if let Ok(stream) = stream {
            // one that is closed already is what we want
            let _ = stream.shutdown(std::net::Shutdown::Both);
        }
    }

    fn talk(mut self) {
        loop {
            let request = match self.line.next() {
                Ok(Some(request)) => request,
                Ok(None) => return self.trace("closed by the device"),
                Err(e) => return self.broke(&e),
            };
            self.shared.trace.request(&request);
            let (answer, shared) = self.answer(&request);
            self.look(&request, &answer);
            if request.path != "/feedback" {
                self.log(&format!(
                    "{} {}: {}",
                    request.method, request.path, answer.code
                ));
            }
            let sent = self.line.send(&answer.write(&request));
            let done = sent.and_then(|()| shared.map_or(Ok(()), |s| self.trust(s)));
            if let Err(e) = done {
                return self.broke(&e);
            }
        }
    }

    fn trace(&self, what: &str) {
        let number = self.number;
        self.shared.trace.say(|| format!("#{number} {what}"));
    }

    /// A request and what we answered.
    fn look(&self, request: &Request, answer: &Answer) {
        let number = self.number;
        self.shared.trace.say(|| {
            let (asked, told) = if request.path.starts_with("/pair-") {
                (trace::step(&request.body), trace::step(&answer.body))
            } else {
                (trace::told(&request.body), trace::told(&answer.body))
            };
            let names = request.names.join(" ");
            let (method, path, code) = (&request.method, &request.path, answer.code);
            format!("#{number} {method} {path}{asked} [{names}] -> {code}{told}")
        });
    }

    fn broke(&mut self, e: &io::Error) {
        let text = format!("connection over: {e}");
        self.trace(&text);
        self.log(&text);
    }

    fn log(&mut self, text: &str) {
        if self.logged < LOGGED_MAX {
            self.logged += 1;
            // what a phone sends does not get to break lines
            let text: String = text.chars().filter(|c| !c.is_control()).take(200).collect();
            self.shared.say(Event::Log(text));
        }
    }

    fn trust(&mut self, shared: Vec<u8>) -> io::Result<()> {
        self.line.encrypt(&shared)?;
        self.secret = Some(shared);
        self.standing.store(Standing::PAIRED, Ordering::Release);
        Ok(())
    }

    /// Also what both share from now on: only the bytes after this answer are encrypted.
    fn answer(&mut self, request: &Request) -> (Answer, Option<Vec<u8>>) {
        let plain = |answer| (answer, None);
        match (request.method.as_str(), request.path.as_str()) {
            ("GET" | "POST", "/info") => {
                let info = info::info(
                    &self.shared.ring,
                    &self.shared.name,
                    self.shared.codes.asks(),
                );
                plain(Answer::with(LIST, plist::write(&info)))
            }
            ("OPTIONS", _) => plain(Answer::empty(200)),
            // it costs computing, and would only be refused later
            ("POST", path)
                if path.starts_with("/pair-") && self.secret.is_none() && self.may_not() =>
            {
                plain(Answer::empty(403))
            }
            ("POST", "/pair-pin-start") => plain(self.show_code()),
            ("POST", "/pair-setup") if self.secret.is_none() => {
                let reply = self.pairing.setup(&request.body);
                if self.pairing.is_going_on() {
                    self.waits_for_user();
                }
                self.paired(reply)
            }
            ("POST", "/pair-verify") if self.secret.is_none() => {
                let reply = self.pairing.verify(&request.body);
                self.paired(reply)
            }
            _ if self.secret.is_none() => plain(Answer::empty(WHO_ARE_YOU)),
            ("POST", fairplay::PATH) => plain(self.refuse(fairplay::NEEDED, 404)),
            ("SETUP", _) => plain(self.setup(&request.body)),
            ("TEARDOWN", _) => plain(self.tear_down(&request.body)),
            ("GET_PARAMETER", _) => plain(Answer::with(PARAMETERS, b"volume: 0.0\r\n".to_vec())),
            ("RECORD" | "FLUSH" | "SET_PARAMETER" | "SETPEERS" | "SETPEERSX", _) => {
                plain(Answer::empty(200))
            }
            ("POST", "/feedback" | "/command" | "/audioMode") => plain(Answer::empty(200)),
            _ => plain(Answer::empty(404)),
        }
    }

    fn refuse(&self, why: &str, code: u16) -> Answer {
        self.trace(&format!("refused: {why}"));
        self.shared.say(Event::Refused(why.into()));
        Answer::empty(code)
    }

    /// The page says why already.
    fn may_not(&self) -> bool {
        let why = self.shared.guard.may_go_on();
        if let Err(why) = &why {
            self.trace(&format!("no pairing now: {why}"));
        }
        why.is_err()
    }

    /// When it cannot be set, the shorter time stays.
    fn waits_for_user(&self) {
        // one that is paired stays so
        self.standing.fetch_max(Standing::PAIRING, Ordering::AcqRel);
        if let Err(e) = self.stream.set_read_timeout(Some(PAIRS_IN)) {
            self.trace(&format!("no more time for the code: {e}"));
        }
    }

    fn show_code(&self) -> Answer {
        match self.shared.codes.begin() {
            Ok(Some(_)) => {
                self.waits_for_user();
                Answer::empty(200)
            }
            Ok(None) => Answer::empty(NO_ROOM),
            Err(e) => self.refuse(&format!("No random numbers for a code: {e}"), 500),
        }
    }

    fn paired(&self, reply: Result<Reply, Refused>) -> (Answer, Option<Vec<u8>>) {
        let refused = match reply {
            Ok(reply) => return (Answer::with(BYTES, reply.body), reply.shared),
            Err(refused) => refused,
        };
        let answer = match refused {
            Refused::Nonsense => Answer::empty(400),
            Refused::Certificate => {
                let why = "Apple certificate required: not supported";
                self.refuse(why, 403)
            }
            Refused::Failed(why) => self.refuse(&why, 500),
        };
        (answer, None)
    }

    /// First the connection itself, then what goes over it. A phone may ask for both at once.
    fn setup(&mut self, body: &[u8]) -> Answer {
        let Some(wish) = plist::read(body) else {
            return Answer::empty(400);
        };
        if fairplay::is_needed(&wish) {
            return self.refuse(fairplay::NEEDED, 403);
        }
        let mut answer = vec![];
        if self.session.is_none() {
            if let Err(refused) = self.begin(&wish) {
                return refused;
            }
            let ports = self.session.as_ref().map(|s| s.ports).unwrap_or_default();
            answer.push(("eventPort".into(), int(ports.events)));
            answer.push(("timingPort".into(), int(ports.timing)));
            if wish.get("combinedGetInfoWithControlSetup") == Some(&Value::Bool(true)) {
                let info = info::info(
                    &self.shared.ring,
                    &self.shared.name,
                    self.shared.codes.asks(),
                );
                answer.push(("info".into(), info));
            }
        }
        if let Some(streams) = wish.get("streams").and_then(Value::list) {
            let mut taken = vec![];
            for stream in streams {
                match self.stream(stream) {
                    Ok(None) => {}
                    Ok(Some(stream)) => taken.push(stream),
                    Err(e) => return self.refuse(&format!("No video connection: {e}"), 500),
                }
            }
            answer.push(("streams".into(), Value::List(taken)));
        }
        Answer::with(LIST, plist::write(&Value::Dict(answer)))
    }

    fn begin(&mut self, wish: &Value) -> Result<(), Answer> {
        // the picture of the other one would look like PC Display's
        if self.shared.busy.load(Ordering::Acquire) {
            return Err(Answer::empty(NO_ROOM));
        }
        self.shared
            .guard
            .may_start()
            .map_err(|why| self.refuse(&why, 403))?;
        if self.shared.busy.swap(true, Ordering::AcqRel) {
            return Err(Answer::empty(NO_ROOM));
        }
        // from here on its end makes room again
        let mut session = Session::new(self.shared.clone());
        session
            .open(wish, &self.stream, self.phone)
            .and_then(|()| self.stream.set_read_timeout(Some(SILENCE_MAX)))
            .map_err(|e| {
                session.over.set(&format!("No side connections: {e}"));
                Answer::empty(500)
            })?;
        self.session = Some(session);
        let name = wish.get("name").and_then(Value::text).unwrap_or("Device");
        let name: String = name
            .chars()
            .filter(|c| !c.is_control())
            .take(NAME_MAX)
            .collect();
        self.shared.say(Event::Connected(name));
        Ok(())
    }

    /// `None`: of a kind that nobody here knows.
    fn stream(&mut self, wish: &Value) -> io::Result<Option<Value>> {
        let (Some(session), Some(secret)) = (&mut self.session, &self.secret) else {
            return Ok(None);
        };
        let kind = wish.get("type").and_then(Value::int).unwrap_or_default();
        let mut answer = vec![("type".to_string(), int(kind))];
        match kind {
            SCREEN => {
                // the number has 64 bits, and comes with a sign or without
                let id = wish.get("streamConnectionID").and_then(Value::int);
                let key = video::key(secret, id.unwrap_or_default() as u64);
                let port = session.show(&key, self.phone)?;
                answer.push(("dataPort".into(), int(port)));
            }
            SOUND => {
                let [data, control] = session.ports.sound;
                answer.push(("dataPort".into(), int(data)));
                answer.push(("controlPort".into(), int(control)));
                if wish.get("streamConnections").is_some() {
                    let port = |port: u16| dict([("streamConnectionKeyPort", int(port))]);
                    let both = dict([
                        ("streamConnectionTypeRTP", port(data)),
                        ("streamConnectionTypeRTCP", port(control)),
                    ]);
                    answer.push(("streamConnections".into(), both));
                }
            }
            REMOTE => answer.push(("streamID".into(), int(1))),
            _ => return Ok(None),
        }
        Ok(Some(Value::Dict(answer)))
    }

    /// Of some streams, or of everything.
    fn tear_down(&mut self, body: &[u8]) -> Answer {
        let wish = plist::read(body);
        match wish
            .as_ref()
            .and_then(|w| w.get("streams"))
            .and_then(Value::list)
        {
            None => self.session = None,
            Some(streams) => {
                let screen = |s: &Value| s.get("type") == Some(&int(SCREEN));
                if let Some(session) = self.session.as_mut().filter(|_| streams.iter().any(screen))
                {
                    session.picture = None;
                }
            }
        }
        Answer::empty(200)
    }
}

/// Why it ended, from whoever knew first, and the phone's connection to end with it.
#[derive(Clone, Default)]
struct Ending {
    why: Arc<Mutex<Option<String>>>,
    all: Stop,
}

impl Ending {
    fn set(&self, why: &str) {
        self.why
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert_with(|| why.into());
        self.all.end();
    }
}

/// A thread that ends with this.
pub struct Running {
    stop: Stop,
    thread: Option<JoinHandle<()>>,
}

impl Running {
    pub fn start(stop: Stop, run: impl FnOnce() + Send + 'static) -> io::Result<Self> {
        let thread = Some(thread::Builder::new().spawn(run)?);
        Ok(Running { stop, thread })
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.end();
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("a thread of AirPlay crashed");
        }
    }
}

/// A phone has the screen, until this is dropped.
struct Session {
    // the picture goes first
    picture: Option<Running>,
    side: Option<Running>,
    over: Ending,
    ports: Ports,
    shared: Arc<Shared>,
}

impl Session {
    fn new(shared: Arc<Shared>) -> Self {
        Session {
            picture: None,
            side: None,
            over: Ending::default(),
            ports: Ports::default(),
            shared,
        }
    }

    fn open(&mut self, wish: &Value, stream: &TcpStream, phone: SocketAddr) -> io::Result<()> {
        self.over.all.add(stream)?;
        let (address, ports) = (self.shared.address, self.shared.ports);
        let udp = |port| UdpSocket::bind((address, port));
        let clock = wish.get("timingPort").and_then(Value::int);
        let side = Side {
            phone: phone.ip(),
            clock: clock.and_then(|p| u16::try_from(p).ok()).filter(|p| *p > 0),
            events: TcpListener::bind((address, ports.events))?,
            timing: udp(ports.timing)?,
            sound: [udp(ports.sound[0])?, udp(ports.sound[1])?],
        };
        self.ports = Ports {
            events: side.events.local_addr()?.port(),
            timing: side.timing.local_addr()?.port(),
            sound: [
                side.sound[0].local_addr()?.port(),
                side.sound[1].local_addr()?.port(),
            ],
            ..ports
        };
        let (over, shared) = (self.over.clone(), self.shared.clone());
        // not the one of the phone's connection: that may go on without a session
        let stop = Stop::default();
        let until = stop.clone();
        self.side = Some(Running::start(stop, move || {
            if let Err(why) = side.run(&shared.guard, &until) {
                over.set(&why);
            }
        })?);
        Ok(())
    }

    /// Waits for the picture on the port that this gives. An earlier one ends.
    fn show(&mut self, key: &[u8; 32], phone: SocketAddr) -> io::Result<u16> {
        self.picture = None;
        let listener = TcpListener::bind((self.shared.address, self.shared.ports.picture))?;
        let port = listener.local_addr()?.port();
        let told = self.shared.clone();
        let tell = move |size| told.say(Event::Picture(size));
        let (display, trace) = (self.shared.display.clone(), self.shared.trace.clone());
        let stream = video::Stream::new(key, display, trace, tell);
        let (stop, over) = (Stop::default(), self.over.clone());
        let (until, look) = (stop.clone(), self.shared.trace.clone());
        self.picture = Some(Running::start(stop, move || {
            match stream.run(&listener, phone.ip(), &until) {
                Ok(()) => {}
                // the other side of our own end
                Err(_) if until.is_over() => {}
                Err(Over::User) => {
                    look.say(|| "Back was pressed".into());
                    over.all.end();
                }
                Err(Over::Broken(why)) => over.set(&why),
            }
        })?);
        Ok(port)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.picture = None;
        self.side = None;
        self.shared.busy.store(false, Ordering::Release);
        let why = self.over.why.lock();
        let why = why.unwrap_or_else(PoisonError::into_inner).take();
        let said = why.as_deref().unwrap_or("by the device or by Back");
        self.shared.trace.say(|| format!("mirroring over: {said}"));
        self.shared.say(Event::Over(why));
    }
}
