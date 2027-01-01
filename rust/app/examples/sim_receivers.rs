//! Four made-up receivers for the simulator (mods/home/sim/run.sh). They obey run/radio/want and hold their locks as the real ones do,
//! with short waits.   sim_receivers <root> <boot id file>.   sim_receivers now: prints the line at= for run/radio/dji
//!
//! And they say the file dji.words (sim/run.sh) again and again, as DJI's user interface does. Files in <root>, each for once: crash:
//! the running one lets go by itself; leave: the user ends it in its own menu; tune: the user chooses R3 there. For good: refuse: none
//! can start, and says why; stuck, too: fpvOS says 1 s later in its status file that the goggles need a restart; late: the status comes
//! 2 s late; undated: a receiver from before at=; given_back: after a crash DJI's firmware is there at once; air: the id that a look hears;
//! says: one more line of the status, armed=0 or armed=1; no_screen: none gets the screen, though it runs and says so.
//! button: fpvOS takes the request to pair, and the air unit's button is pressed after so many ms.
//!
//! One with a picture also has the screen: it holds run/display/gui_hide, and core.display answers with gui_hidden, as on the goggles.
//!
//! What the real receivers make of these files is in C (radio_want.h, radio_obey.h, radio_rec.h); rust/disk and rust/home compare it.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::os::unix::process::parent_id;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use home_disk::{Place, PLACES};
use home_pages::notes::{field, of_boot};
use home_pages::scan::{cut, number};
use home_ui::contract::{FILE_GUI_HIDDEN, FILE_GUI_HIDE, PATH_RUN};
use home_ui::tg;

const STEP_MS: i32 = 50;
const START_MS: i32 = 1500;
const STOP_MS: i32 = 1200;
const LOOK_MS: i32 = 1000;
const SAY_MS: i32 = 1000;
const LATE_MS: i32 = 2000;
const DJI_SAYS_MS: i32 = 2000;
const STUCK_MS: i32 = 1000;
/// Twice a second, as the real one
const WRITE_STEPS: i32 = 10;
/// Channels that are no channels
const SCAN: &str = "scan";
const PROBE: &str = "probe";
/// Where there is a picture
const PICTURE: i32 = 5806;
/// And what the user turns to in the receiver's own menu
const TUNED: (&str, i32) = ("R3", 5732);
const HEARD: [i32; 40] = [
    5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725, 5733, 5752, 5771, 5790, 5809, 5828, 5847, 5866, 5705, 5685, 5665, 5645, 5885, 5905, 5925, 5945, 5740, 5760,
    5780, 5800, 5820, 5840, 5860, 5880, 5658, 5695, 5732, 5769, 5806, 5843, 5917, 5473,
];

/// A small file as text; `None`: missing, empty, or `cap` bytes and more
fn read(path: &Path, cap: u64) -> Option<String> {
    let text = home_pages::notes::read(path, cap - 1)?;
    let text = text.split('\0').next().unwrap_or_default();
    (!text.is_empty()).then(|| text.to_owned())
}

/// A value that is shorter than `cap`
fn short<'t>(text: &'t str, key: &str, cap: usize) -> Option<&'t str> {
    field(text, key).filter(|v| v.len() < cap)
}

fn count(text: &str) -> u32 {
    number(text).map_or(0, |(n, _)| n as u32)
}

/// Whole or not at all: who reads it never sees a part
fn replace(path: &Path, by: &str, text: &str) -> bool {
    fs::write(by, text).and_then(|()| fs::rename(by, path)).is_ok()
}

fn first_line(path: &Path) -> String {
    read(path, 64).unwrap_or_default().split('\n').next().unwrap_or_default().to_owned()
}

/// run/radio/want
struct Want {
    seq: u32,
    up: bool,
    source: String,
    channel: String,
    mhz: i32,
}

impl Want {
    /// `None`: nothing, a request of another start of the goggles, or not a whole one
    fn parse(text: &str, boot: &str) -> Option<Self> {
        let text = of_boot(text, boot)?;
        Some(Self {
            source: short(text, "source", 24).filter(|s| !s.is_empty())?.into(),
            seq: count(short(text, "seq", 16)?),
            up: !short(text, "up", 16)?.starts_with('0'),
            channel: short(text, "channel", 16)?.into(),
            // the last line: a file cut short has none
            mhz: number(short(text, "mhz", 16)?).map_or(0, |(n, _)| n as i32),
        })
    }

