//! A closer look at a connection, to find out from a computer why a device does not get along with us. Off until somebody with
//! the cable switches it on (`tool.rs`), and gone with the power: it is in memory only. No codes, keys, names
//! or numbers of devices are in the log.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::Write;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::plist::{self, Value};
use crate::rtsp::Request;
use crate::tlv::{self, Tlv};

/// On the goggles. `on` in it is the switch; with the word `record` in it everything is recorded too.
pub const FOLDER: &str = "/tmp/tinkerglass-airplay";
const LOG_MAX: usize = 1 << 20;
const RECORDING_MAX: usize = 6 << 20;
/// Of each picture's connection.
const RECORDS_FOR: Duration = Duration::from_secs(5);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Devices ask for us again and again.
const SAYS_AGAIN: Duration = Duration::from_secs(10);
const LINE_MAX: usize = 1500;
const DEEP: u32 = 6;

/// Texts that say nothing about whose device it is.
const OPEN: [&str; 6] = [
    "timingProtocol",
    "osVersion",
    "osBuildVersion",
    "sourceVersion",
    "model",
    "type",
];

#[derive(Clone)]
pub struct Trace(Arc<Inner>);

struct Inner {
    folder: PathBuf,
    on: AtomicBool,
    connections: AtomicU32,
    now: Mutex<Now>,
}

#[derive(Default)]
struct Now {
    looked: Option<Instant>,
    switch: Option<String>,
    log: Option<Limited>,
    recording: Option<Limited>,
    /// Their place in here is their name in the log.
    devices: Vec<(IpAddr, Option<Instant>)>,
}

/// A file that does not grow for ever.
struct Limited {
    file: File,
    left: usize,
    begun: Instant,
}

/// What a recording is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Request = 1,
    Packet = 2,
}

impl Trace {
    pub fn new(folder: &Path) -> Self {
        let trace = Trace(Arc::new(Inner {
            folder: folder.into(),
            on: false.into(),
            connections: 0.into(),
            now: Mutex::default(),
        }));
        trace.look();
        trace
    }

    /// Whether somebody switched it on or off. Call it often.
    pub fn look(&self) {
        let mut now = self.now();
        if now.looked.is_some_and(|at| at.elapsed() < LOOKS_EVERY) {
            return;
        }
        now.looked = Some(Instant::now());
        let folder = &self.0.folder;
        let switch = fs::read_to_string(folder.join("on")).ok();
        let switch = switch.filter(|_| is_memory(folder));
        if switch == now.switch {
            return;
        }
        let records = switch.as_ref().is_some_and(|s| s.trim() == "record");
        let open = |wanted, name: &str, left| {
            let file = File::options()
                .create(true)
                .append(true)
                .open(folder.join(name));
            let begun = Instant::now();
            file.ok()
                .filter(|_| wanted)
                .map(|file| Limited { file, left, begun })
        };
        now.log = open(switch.is_some(), "log", LOG_MAX);
        now.recording = records
            .then(|| open(true, "recording", RECORDING_MAX))
            .flatten();
        now.switch = switch;
        self.0.on.store(now.log.is_some(), Ordering::Release);
        drop(now);
        let also = if records { ", with a recording" } else { "" };
        self.say(|| format!("AirPlay's log is on{also}"));
    }

    /// Without the time in between.
    #[cfg(test)]
    pub fn look_now(&self) {
        self.now().looked = None;
        self.look();
    }

    fn now(&self) -> std::sync::MutexGuard<'_, Now> {
        self.0.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn is_on(&self) -> bool {
        self.0.on.load(Ordering::Acquire)
    }

    /// `what` costs nothing while it is off.
    pub fn say(&self, what: impl FnOnce() -> String) {
        if !self.is_on() {
            return;
        }
        let what: String = what()
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .take(LINE_MAX)
            .collect();
        if let Some(log) = &mut self.now().log {
            let time = log.begun.elapsed().as_secs_f64();
            log.write(&[format!("{time:9.3} {what}\n").as_bytes()]);
        }
    }

    /// The same about one device again only after a while.
    pub fn seldom(&self, from: IpAddr, what: &str) {
        if !self.is_on() {
            return;
        }
        let number = self.device(from);
        let mut now = self.now();
        let said = &mut now.devices[number - 1].1;
        if said.is_none_or(|at| at.elapsed() > SAYS_AGAIN) {
            *said = Some(Instant::now());
            drop(now);
            self.say(|| format!("device {number} {what}"));
        }
    }

    /// Instead of its address.
    pub fn device(&self, address: IpAddr) -> usize {
        let devices = &mut self.now().devices;
        let known = devices.iter().position(|(a, _)| *a == address);
        known.map_or_else(
            || {
                devices.push((address, None));
                devices.len()
            },
            |at| at + 1,
        )
    }

