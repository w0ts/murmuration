//! One TV shows the goggles' picture: getting in, asking for the screen, and the pictures until somebody has enough.

use std::io::{self, Write};
use std::net::{SocketAddrV4, TcpStream, UdpSocket};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rustix::net::sockopt;
use tg_sys::mdc::Media;
use tg_sys::tcp;

use super::client::{connect, Client};
use super::clock::{time_in, Clock, LEAD};
use super::even::Even;
use super::find::Tv;
use super::packet::{beat, Packer};
use super::source::{Came, Next, Source, CHANNEL};
use super::{pair, Fail};
use crate::codes::NO_CODE;
use crate::display::Size;
use crate::keyring::{hex, Keyring};
use crate::line::Line;
use crate::plist::{self, dict, int, text, Value};
use crate::random::random;
use crate::rtsp::Answer;
use crate::session::Running;
use crate::stop::Stop;
use crate::trace::{Meter, Trace};
use crate::video;

/// Long enough to look at the TV and type.
const TYPES_IN: Duration = Duration::from_secs(120);
const TURN: Duration = Duration::from_millis(200);
const STARTS_IN: Duration = Duration::from_secs(10);
const SAYS_EVERY: Duration = Duration::from_secs(2);
const BEATS_EVERY: Duration = Duration::from_secs(1);
/// Later it is no live picture any more.
const TAKES_IN: Duration = Duration::from_secs(4);
/// What waits in the system cannot be thrown away any more, and all behind it is as late. The system takes up to twice as much: a few
/// pictures of 56 kB. Less holds up the largest view where the way there and back is long: simulated with 18 Mbit/s and 60 ms, 96 kB
/// brought 196 of 243 pictures, 222 ms old, and this 238, 56 ms old.
const ON_ITS_WAY_MAX: usize = 128 << 10;
/// For the log: when all is well, and when pictures were left out or late.
const TELLS_EVERY: Duration = Duration::from_secs(30);
const TELLS_TROUBLE: Duration = Duration::from_secs(10);
const SCREEN: i32 = 110;
/// As another program says it, which works with an Apple TV.
const VERSION: &str = "980.71.1";
const BUILD: &str = "13F69";

pub const BY_OTHERS: u64 = 1 << 26 | 1 << 51;
const ENCRYPTED: u64 = 1 << 48;
const OWN_TIME: u64 = 1 << 41;
const OWN_TIME_SINCE: [u32; 3] = [354, 54, 6];

const SHOWS_CODE: i128 = 1 << 3 | 1 << 9;
const HAS_PASSWORD: i128 = 1 << 7;

pub enum Event {
    Log(String),
    /// The TV shows a code, or it is over with that.
    Code(bool),
    Showing(Size),
    /// With the reason when the user did not end it.
    Over(Option<Fail>),
}

/// Who gets the pictures.
#[derive(Clone, Copy, PartialEq)]
pub enum To {
    /// As a TV wants it: some let everybody in, others ask for a code.
    ItsWay,
    /// Nobody but the one whose key we have. When we have none: the first one that proves to know the code.
    TheKnown,
    /// One more, with a code.
    OneMore,
}

pub struct Job {
    pub tv: Tv,
    /// The goggles'.
    pub name: String,
    pub ring: Arc<Keyring>,
    pub media: Arc<dyn Media>,
    /// Other than [`To::ItsWay`]: the pictures are made for this one alone, too.
    pub to: To,
    pub tell: Sender<Event>,
    pub trace: Trace,
}

/// Runs until this is dropped, or [`Event::Over`].
pub struct Cast {
    pub tv: Tv,
    codes: Sender<String>,
    _running: Running,
}

impl Cast {
    pub fn start(job: Job) -> io::Result<Self> {
        let (codes, typed) = mpsc::channel();
        let (stop, tv) = (Stop::default(), job.tv.clone());
        let run = Run {
            job,
            typed,
            stop: stop.clone(),
        };
        Ok(Cast {
            tv,
            codes,
            _running: Running::start(stop, move || run.run())?,
        })
    }