    fn load(path: &Path, boot: &str) -> Self {
        let none = || Self { seq: 0, up: false, source: "none".into(), channel: String::new(), mhz: 0 };
        read(path, 512).and_then(|text| Self::parse(&text, boot)).unwrap_or_else(none)
    }

    fn is_scan(&self) -> bool {
        self.channel == SCAN
    }

    fn is_look(&self) -> bool {
        self.channel == PROBE
    }
}

/// A receiver's part of recording, as radio_rec.h has it
#[derive(Default)]
struct Recorder {
    /// The request that was obeyed, or that is older than the picture
    served: u32,
    runs: bool,
    /// What the file says
    said: Option<bool>,
}

impl Recorder {
    /// True: press Record now
    fn round(&mut self, root: &Path, me: &str, runs: bool, on: bool) -> bool {
        let recording = root.join("run/radio/recording");
        if !runs {
            if self.said.is_some() {
                let _ = fs::remove_file(recording);
            }
            *self = Self { served: self.served, ..Self::default() };
            return false;
        }
        let boot = first_line(&root.join("boot_id"));
        if self.said != Some(on) {
            let text = format!("boot={boot}\nsource={me}\non={}\nsince={}\n", i32::from(on), tg::now());
            if replace(&recording, &format!("{}.tmp", recording.display()), &text) {
                self.said = Some(on);
            }
        }
        let asked = read(&root.join("run/radio/record"), 200).and_then(|text| {
            let text = of_boot(&text, &boot)?;
            let (seq, source) = (count(short(text, "seq", 16)?), short(text, "source", 24)?);
            // the last line
            let on = short(text, "on", 16)?.starts_with('1');
            (!source.is_empty()).then(|| (seq, source == me, on))
        });
        let is_first = !std::mem::replace(&mut self.runs, true);
        let Some((seq, is_me, wants)) = asked else { return false };
        let is_new = std::mem::replace(&mut self.served, seq) != seq;
        !is_first && is_new && is_me && wants != on
    }
}

/// What is in the air: a picture on R5 and something on F1; the rest is noise
fn level(mhz: i32, turn: i32) -> i32 {
    let noise = -96 + (mhz * 7 + turn * 5) % 5;
    [(PICTURE, -45), (5740, -66)].iter().fold(noise, |best, (at, dbm)| {
        let off = (mhz - at).abs();
        let dbm = dbm - off * 2;
        if off <= 20 && dbm > best {
            dbm + (turn + mhz) % 2
        } else {
            best
        }
    })
}

fn has_picture(mhz: i32) -> bool {
    (mhz - PICTURE).abs() <= 1
}

/// The whole file, with one more frequency
fn levels(step: i32) -> String {
    let count = HEARD.len() as i32;
    let mut text = String::new();
    for mhz in HEARD.iter().take(step as usize + 1) {
        let _ = writeln!(text, "{mhz} {} {}", level(*mhz, step / count), i32::from(has_picture(*mhz) && step >= count));
    }
    let _ = writeln!(text, "now {}", HEARD[(step % count) as usize]);
    text
}

struct Receiver {
    place: Place,
    /// It runs as long as it has its lock
    lock: Option<File>,
    /// The request that it knows
    served: u32,
    /// How long it has been starting or stopping, ms
    wait: i32,
    /// How long it has been putting DJI's firmware back after a crash
    back: i32,
    /// Until the next status; 0: none is to come
    say_in: i32,
}

impl Receiver {
    /// Its firmware is on the radio: a crash leaves that there
    fn note(&self) -> String {
        format!("{}/radio", self.place.dir)
    }
}

/// The screen that a receiver borrowed. In the real ones it is this file's lock, too, and whoever does not get it tries again
#[derive(Default)]
struct Lease {
    file: Option<File>,
}