    /// The number of a new connection.
    pub fn connection(&self) -> u32 {
        self.0.connections.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// `since`: when this picture's connection began.
    pub fn packet(&self, since: Instant, head: &[u8], body: &[u8]) {
        if since.elapsed() < RECORDS_FOR {
            self.record(Kind::Packet, head, body);
        }
    }

    /// Without what the pairing sends, and with other letters in the place of names.
    pub fn request(&self, request: &Request) {
        if !self.is_on() || self.now().recording.is_none() {
            return;
        }
        let body = match plist::read(&request.body) {
            _ if request.path.starts_with("/pair-") => vec![],
            Some(list) => plist::write(&hidden("", &list)),
            None => vec![0; request.body.len()],
        };
        let first = format!("{} {}", request.method, request.path);
        self.record(Kind::Request, first.as_bytes(), &body);
    }

    fn record(&self, kind: Kind, head: &[u8], body: &[u8]) {
        if !self.is_on() {
            return;
        }
        if let Some(recording) = &mut self.now().recording {
            let ms = recording.begun.elapsed().as_millis() as u32;
            let [ms, first, second] =
                [ms, head.len() as u32, body.len() as u32].map(u32::to_le_bytes);
            recording.write(&[&[kind as u8], &ms, &first, &second, head, body]);
        }
    }
}

impl Limited {
    /// Whole or not at all.
    fn write(&mut self, parts: &[&[u8]]) {
        let all = parts.concat();
        // nobody is there to be told, and the picture goes on
        if all.len() > self.left || self.file.write_all(&all).is_err() {
            self.left = 0;
        } else {
            self.left -= all.len();
        }
    }
}

/// Nothing of this may stay on the goggles.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn is_memory(folder: &Path) -> bool {
    const TMPFS: u64 = 0x0102_1994;
    rustix::fs::statfs(folder).is_ok_and(|s| s.f_type as u64 == TMPFS)
}

/// For the tests.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn is_memory(_: &Path) -> bool {
    true
}

fn is_open(key: &str) -> bool {
    OPEN.contains(&key)
}

/// As long as before.
fn hidden(key: &str, value: &Value) -> Value {
    match value {
        Value::Text(t) if !is_open(key) => Value::Text("x".repeat(t.chars().count())),
        Value::Data(d) => Value::Data(vec![0; d.len()]),
        Value::List(all) => Value::List(all.iter().map(|v| hidden(key, v)).collect()),
        Value::Dict(all) => {
            let all = all.iter().map(|(k, v)| (k.clone(), hidden(k, v)));
            Value::Dict(all.collect())
        }
        other => other.clone(),
    }
}

/// What a request or an answer has in it, for the log.
pub fn told(body: &[u8]) -> String {
    let Some(list) = plist::read(body) else {
        return match body.len() {
            0 => String::new(),
            long => format!(" ({long} bytes)"),
        };
    };
    let mut text = " ".to_string();
    tell(&mut text, "", &list, 0);
    text
}

fn tell(to: &mut String, key: &str, value: &Value, depth: u32) {
    if depth > DEEP || to.len() > LINE_MAX {
        return to.push_str("...");
    }
    // writing into a text does not fail
    let _ = match value {
        Value::Bool(b) => write!(to, "{b}"),
        Value::Int(n) if i32::try_from(*n).is_ok() => write!(to, "{n}"),
        Value::Int(_) => write!(to, "(large number)"),
        Value::Real(r) => write!(to, "{r}"),
        Value::Text(t) if is_open(key) => write!(to, "{t:?}"),
        Value::Text(t) => write!(to, "(text of {})", t.chars().count()),
        Value::Data(d) => write!(to, "({} bytes)", d.len()),
        Value::Other => write!(to, "?"),
        Value::List(all) => {
            to.push('[');
            for one in all {
                tell(to, key, one, depth + 1);
                to.push(' ');
            }
            write!(to, "]")
        }
        Value::Dict(all) => {
            to.push('{');
            for (name, one) in all {
                let _ = write!(to, "{name}: ");
                tell(to, name, one, depth + 1);
                to.push_str(", ");
            }
            write!(to, "}}")
        }
    };
}

/// Of a pairing's message only the step and the error.
pub fn step(body: &[u8]) -> String {
    let Some(all) = Tlv::read(body) else {
        return format!(" ({} bytes, not a pairing's message)", body.len());
    };
    let state = all.byte(tlv::STATE).map(|s| format!(" step {s}"));
    let error = all.byte(tlv::ERROR).map(|e| format!(" error {e}"));
    let once = all.get(tlv::FLAGS).map(|f| format!(" flags {f:?}"));
    [state, error, once].into_iter().flatten().collect()
}

/// Counts the pictures, and says once a second how they come.
pub struct Meter {
    trace: Trace,
    begun: Instant,
    since: Instant,
    last: Option<Instant>,
    all: u32,
    count: Count,
}

#[derive(Default)]
struct Count {
    pictures: u32,
    keys: u32,
    bytes: usize,
    signs: u32,
    gap: Duration,
    took: Duration,
}