    pub fn code(&self, code: &str) {
        // it may be over by now
        let _ = self.codes.send(code.into());
    }
}

/// How the pictures went, for the log.
struct Sent {
    since: Instant,
    pictures: u32,
    /// The TV was to show them before they were on their way.
    late: u32,
    bytes: usize,
    /// The longest time from one to the next, and until the system had taken one.
    gap: Duration,
    took: Duration,
    last: Option<Instant>,
    /// Packets that were sent once more, before.
    again: u32,
    /// What the network had not carried yet of those before, whenever one was sent: all of it, the most, and how often it was known.
    held: usize,
    held_most: usize,
    held_known: usize,
}

impl Sent {
    fn new() -> Self {
        Sent {
            since: Instant::now(),
            pictures: 0,
            late: 0,
            bytes: 0,
            gap: Duration::ZERO,
            took: Duration::ZERO,
            last: None,
            again: 0,
            held: 0,
            held_most: 0,
            held_known: 0,
        }
    }

    /// `made`: when it came to us. `begun`: when the system began to take it.
    fn picture(&mut self, bytes: usize, made: Instant, begun: Instant) {
        let now = Instant::now();
        self.pictures += 1;
        self.late += u32::from(now.saturating_duration_since(made) > LEAD);
        self.bytes += bytes;
        self.gap = self.gap.max(self.last.map_or(Duration::ZERO, |l| now - l));
        self.took = self.took.max(now - begun);
        self.last = Some(now);
    }

    /// `held`: what the system still had of those before.
    fn was_held(&mut self, held: Option<usize>) {
        if let Some(held) = held {
            self.held += held;
            self.held_most = self.held_most.max(held);
            self.held_known += 1;
        }
    }

    fn is_due(&self, left_out: u32) -> bool {
        let is_well = self.late == 0 && left_out == 0;
        let every = if is_well { TELLS_EVERY } else { TELLS_TROUBLE };
        self.since.elapsed() >= every
    }

    /// One line, and it begins to count anew.
    fn told(&mut self, came: Came, way: Option<tcp::Way>) -> String {
        let again = way.map_or(self.again, |way| way.again);
        let new = Sent {
            last: self.last,
            again,
            ..Sent::new()
        };
        let old = std::mem::replace(self, new);
        let ms = |time: Duration| time.as_millis();
        let way = way.map_or("way unknown".into(), |way| {
            let more = way.again.saturating_sub(old.again);
            format!("way {} ms, {more} packets again", ms(way.takes))
        });
        let held = old.held.checked_div(old.held_known);
        let held = held.map_or("held unknown".into(), |mean| {
            format!("held {} kB, {} at most", mean / 1000, old.held_most / 1000)
        });
        format!(
            "video {:.1} s: {} made, {} sent, {} left out, {} late, {} kB; {way}; {held}; delay {} ms; longest gap {} ms made, {} ms sent; longest send {} ms",
            old.since.elapsed().as_secs_f32(),
            came.pictures,
            old.pictures,
            came.left_out,
            old.late,
            old.bytes / 1000,
            ms(LEAD),
            ms(came.gap),
            ms(old.gap),
            ms(old.took),
        )
    }
}

struct Run {
    job: Job,
    typed: Receiver<String>,
    stop: Stop,
}

/// A TV that let us in.
struct Inside {
    client: Client,
    shared: Vec<u8>,
}

/// What has to run beside the pictures.
struct Beside {
    all: Vec<Running>,
    /// The TV begins by itself.
    starts: bool,
}

/// Everything that runs beside the pictures. It ends from the top.
struct Session {
    /// Says goodbye to the TV when it ends.
    talk: Running,
    pictures: TcpStream,
    beside: Vec<Running>,
    /// The TV has enough.
    left: Stop,
}

impl Run {
    fn run(&self) {
        let done = match self.show(true) {
            // the TV knows its time but does not tell it
            Err(Fail::NoTime) => self.show(false),
            done => done,
        };
        let why = done.err().filter(|_| !self.stop.is_over());
        self.job.trace.say(|| match &why {
            Some(why) => format!("TV over: {why}"),
            None => "TV over: switched off".into(),
        });
        self.say(Event::Over(why));
    }

