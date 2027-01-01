//! "Set clock": the time from the internet, only when it is pressed. Two addresses of one public service are asked, and both have to
//! say the same: one answer alone could be years off. The goggles have no resolver and a joined network gives them no way to the
//! internet, so the addresses are fixed and each gets a route of its own while it is asked. The time zone stays.
//!
//! The clock jumps, and some waits of the video use it: not while anything records, receives or flies.
//! From tinkerglass-mod-network (see NOTICE).

use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fs, io};

use tg_plugin::Row;
use tg_receivers::modules;

use crate::air::this_start;
use crate::run::{run, Done, Fault, Stop};
use crate::sntp::{self, Time};
use crate::system::{home, make_secrets_folder, secrets, System};
use crate::video::{self, Busy};

/// Beside the button.
const SERVER: &str = "time.cloudflare.com";
/// Its addresses for this.
pub const SERVERS: [SocketAddrV4; 2] = [
    SocketAddrV4::new(Ipv4Addr::new(162, 159, 200, 123), 123),
    SocketAddrV4::new(Ipv4Addr::new(162, 159, 200, 1), 123),
];
const APART_MS: i64 = 2000;

/// The row that is pressed.
pub const SET: &str = "clock.set";
/// The second of the last time, in the folder that no report takes along.
const LAST: &str = "clock";

/// tinkerglass' own program for it (tg_clock.h): it asks DJI's software, and reads the clock again.
const HUB: &str = "bin/tinkerglass_hub";
const CORE: &str = "core";
/// It gives up after 20 s by itself.
const HUB_ENDS: Duration = Duration::from_secs(25);
/// Its exit code: sent, and the clock shows something else.
const UNCONFIRMED: &str = "exit status: 4";

const RECORDING: &str = "run/radio/recording";
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const ASKS: &str = "Asking";
const OFFLINE: &str = "Not connected";
const NO_INTERNET: &str = "No internet";
const UNSURE: &str = "Time not certain";
const RECORDS: &str = "Recording active";
const ACTIVE: &str = "Drone or receiver active";
const UNKNOWN: &str = "DJI link not known";
const NOT_SET: &str = "Clock not set";
const NOT_CONFIRMED: &str = "Not confirmed";

/// How it ended: for the row, and more for the log.
struct End {
    is_set: bool,
    said: &'static str,
    log: String,
}

fn no(said: &'static str, log: impl Into<String>) -> End {
    End {
        is_set: false,
        said,
        log: log.into(),
    }
}

/// The network that is up.
#[derive(Clone)]
pub struct Way {
    pub interface: String,
    pub router: Option<Ipv4Addr>,
}

pub struct Clock {
    folder: PathBuf,
    last: Option<i64>,
    said: &'static str,
    asks: Option<Asks>,
}

/// The thread that asks. It ends with this, and takes its route along.
struct Asks {
    end: Receiver<End>,
    stop: Stop,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Asks {
    fn drop(&mut self) {
        self.stop.set();
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the clock's thread crashed");
        }
    }
}

impl Clock {
    /// `folder`: the plugin's own.
    pub fn new(folder: &Path) -> Self {
        let last = fs::read_to_string(secrets(folder).join(LAST));
        Clock {
            folder: folder.into(),
            last: last.ok().and_then(|text| text.trim().parse().ok()),
            said: "",
            asks: None,
        }
    }

    pub fn press(&mut self, root: PathBuf, way: Option<Way>, servers: [SocketAddrV4; 2]) {
        if self.asks.is_some() {
            return;
        }
        let Some(way) = way else {
            self.said = OFFLINE;
            return;
        };
        let stop = Stop::default();
        let system = System {
            root,
            folder: self.folder.clone(),
            name: String::new(),
            stop: stop.clone(),
        };
        let (tell, end) = mpsc::channel();
        let work = move || {
            if let Some(end) = ended(set(&system, &way, servers)) {
                // nobody listens any more: the plugin ends
                let _ = tell.send(end);
            }
        };
        match thread::Builder::new().spawn(work) {
            Ok(thread) => {
                let thread = Some(thread);
                (self.said, self.asks) = (ASKS, Some(Asks { end, stop, thread }));
            }
            Err(e) => {
                eprintln!("the clock's thread: {e}");
                self.said = NOT_SET;
            }
        }
    }

    /// How it ended, once, for the log.
    pub fn news(&mut self) -> Option<String> {
        let end = match self.asks.as_ref()?.end.try_recv() {
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => no(NOT_SET, "stopped"),
            Ok(end) => end,
        };
        (self.asks, self.said) = (None, end.said);
        if end.is_set {
            let now = seconds();
            self.last = Some(now);
            if let Err(e) = save(&self.folder, now) {
                eprintln!("the time of the last time: {e}");
            }
        }
        Some(format!("clock: {}", end.log))
    }