impl Meter {
    pub fn new(trace: Trace) -> Self {
        let now = Instant::now();
        Meter {
            trace,
            begun: now,
            since: now,
            last: None,
            all: 0,
            count: Count::default(),
        }
    }

    /// `took`: until the display had it.
    pub fn picture(&mut self, bytes: usize, key: bool, took: Duration) {
        let now = Instant::now();
        if self.last.is_none() {
            let after = (now - self.begun).as_millis();
            self.trace
                .say(|| format!("first picture after {after} ms, {bytes} bytes, key: {key}"));
        }
        let gap = self.last.map_or(Duration::ZERO, |last| now - last);
        self.last = Some(now);
        self.all += 1;
        let c = &mut self.count;
        c.pictures += 1;
        c.keys += u32::from(key);
        c.bytes += bytes;
        c.gap = c.gap.max(gap);
        c.took = c.took.max(took);
        self.sum();
    }

    /// It sent something else: it is still there.
    pub fn sign(&mut self) {
        self.count.signs += 1;
        self.sum();
    }

    fn sum(&mut self) {
        let long = self.since.elapsed();
        if long < Duration::from_secs(1) {
            return;
        }
        let c = std::mem::take(&mut self.count);
        self.since = Instant::now();
        self.trace.say(|| {
            format!(
                "{} pictures in {:.1} s ({} key), {} KB, longest gap {} ms, display took up to {} ms, {} other packets",
                c.pictures,
                long.as_secs_f64(),
                c.keys,
                c.bytes / 1024,
                c.gap.as_millis(),
                c.took.as_millis(),
                c.signs
            )
        });
    }
}

impl Drop for Meter {
    fn drop(&mut self) {
        let (all, long) = (self.all, self.begun.elapsed().as_secs_f64());
        self.trace
            .say(|| format!("picture's connection over: {all} pictures in {long:.1} s"));
    }
}

/// A recording's parts, up to one that is cut off.
#[cfg(test)]
pub fn read_recording(mut from: &[u8]) -> Vec<(u8, Vec<u8>, Vec<u8>)> {
    let mut all = vec![];
    while let Some(start) = from.get(..13) {
        let long = |at: usize| u32::from_le_bytes(start[at..at + 4].try_into().unwrap()) as usize;
        let (head, body) = (long(5), long(9));
        let Some(rest) = from.get(13..13 + head + body) else {
            break;
        };
        all.push((start[0], rest[..head].into(), rest[head..].into()));
        from = &from[13 + head + body..];
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plist::{dict, int, text};
    use crate::testing::Folder;

    #[test]
    fn nothing_is_written_until_it_is_switched_on() {
        let folder = Folder::in_memory("trace");
        let trace = Trace::new(&folder.0);
        trace.say(|| panic!("asked while it is off"));
        assert!(!folder.0.join("log").exists());
        folder.put("on", "log\n");
        let trace = Trace::new(&folder.0);
        trace.say(|| "one\ntwo".into());
        trace.packet(Instant::now(), &[1], &[2]);
        let log = fs::read_to_string(folder.0.join("log")).unwrap();
        assert!(
            log.lines().count() == 2 && log.ends_with(" one two\n"),
            "{log}"
        );
        assert!(!folder.0.join("recording").exists());
    }

    #[test]
    #[cfg(target_os = "linux")]
    fn only_a_folder_in_memory_is_good() {
        assert!(is_memory(Path::new("/dev/shm")));
        for other in ["/proc", "/sys", "/nowhere"] {
            assert!(!is_memory(Path::new(other)), "{other}");
        }
    }

    #[test]
    fn whose_device_it_is_stays_out() {
        let wish = dict([
            ("name", text("Zoe's phone")),
            ("model", text("iPhone18,1")),
            ("macAddress", text("AA:BB")),
            ("ekey", Value::Data(vec![7; 72])),
            ("sessionID", int(i64::MAX)),
            ("et", int(32)),
            (
                "streams",
                Value::List(vec![dict([("clientID", text("me"))])]),
            ),
        ]);
        let told = told(&plist::write(&wish));
        let hidden = format!("{:?}", hidden("", &wish));
        for secret in ["Zoe", "AA:BB", "\"me\"", "9223372036854775807", "7, 7"] {
            assert!(!told.contains(secret), "{told}");
        }
        for secret in ["Zoe", "AA:BB", "\"me\"", "7, 7"] {
            assert!(!hidden.contains(secret), "{hidden}");
        }
        for open in ["iPhone18,1", "et: 32", "ekey: (72 bytes)", "clientID"] {
            assert!(told.contains(open), "{told}");
        }
    }

    #[test]
    fn a_full_file_stays_as_it_is() {
        let folder = Folder::in_memory("trace-full");
        folder.put("on", "record");
        let trace = Trace::new(&folder.0);
        let part = vec![1; RECORDING_MAX / 3];
        for _ in 0..9 {
            trace.packet(Instant::now(), &[], &part);
        }
        let recording = fs::read(folder.0.join("recording")).unwrap();
        assert_eq!(read_recording(&recording).len(), 2);
    }
}