impl Lease {
    fn path(root: &Path, name: &str) -> PathBuf {
        root.join(PATH_RUN.trim_start_matches('/')).join(name)
    }

    /// `wants`: one runs that shows a picture. The line is Analog's under Home: Up, Down and Right are the picture's
    fn round(&mut self, root: &Path, wants: bool) -> Result<(), String> {
        let (hide, hidden) = (Self::path(root, FILE_GUI_HIDE), Self::path(root, FILE_GUI_HIDDEN));
        if self.file.is_some() == wants {
            return Ok(());
        }
        if !wants {
            let _ = fs::remove_file(&hide);
            self.file = None;
            let _ = fs::remove_file(&hidden);
            return Ok(());
        }
        let of = |e: std::io::Error| format!("{}: {e}", hide.display());
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&hide).map_err(of)?;
        if file.try_lock().is_err() {
            return Ok(());
        }
        fs::write(&hide, format!("{} alpha=255 keys=108,103,105\n", std::process::id())).map_err(of)?;
        self.file = Some(file);
        fs::write(&hidden, "alpha=255\n").map_err(of)
    }
}

struct Field {
    root: PathBuf,
    lease: Lease,
    boot: String,
    all: Vec<Receiver>,
    /// How long one has listened for a known aircraft
    look_ms: i32,
    /// The running one is on R3
    is_tuned: bool,
    scanned: i32,
    /// fpvOS was asked to pair: so long until its button is pressed
    binds_ms: i32,
    /// Until fpvOS says so; 0: it does not
    stuck_in: i32,
    recorder: Recorder,
    /// DJI's recorder
    records: bool,
    /// Until DJI's state is said again
    dji_in: i32,
    more: String,
    is_dated: bool,
}

/// What happened in one of the files that count once
struct Events {
    crashed: bool,
    left: bool,
    tuned: bool,
}

impl Field {
    fn new(root: PathBuf, boot: &Path) -> Self {
        // DJI's own radio, switched off by Home, is in that list too: no receiver, and its note is not the simulator's
        let all = PLACES.into_iter().filter(|place| place.source != "dji_off");
        let all: Vec<_> = all.map(|place| Receiver { place, lock: None, served: 0, wait: 0, back: 0, say_in: 0 }).collect();
        for r in &all {
            let _ = fs::create_dir(root.join(r.place.dir));
        }
        let says = fs::read_to_string(root.join("says")).unwrap_or_default();
        Self {
            boot: first_line(boot),
            all,
            look_ms: 0,
            is_tuned: false,
            scanned: 0,
            binds_ms: 0,
            stuck_in: 0,
            recorder: Recorder::default(),
            records: false,
            dji_in: DJI_SAYS_MS,
            more: cut(says.split_inclusive('\n').next().unwrap_or_default(), 39).to_owned(),
            lease: Lease::default(),
            is_dated: !root.join("undated").exists(),
            root,
        }
    }

    fn has(&self, name: &str) -> bool {
        self.root.join(name).exists()
    }

    fn once(&self, name: &str) -> bool {
        fs::remove_file(self.root.join(name)).is_ok()
    }

    fn put(&self, name: &str, text: &str) {
        let _ = fs::write(self.root.join(name), text);
    }

    fn replace(&self, name: &str, text: &str) {
        let path = self.root.join(name);
        replace(&path, &format!("{}.tmp", path.display()), text);
    }

    /// What DJI's user interface says of its link, with the time as it is now
    fn dji_says(&self) {
        let Some(text) = read(&self.root.join("dji.words"), 512) else { return };
        let text = format!("{text}at={}\n", tg::since_power_on());
        if text.len() < 512 {
            replace(&self.root.join("run/radio/dji"), &self.root.join("dji.again").display().to_string(), &text);
        }
    }