    /// To Home a row with a value only says something: the button has none.
    pub fn rows(&self) -> [Row; 3] {
        [
            Row {
                id: SET.into(),
                label: "Set clock".into(),
                help: "Time zone unchanged".into(),
                state: SERVER.into(),
                ..Row::default()
            },
            Row {
                id: "clock.now".into(),
                label: "Time".into(),
                value: shown(seconds()),
                ..Row::default()
            },
            Row {
                id: "clock.last".into(),
                label: "Last set".into(),
                state: self.said.into(),
                value: self.last.map_or("Never".into(), shown),
                ..Row::default()
            },
        ]
    }
}

/// The minute that [`Clock::rows`] shows.
pub fn minute() -> i64 {
    seconds() / 60
}

fn seconds() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |s| i64::try_from(s.as_secs()).unwrap_or(0))
}

/// On the goggles' own clock and in their zone.
fn shown(seconds: i64) -> String {
    let Some(t) = tg_sys::local_time(seconds) else {
        return "Unknown".into();
    };
    let month = usize::try_from(t.month - 1)
        .ok()
        .and_then(|m| MONTHS.get(m));
    let month = month.unwrap_or(&"");
    format!("{} {month} {} {:02}:{:02}", t.day, t.year, t.hour, t.minute)
}

fn save(folder: &Path, now: i64) -> io::Result<()> {
    let folder = secrets(folder);
    make_secrets_folder(&folder)?;
    let new = folder.join("clock.new");
    fs::write(&new, now.to_string())?;
    fs::rename(new, folder.join(LAST))
}

/// `None`: it was stopped.
fn ended(done: Done<End>) -> Option<End> {
    match done {
        Ok(end) => Some(end),
        Err(Fault::Stopped) => None,
        Err(Fault::Failed(_, log) | Fault::Ended(_, log) | Fault::Network(_, log)) => {
            Some(no(NOT_SET, log))
        }
    }
}

/// Why the clock must not jump now.
fn forbids(s: &System) -> Option<&'static str> {
    if records(s) {
        return Some(RECORDS);
    }
    video::busy(s).map(|busy| match busy {
        Busy::Active => ACTIVE,
        Busy::Unknown => UNKNOWN,
    })
}

/// A receiver's recording or DJI's own, of this start.
fn records(s: &System) -> bool {
    let text = fs::read_to_string(home(&s.folder).join(RECORDING)).unwrap_or_default();
    let has = |line: &str| text.lines().any(|l| l == line);
    has("on=1") && has(&format!("boot={}", this_start(&s.proc())))
}

fn set(s: &System, way: &Way, servers: [SocketAddrV4; 2]) -> Done<End> {
    if let Some(why) = forbids(s) {
        return Ok(no(why, why));
    }
    let Some(router) = way.router else {
        return Ok(no(NO_INTERNET, "the network names no router"));
    };
    let mut times: Vec<Time> = vec![];
    for server in servers {
        let asked = s.with_route(*server.ip(), router, &way.interface, || {
            sntp::ask(server, &s.stop)
        })?;
        match asked {
            Ok(time) => times.push(time),
            Err(Some(why)) => return Ok(no(UNSURE, format!("{SERVER}: {why}"))),
            // the other one is no use alone
            Err(None) if times.is_empty() => return Ok(no(NO_INTERNET, "no answer")),
            Err(None) => return Ok(no(UNSURE, "only one answer")),
        }
    }
    let [first, second] = times[..] else {
        return Ok(no(UNSURE, "not two answers"));
    };
    if first.apart(second) > APART_MS {
        let apart = first.apart(second);
        return Ok(no(UNSURE, format!("two answers, {apart} ms apart")));
    }
    // it may have begun meanwhile
    if let Some(why) = forbids(s) {
        return Ok(no(why, why));
    }
    // it takes some seconds: one that begins ends it, but for the last moment, when it has told the goggles
    let told = s
        .stop
        .or_when(|| forbids(s).is_some(), |stop| tell_hub(s, second, stop))?;
    Ok(told.unwrap_or_else(|| {
        let why = forbids(s).unwrap_or(NOT_SET);
        no(why, format!("{why}, while the goggles were told"))
    }))
}

fn hub(root: &Path) -> PathBuf {
    let modules = modules::running(root);
    let own = modules.into_iter().find(|(name, _)| name == CORE);
    let own = own.map(|(_, folder)| folder.join(HUB));
    own.filter(|file| file.exists())
        .unwrap_or_else(|| modules::installed(root, &format!("{CORE}/{HUB}")))
}

fn tell_hub(s: &System, time: Time, stop: &Stop) -> Done<End> {
    let mut hub = std::process::Command::new(hub(&s.root));
    hub.env_remove("LD_PRELOAD").arg("--set-clock");
    hub.args([time.utc.to_string(), "keep".into(), time.at.to_string()]);
    let done = run(&mut hub, HUB_ENDS, stop)?;
    Ok(match done {
        Ok(_) => End {
            is_set: true,
            said: "",
            log: format!("set from {SERVER}"),
        },
        Err(why) if why.starts_with(UNCONFIRMED) => no(NOT_CONFIRMED, why),
        Err(why) => no(NOT_SET, why),
    })
}