    /// The plugin may be gone already.
    fn say(&self, event: Event) {
        let _ = self.job.tell.send(event);
    }

    fn log(&self, what: &str) {
        self.job.trace.say(|| format!("TV {what}"));
        self.say(Event::Log(format!("the TV {what}")));
    }

    fn call(&self) -> Result<Client, Fail> {
        Client::connect(
            self.job.tv.address,
            &self.job.name,
            &self.stop,
            &self.job.trace,
        )
    }

    fn get_in(&self) -> Result<Inside, Fail> {
        let mut client = self.call()?;
        let info = client.get("/info")?.good()?.list();
        let flags = info.get("statusFlags").and_then(Value::int).unwrap_or(0);
        let called = [self.job.tv.id.as_str(), self.job.tv.name.as_str()];
        let was_paired = self.job.ring.has_called(&called);
        if self.job.ring.count() > 0 {
            match pair::again(&mut client, &self.job.ring) {
                Ok(shared) => return inside(client, shared),
                // it may have a new key, or be another one with its name
                Err(Fail::NotPaired) if self.job.to == To::TheKnown => return Err(Fail::Stranger),
                Err(Fail::NotPaired | Fail::Forgotten) => self.log("not paired yet"),
                Err(fail) => return Err(fail),
            }
        }
        drop(client);
        if flags & HAS_PASSWORD != 0 {
            return Err(Fail::Password);
        }
        let lets_everybody_in = flags & SHOWS_CODE == 0;
        if self.job.to != To::ItsWay && lets_everybody_in {
            return Err(Fail::AsksNoCode);
        }
        // one that only has the name of a paired one does not get the picture without a code
        if self.job.tv.features & ENCRYPTED != 0 && lets_everybody_in && !was_paired {
            match self.without_code() {
                Err(Fail::Refused(_) | Fail::Wrong | Fail::NotPaired) => {
                    self.log("does not let everybody in");
                }
                done => return done,
            }
        }
        let done = pair::with_code(&mut self.call()?, &self.job.ring, &called, || self.code());
        done.map_err(|fail| match fail {
            Fail::Refused(_) | Fail::NotPaired if was_paired => Fail::Changed,
            other => other,
        })?;
        self.log("paired");
        let mut client = self.call()?;
        let shared = pair::again(&mut client, &self.job.ring)?;
        inside(client, shared)
    }

    fn without_code(&self) -> Result<Inside, Fail> {
        let by_others = self.job.tv.features & BY_OTHERS != 0;
        let mut client = self.call()?;
        let shared = match pair::once(&mut client, by_others, NO_CODE) {
            // some take an empty one
            Err(Fail::Wrong) => {
                client = self.call()?;
                pair::once(&mut client, by_others, "")?
            }
            done => done?,
        };
        inside(client, shared)
    }

    fn code(&self) -> Result<String, Fail> {
        // one from before is not for this TV
        while self.typed.try_recv().is_ok() {}
        self.say(Event::Code(true));
        let end = Instant::now() + TYPES_IN;
        let code = loop {
            if self.stop.is_over() {
                break Err(Fail::Stopped);
            }
            if Instant::now() > end {
                break Err(Fail::NoCode);
            }
            match self.typed.recv_timeout(TURN) {
                Ok(code) => break Ok(code),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break Err(Fail::Stopped),
            }
        };
        self.say(Event::Code(false));
        code
    }