    /// On R5 it has its picture, elsewhere none. Again and again, or it is an old word. fpvOS says it in its own way, and Home writes the
    /// status (rust/home/src/fpvos). That always has a time: with `undated` it says nothing here
    fn say_status(&self, want: &Want) {
        if want.source == "fpvos" {
            if self.is_dated {
                self.say_readings();
            }
            return;
        }
        let (channel, mhz) = if self.is_tuned { TUNED } else { (&*want.channel, want.mhz) };
        let is_near = has_picture(mhz);
        let (video, signal) = (i32::from(is_near), if is_near { 3 } else { 0 });
        let at = if self.is_dated { format!("at={}\n", tg::now()) } else { String::new() };
        let text = format!("source={}\nchannel={channel}\nmhz={mhz}\nvideo={video}\nsignal={signal}\n{}{at}", want.source, self.more);
        self.replace("run/radio/status", &text);
    }

    fn say_readings(&self) {
        let link = if self.binds_ms > 0 { "linked=0\npairing=1\nchannel=15\n".to_owned() } else { format!("linked=1\nquality=0\n{}", self.more) };
        let text = format!("{link}at={}\n", tg::now());
        self.replace("run/fpvos/readings", &text);
    }

    /// The file "button"
    fn pairs(&mut self, i: usize) {
        if self.binds_ms > 0 {
            self.binds_ms -= STEP_MS;
            if self.binds_ms <= 0 {
                self.all[i].say_in = STEP_MS;
            }
        }
        let Some(ms) = read(&self.root.join("button"), 16) else { return };
        if self.once("run/fpvos/pair") {
            self.binds_ms = count(&ms) as i32;
            self.all[i].say_in = STEP_MS;
        }
    }

    fn drop_status(&self) {
        self.once("run/radio/status");
    }

    /// It ended by itself, or the user ended it
    fn ends(&mut self, i: usize, by_user: bool) {
        if by_user || self.has("given_back") {
            self.once(&self.all[i].note());
        }
        if by_user {
            self.put("run/radio/left", self.all[i].place.source);
        }
        self.all[i].lock = None;
        self.drop_status();
        self.is_tuned = false;
    }

    /// Another channel, with the radio it has; and what it says of its picture
    fn goes_on(&mut self, i: usize, want: &Want, is_mine: bool, tuned: bool) {
        if is_mine && tuned {
            self.is_tuned = true;
            self.all[i].say_in = STEP_MS;
        }
        if is_mine && want.seq != self.all[i].served {
            self.all[i].served = want.seq;
            self.is_tuned = false;
            if !want.is_scan() {
                self.all[i].say_in = STEP_MS;
            }
        }
        if self.all[i].place.source == "fpvos" {
            self.pairs(i);
        }
        if self.all[i].say_in > 0 {
            self.all[i].say_in -= STEP_MS;
            if self.all[i].say_in <= 0 {
                self.say_status(want);
                self.all[i].say_in = SAY_MS;
            }
        }
    }

    fn refuses(&mut self, i: usize, want: &Want) {
        let source = self.all[i].place.source;
        self.put("run/radio/why", &format!("seq={}\nsource={source}\nwhy=The radio did not start\n", want.seq));
        self.all[i].served = want.seq;
        if source == "fpvos" && self.has("stuck") {
            self.stuck_in = STUCK_MS;
        }
    }

    /// Listens for 1 s, then it ends
    fn looks(&mut self, i: usize, want: &Want) {
        self.look_ms += STEP_MS;
        if self.look_ms < LOOK_MS {
            return;
        }
        // where it was told to listen
        let seen = read(&self.root.join("air"), 64).map(|id| {
            let id = id.split('\n').next().unwrap_or_default();
            format!("seen id={id} channel=CH 15 mhz={} dbm=-60 age_ms=80 state=free name=\n", want.mhz)
        });
        let end = if seen.is_some() { "ok" } else { "nothing" };
        let head = format!("boot={} seq={} source={}\n", self.boot, want.seq, want.source);
        self.put("run/radio/seen", &format!("{head}{}end={end} listened_ms=1000\n", seen.unwrap_or_default()));
        self.look_ms = 0;
        self.once(&self.all[i].note());
        self.all[i].lock = None;
    }

    fn starts(&mut self, i: usize, want: &Want) -> Result<(), String> {
        let path = self.root.join(self.all[i].place.dir).join(self.all[i].place.lock);
        let of = |why: String| format!("{}: {why}", path.display());
        let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).map_err(|e| of(e.to_string()))?;
        file.try_lock().map_err(|e| of(e.to_string()))?;
        self.all[i].lock = Some(file);
        self.put(&self.all[i].note(), &format!("{}\n", self.boot));
        self.all[i].served = want.seq;
        if !want.is_scan() && !want.is_look() {
            self.all[i].say_in = if self.has("late") { LATE_MS } else { STEP_MS };
        }
        Ok(())
    }

    /// One of the four, in one round
    fn step(&mut self, i: usize, want: &Want, is: &Events) -> Result<(), String> {
        let runs = self.all[i].lock.is_some();
        let is_mine = want.source == self.all[i].place.source;
        let is_start = is_mine && !runs && !want.up && want.seq != self.all[i].served;
        let is_stop = !is_mine && runs;
        if runs && (is.crashed || is.left) {
            self.ends(i, is.left);
            return Ok(());
        }
        if runs {
            self.goes_on(i, want, is_mine, is.tuned);
        }
        if is_start && self.has("refuse") {
            self.refuses(i, want);
            return Ok(());
        }
        if runs && is_mine && want.is_look() {
            self.looks(i, want);
            return Ok(());
        }
        if runs && is_mine && want.is_scan() {
            if self.scanned % WRITE_STEPS == WRITE_STEPS - 1 {
                self.replace("run/radio/levels", &levels(self.scanned));
            }
            self.scanned += 1;
        } else if runs {
            self.scanned = 0;
        }
        self.all[i].wait = if is_start || is_stop { self.all[i].wait + STEP_MS } else { 0 };
        if is_start && self.all[i].wait >= START_MS {
            self.starts(i, want)?;
        } else if is_stop && self.all[i].wait >= STOP_MS {
            self.all[i].lock = None;
            self.once(&self.all[i].note());
            self.drop_status();
        } else if !is_mine && !runs && self.has(&self.all[i].note()) {
            self.all[i].back += STEP_MS;
            if self.all[i].back >= STOP_MS {
                self.all[i].back = 0;
                self.once(&self.all[i].note());
                self.put("gave_back", self.all[i].place.source);
            }
        }
        Ok(())
    }

    fn round(&mut self) -> Result<(), String> {
        self.dji_in -= STEP_MS;
        if self.dji_in <= 0 {
            self.dji_says();
            self.dji_in = DJI_SAYS_MS;
        }
        let want = Want::load(&self.root.join("run/radio/want"), &self.boot);
        let me = self.all.iter().rev().find(|r| r.lock.is_some()).map(|r| r.place.source);
        self.records &= me.is_some();
        self.records ^= self.recorder.round(&self.root, me.unwrap_or_default(), me.is_some(), self.records);
        let once = |name| me.is_some() && self.once(name);
        let is = Events { crashed: once("crash"), left: once("leave"), tuned: once("tune") };
        for i in 0..self.all.len() {
            self.step(i, &want, &is)?;
        }
        // a scan and a look have no picture
        let shows =
            !self.has("no_screen") && self.all.iter().any(|r| r.lock.is_some() && !(want.source == r.place.source && (want.is_scan() || want.is_look())));
        self.lease.round(&self.root, shows)?;
        if self.stuck_in > 0 {
            self.stuck_in -= STEP_MS;
            if self.stuck_in <= 0 {
                let status = self.root.join("run/fpvos/status");
                replace(&status, &format!("{}.new", status.display()), "tone=red\nvalue=Radio not restored\ndetail=Restart the goggles\nshort=Failed\n");
            }
        }
        Ok(())
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (root, boot) = match &*args {
        [now] if now == "now" => {
            println!("at={}", tg::since_power_on());
            return ExitCode::SUCCESS;
        }
        [root, boot, ..] => (PathBuf::from(root), PathBuf::from(boot)),
        _ => return ExitCode::from(2),
    };
    let mut field = Field::new(root, &boot);
    let parent = parent_id();
    // ends with the simulator
    while parent_id() == parent {
        if let Err(why) = field.round() {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
        thread::sleep(Duration::from_millis(STEP_MS as u64));
    }
    ExitCode::SUCCESS
}