    /// `theirs`: in the TV's own time, if it has one.
    fn show(&self, theirs: bool) -> Result<(), Fail> {
        let Inside { mut client, shared } = self.get_in()?;
        let info = client.get("/info")?.good()?;
        let theirs = theirs && time_in(&info).is_some() && has_own_time(&self.job.tv, &info.list());
        self.log(if theirs {
            "asked, in its time"
        } else {
            "asked, in our time"
        });
        let id = u64::from_be_bytes(random()?) >> 2 | 1;
        let key = video::key(&shared, id);
        let clock = Clock::new();
        let uri = |id: u64| format!("rtsp://{}/{id}", self.job.tv.address);
        let whole = uri(id >> 1 | 1);
        let asked = self.ask(&mut client, &clock, theirs, &whole, &shared);
        let asked = asked.and_then(|beside| {
            let pictures = self.screen(&mut client, &uri(id), id)?;
            if !beside.starts {
                let from = [("Range", "npt=0-")];
                client.session("RECORD", &whole, &from, None)?.good()?;
            }
            Ok((beside.all, pictures))
        });
        let (beside, pictures) = match asked {
            Ok(asked) => asked,
            Err(fail) => {
                client.goodbye(&whole);
                return Err(fail);
            }
        };
        let left = Stop::default();
        let session = Session {
            talk: talk(client, whole, clock.clone(), left.clone())?,
            pictures,
            beside,
            left,
        };
        let done = self.pictures(&session, Packer::new(&key), &clock);
        drop(session.talk);
        drop(session.beside);
        done
    }

    /// For a session. Gives what has to run beside it.
    fn ask(
        &self,
        client: &mut Client,
        clock: &Clock,
        theirs: bool,
        uri: &str,
        shared: &[u8],
    ) -> Result<Beside, Fail> {
        let (mut beside, ours) = (vec![], client.address()?.ip());
        let mut wish = self.introduction()?;
        if theirs {
            let peer = dict([
                ("ID", text(&uuid()?)),
                ("Addresses", Value::List(vec![text(&ours.to_string())])),
                ("DeviceType", int(0)),
                ("SupportsClockPortMatchingOverride", Value::Bool(true)),
            ]);
            wish.push(("timingProtocol".into(), text("PTP")));
            wish.push(("timingPeerInfo".into(), peer.clone()));
            wish.push(("timingPeerList".into(), Value::List(vec![peer])));
        } else {
            let socket = UdpSocket::bind((ours, 0))?;
            wish.push(("timingProtocol".into(), text("NTP")));
            wish.push(("timingPort".into(), int(socket.local_addr()?.port())));
            beside.push(tell_time(socket, clock.clone(), self.job.tv.address)?);
        }
        let answer = client.session("SETUP", uri, &[], Some(&Value::Dict(wish)))?;
        let answer = answer.good()?;
        let list = answer.list();
        if theirs {
            let peer = list.get("timingPeerInfo");
            let id = peer.and_then(|p| p.get("ClockID")).and_then(Value::int);
            let id = id.filter(|id| *id != 0).ok_or(Fail::NoTime)?;
            // the number has 64 bits, and comes with a sign or without
            if !clock.follow(id as u64, &answer) {
                return Err(Fail::NoTime);
            }
        }
        if let Some(port) = port(&list, "eventPort") {
            beside.push(self.events(port, shared, clock.clone())?);
        }
        Ok(Beside {
            all: beside,
            starts: list.get("skipRecord") == Some(&Value::Bool(true)),
        })
    }

    fn introduction(&self) -> Result<Vec<(String, Value)>, Fail> {
        let device = &self.job.ring.device;
        let all = [
            ("deviceID", text(device)),
            ("macAddress", text(device)),
            ("sessionUUID", text(&uuid()?)),
            ("sourceVersion", text(VERSION)),
            ("osBuildVersion", text(BUILD)),
            ("model", text("Goggles3")),
            ("name", text(&self.job.name)),
            ("isScreenMirroringSession", Value::Bool(true)),
            ("updateSessionRequest", Value::Bool(false)),
        ];
        Ok(all.map(|(k, v)| (k.to_string(), v)).into())
    }

    /// Asks for the screen itself, and connects to it.
    fn screen(&self, client: &mut Client, uri: &str, id: u64) -> Result<TcpStream, Fail> {
        let times = ["SubSu", "BePxT", "AfPxT", "BefEn", "EmEnc"];
        let screen = dict([
            ("type", int(SCREEN)),
            ("streamConnectionID", int(id)),
            ("latencyMs", int(LEAD.as_millis() as i32)),
            (
                "timestampInfo",
                Value::List(times.map(|t| dict([("name", text(t))])).into()),
            ),
        ]);
        let wish = dict([("streams", Value::List(vec![screen]))]);
        let answer = client.session("SETUP", uri, &[], Some(&wish))?.good()?;
        let answer = answer.list();
        let streams = answer.get("streams").and_then(Value::list);
        let screen = streams.unwrap_or_default().iter();
        let screen = screen.filter(|s| s.get("type") == Some(&int(SCREEN)));
        let port = screen.filter_map(|s| port(s, "dataPort")).next();
        let stream = self.connect(port.ok_or(Fail::Nonsense)?)?;
        stream.set_write_timeout(Some(TAKES_IN))?;
        sockopt::set_socket_send_buffer_size(&stream, ON_ITS_WAY_MAX).map_err(io::Error::from)?;
        self.stop.add(&stream)?;
        Ok(stream)
    }

    fn connect(&self, port: u16) -> Result<TcpStream, Fail> {
        connect(
            SocketAddrV4::new(*self.job.tv.address.ip(), port),
            &self.stop,
        )
    }

    /// What the TV wants to tell. Each has to be answered.
    fn events(&self, port: u16, shared: &[u8], clock: Clock) -> Result<Running, Fail> {
        let (stream, stop) = (self.connect(port)?, Stop::default());
        stop.add(&stream)?;
        let mut line = Line::new(stream);
        line.encrypt_with(
            shared,
            b"Events-Salt",
            b"Events-Write-Encryption-Key",
            b"Events-Read-Encryption-Key",
        )?;
        let running = Running::start(stop, move || {
            while let Ok(Some(event)) = line.next() {
                if let Some(id) = plist::read(&event.body).and_then(|e| new_clock(&e)) {
                    clock.rename(id);
                }
                if line.send(&Answer::empty(200).write(&event)).is_err() {
                    return;
                }
            }
        })?;
        Ok(running)
    }

    fn pictures(&self, session: &Session, to: Packer, clock: &Clock) -> Result<(), Fail> {
        let source = Arc::new(Source::new(self.job.to != To::ItsWay));
        let mut sent = Sent::new();
        let done = self.send(session, to, clock, &source, &mut sent);
        // also of one that ended early
        self.tell(session, &source, &mut sent);
        done
    }

    fn tell(&self, session: &Session, source: &Source, sent: &mut Sent) {
        let told = sent.told(source.came_so_far(), tcp::way(&session.pictures));
        self.say(Event::Log(told));
    }

    fn send(
        &self,
        session: &Session,
        mut to: Packer,
        clock: &Clock,
        source: &Arc<Source>,
        sent: &mut Sent,
    ) -> Result<(), Fail> {
        let mut service = self.job.media.connect(source.clone()).map_err(Fail::Dji)?;
        service.receive(&CHANNEL).map_err(Fail::Dji)?;
        let (begun, mut last) = (Instant::now(), None::<Instant>);
        let mut screen = &session.pictures;
        // the Mac's program makes its pictures for this TV, when it can: they come as they are to be shown
        let mut even = (self.job.to == To::ItsWay).then(Even::default);
        let mut meter = Meter::new(self.job.trace.clone());
        while !self.stop.is_over() {
            if session.left.is_over() {
                return Err(Fail::Closed);
            }
            match source.next(TURN) {
                Next::Unit(unit) => {
                    let at = even.as_mut().map_or(unit.at, |even| even.time(unit.at));
                    let packets = to.pack(&unit, clock.stamp(at))?;
                    sent.was_held(tcp::held(screen));
                    let begun = Instant::now();
                    screen.write_all(&packets)?;
                    meter.picture(packets.len(), unit.key, begun.elapsed());
                    sent.picture(packets.len(), unit.at, begun);
                    if let (None, Some(size)) = (last, to.size) {
                        self.say(Event::Showing(size));
                        last = Some(Instant::now());
                    }
                }
                Next::Died => return Err(service.why().map_or(Fail::NoPicture, Fail::Dji)),
                Next::Nothing if last.is_none() && begun.elapsed() > STARTS_IN => {
                    return Err(Fail::NoPicture);
                }
                Next::Nothing => {}
            }
            if last.is_some_and(|l| l.elapsed() >= BEATS_EVERY) {
                screen.write_all(&beat())?;
                last = Some(Instant::now());
            }
            if sent.is_due(source.left_out_so_far()) {
                self.tell(session, source, sent);
            }
        }
        Ok(())
    }
}

fn inside(mut client: Client, shared: Vec<u8>) -> Result<Inside, Fail> {
    client.encrypt(&shared)?;
    Ok(Inside { client, shared })
}

/// Tells the TV every 2 s that we are there, and learns its time. At the end it says goodbye.
fn talk(mut client: Client, uri: String, clock: Clock, left: Stop) -> io::Result<Running> {
    let stop = Stop::default();
    let until = stop.clone();
    Running::start(stop, move || {
        while !until.is_over() {
            match client.session("POST", "/feedback", &[], None) {
                Ok(answer) => clock.hear(&answer),
                // while it owes us an answer: goodbye all the same
                Err(Fail::Stopped) => break,
                Err(_) => return left.end(),
            };
            let next = Instant::now() + SAYS_EVERY;
            while !until.is_over() && Instant::now() < next {
                thread::sleep(TURN / 2);
            }
        }
        client.goodbye(&uri);
    })
}

fn tell_time(socket: UdpSocket, clock: Clock, tv: SocketAddrV4) -> io::Result<Running> {
    let stop = Stop::default();
    let until = stop.clone();
    Running::start(stop, move || {
        if let Err(e) = clock.serve(&socket, (*tv.ip()).into(), &until) {
            eprintln!("telling the TV our time ended: {e}");
        }
    })
}

fn port(from: &Value, name: &str) -> Option<u16> {
    let port = u16::try_from(from.get(name)?.int()?).ok()?;
    (port > 0).then_some(port)
}

fn new_clock(event: &Value) -> Option<u64> {
    let is_it = event.get("type").and_then(Value::text) == Some("updateTimingPeerInfo");
    let id = event.get("value")?.get("ClockID")?.int()?;
    (is_it && id != 0).then_some(id as u64)
}

/// Some say so and do not: these are older.
fn has_own_time(tv: &Tv, info: &Value) -> bool {
    let version = info.get("sourceVersion").and_then(Value::text);
    let mut parts = version.unwrap_or_default().split('.');
    let mut part = || parts.next().map_or(Some(0), |p| p.parse::<u32>().ok());
    let version = [part(), part(), part()];
    let new = |[a, b, c]: [Option<u32>; 3]| Some([a?, b?, c?] >= OWN_TIME_SINCE);
    tv.features & OWN_TIME != 0 && new(version).unwrap_or(false)
}

fn uuid() -> io::Result<String> {
    let mut all: [u8; 16] = random()?;
    all[6] = all[6] & 0x0f | 0x40;
    all[8] = all[8] & 0x3f | 0x80;
    let all = hex(&all);
    let parts = [
        &all[..8],
        &all[8..12],
        &all[12..16],
        &all[16..20],
        &all[20..],
    ];
    Ok(parts.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_hears_of_trouble_soon_and_else_seldom() {
        let since = |seconds| Sent {
            since: Instant::now() - Duration::from_secs(seconds),
            ..Sent::new()
        };
        assert!(!since(9).is_due(1));
        assert!(since(10).is_due(1));
        assert!(!since(10).is_due(0) && !since(29).is_due(0));
        assert!(since(30).is_due(0));
        let late = Sent {
            late: 1,
            ..since(10)
        };
        assert!(late.is_due(0));
    }

    #[test]
    fn the_log_says_what_the_network_did_not_carry_yet() {
        let mut sent = Sent::new();
        assert!(sent
            .told(Came::default(), None)
            .contains("; held unknown; "));
        sent.was_held(Some(0));
        sent.was_held(None);
        sent.was_held(Some(56_000));
        let told = sent.told(Came::default(), None);
        assert!(told.contains("; held 28 kB, 56 at most; "), "{told}");
        // and it begins to count anew
        assert!(sent.told(Came::default(), None).contains("held unknown"));
    }
}
