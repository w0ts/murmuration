//! ELRS Backpack: the goggles and an ExpressLRS radio talk over the goggles' own Wi-Fi, beside Network. The part `mods/backpack` does
//! that; this service starts it, shows how it goes, and has the user's rules for what the radio wants. See `plugins/BACKPACK.md`.

mod facts;
mod home;
mod program;
mod shown;
#[cfg(test)]
mod testing;
mod wishes;

use std::fs;
use std::io::Write;
use std::marker::PhantomData;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_air::Radio;
use tg_plugin::{Core, Info, Plugin, Result, Setting};
use tg_receivers::modules::installed;

use facts::Facts;
use home::Home;
use program::{Files, Next, Program};
use shown::Shown;
use wishes::{Allowed, OnChannel, Wish, Wishes};

const PHRASE: &str = "bind_phrase";
const HEAD: &str = "head_tracking";
const CHANNEL: &str = "channel";
const RECORD: &str = "record";
const ASK: &str = "Ask on screen";
const NOW: &str = "Change at once";
/// It is the wearer's choice, and this is what it can cost.
const AT_ONCE: &str = "At once: accidental change cuts flight video";
const NEVER: &str = "Do nothing";

const PROGRAM: &str = "mods/backpack/bin/backpack";
const BOOT: &str = "proc/sys/kernel/random/boot_id";
/// Network waits for our first word. At power-on nobody knows for a while what DJI's link has.
const SETTLES: Duration = Duration::from_secs(15);
const ENDS_NOW: Duration = Duration::from_secs(2);
const JUST_TYPED: Duration = Duration::from_secs(60);
/// The core restarts Network by itself only so often, and this wish came too soon.
const REFUSED: &str = "Automatic Network restart: once in 10 min";
/// In the log, to be counted.
const RESTARTS: &str = "Network restarts after ELRS Backpack";
const NOT_KNOWN_YET: &str = "DJI link not known";
/// What the user is told when the Wi-Fi is not as it was.
pub const RESTART: &str = "Goggles restart required";

/// Where it finds the goggles.
pub trait Place {
    /// `own`: the plugin's folder. The root folder of the system.
    fn root(own: &Path) -> PathBuf;
}

pub struct Goggles;

impl Place for Goggles {
    fn root(_: &Path) -> PathBuf {
        "/".into()
    }
}

pub struct Backpack<P = Goggles> {
    root: PathBuf,
    files: Files,
    program: Program,
    facts: Facts,
    wishes: Wishes,
    home: Home,
    /// What became of the radio's last wish.
    answer: String,
    started: Instant,
    /// It listens, or cannot: Network may start.
    settled: bool,
    /// The user has just typed another phrase: that is the one reason to restart Network without a press. Never after a drone or a
    /// fault: somebody may be using the Wi-Fi, and a fault would come again, round and round.
    retyped: Option<Instant>,
    asked_again: Option<Instant>,
    seen: Option<Shown>,
    /// That the word on arming cannot be passed on is in the log once.
    arm_failed: bool,
    place: PhantomData<P>,
}

/// `own`: `run/backpack`. What is in `run` goes into tinkerglass's report, so the phrase is not in there.
fn files<P: Place>(own: &Path) -> Files {
    let home = own.ancestors().nth(2).unwrap_or(own);
    Files {
        program: installed(&P::root(own), PROGRAM),
        run: own.into(),
        data: home.join("data/backpack"),
    }
}

fn allowed(core: &Core) -> Allowed {
    let channel = match core.setting(CHANNEL) {
        NOW => OnChannel::Now,
        NEVER => OnChannel::Never,
        _ => OnChannel::Ask,
    };
    Allowed {
        channel,
        record: core.is_on(RECORD),
    }
}

/// For the program, which reads it every second. Only the user may read it. Channel and recording are never its business.
fn hand_over(core: &Core, file: &Path) -> std::io::Result<()> {
    let phrase = core.setting(PHRASE).trim().replace(char::is_control, "");
    let head = u8::from(core.is_on(HEAD));
    let text = format!("head_tracking={head}\nanalog=Off\ncalls=1\nbind_phrase={phrase}\n");
    if let Some(folder) = file.parent() {
        let mut make = fs::DirBuilder::new();
        make.recursive(true).mode(0o700).create(folder)?;
    }
    let new = file.with_extension("new");
    tg_sys::spare::save(file, text.len(), || {
        // an old one may have other rights
        program::remove(&new).map_err(std::io::Error::other)?;
        let mut options = fs::OpenOptions::new();
        let mut out = options
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&new)?;
        out.write_all(text.as_bytes())?;
        fs::rename(&new, file)
    })
}

impl<P: Place> Backpack<P> {
    fn listen(&mut self, core: &mut Core) {
        let now = Instant::now();
        loop {
            match self.program.next() {
                Next::Nothing => break,
                Next::Ended => return core.fail(self.why_ended()),
                Next::Line(line) => {
                    if let Some((message, memory)) = self.facts.take(&line, now) {
                        let wish = self.wishes.take(message, now, memory, allowed(core));
                        self.pass_on(core, wish, now);
                    }
                }
            }
        }
        let due = self
            .wishes
            .due(now, allowed(core), self.facts.is_armed(now), || {
                Radio::look(&self.root)
            });
        self.pass_on(core, due, now);
        if let Some(said) = self.home.answer(now) {
            self.told(core, said);
        }
    }

    /// Without a phrase nothing is heard of an aircraft.
    fn say_armed(&mut self, core: &mut Core) {
        let done = if core.setting(PHRASE).trim().is_empty() {
            self.home.arm_ends()
        } else {
            self.home.arm(self.facts.arm)
        };
        if let Err(e) = &done {
            if !self.arm_failed {
                core.log(&format!("Arm state not passed on: {e}"));
            }
        }
        self.arm_failed = done.is_err();
    }

    /// Whether it was asked for: not while anything is in the air or a receiver runs.
    fn restart_network(&mut self, core: &mut Core, pressed: bool) -> bool {
        let is_free = matches!(Radio::look(&self.root), Radio::Free);
        if is_free {
            self.asked_again = Some(Instant::now());
            core.log(RESTARTS);
            core.again(pressed);
        }
        is_free
    }

    fn why_ended(&self) -> &'static str {
        match &*self.facts.said.value {
            "Already running" => "Already running",
            "Storage full" => "Storage full",
            _ => "Crashed",
        }
    }

    fn pass_on(&mut self, core: &mut Core, wish: Option<Wish>, now: Instant) {
        let failed = match &wish {
            None => return,
            Some(Wish::Refused(why)) => Err(why.clone()),
            Some(wish) => self.home.ask(wish, now),
        };
        if let Err(why) = failed {
            self.told(core, why);
        }
    }

    fn told(&mut self, core: &mut Core, said: String) {
        core.log(&said);
        self.answer = said;
    }

    /// The core lets Network start with the first status.
    fn show(&mut self, core: &mut Core) {
        let said = &self.facts.said;
        let is_open = said.value.is_empty() || said.detail == NOT_KNOWN_YET;
        self.settled |= !is_open || self.started.elapsed() >= SETTLES;
        let is_new = self.retyped.is_some_and(|at| at.elapsed() < JUST_TYPED);
        if is_new && said.is_behind_network() && self.restart_network(core, false) {
            self.retyped = None;
        }
        // the end comes now, or the core has refused
        if self.asked_again.is_some_and(|at| at.elapsed() < ENDS_NOW) {
            return;
        }
        let has_phrase = !core.setting(PHRASE).trim().is_empty();
        let mut new = shown::shown(&self.facts, has_phrase, &self.answer, Instant::now());
        if self.facts.listens {
            self.asked_again = None;
        } else if self.asked_again.is_some() && self.facts.said.is_behind_network() {
            // still here: the core has refused
            new.page.note = REFUSED.into();
        }
        if !self.settled || self.seen.as_ref() == Some(&new) {
            return;
        }
        if self.seen.as_ref().is_none_or(|s| s.text != new.text) {
            core.log(&format!("{} {}", new.text, new.detail));
        }
        core.status(new.tone, &new.text, &new.detail);
        core.page(new.page.clone());
        self.seen = Some(new);
    }
}

impl<P: Place> Plugin for Backpack<P> {
    fn info() -> Info {
        let channel = Setting::choice(CHANNEL, "Analog channel from radio", &[ASK, NOW, NEVER]);
        Info::new("ELRS Backpack", "ExpressLRS radio link, alongside Wi-Fi")
            .setting(Setting::secret(PHRASE, "Bind phrase").help("Same as ELRS radio"))
            .setting(
                Setting::switch(HEAD, "Head tracking", true)
                    .help("Controlled by radio switch")
                    .unsure("off"),
            )
            .setting(channel.help(AT_ONCE))
            .setting(Setting::switch(RECORD, "Recording from radio", true))
            .before_network()
            .clears()
            .tick(Duration::from_millis(200))
    }

    fn start(core: &mut Core) -> Result<Self> {
        let files = files::<P>(core.folder());
        if !files.program.exists() {
            return Err("ELRS Backpack not installed".into());
        }
        hand_over(core, &files.settings()).map_err(|e| {
            eprintln!("the program's settings: {e}");
            "Settings not saved"
        })?;
        let root = P::root(core.folder());
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        Ok(Backpack {
            home: Home::new(&root, boot.trim()),
            root,
            program: Program::start(files.clone())?,
            files,
            facts: Facts::default(),
            wishes: Wishes::default(),
            answer: String::new(),
            started: Instant::now(),
            settled: false,
            retyped: None,
            asked_again: None,
            seen: None,
            arm_failed: false,
            place: PhantomData,
        })
    }

    fn tick(&mut self, core: &mut Core) {
        self.listen(core);
        self.say_armed(core);
        self.show(core);
    }

    fn setting(&mut self, core: &mut Core, key: &str) {
        if key == PHRASE {
            self.retyped = Some(Instant::now());
        }
        if let Err(e) = hand_over(core, &self.files.settings()) {
            eprintln!("the program's settings: {e}");
            self.told(core, "Settings not saved".into());
        }
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        match row {
            "recenter" => self.program.recenter(),
            shown::RESTART_NETWORK if !self.facts.said.is_behind_network() => {}
            shown::RESTART_NETWORK if !self.restart_network(core, true) => {
                self.told(core, "Drone or receiver active".into());
            }
            _ => {}
        }
    }

    fn end(mut self) -> Result<()> {
        if let Err(e) = self.home.arm_ends() {
            eprintln!("the word on arming: {e}");
        }
        self.program.end().map_err(|why| {
            eprintln!("{why}");
            RESTART.into()
        })
    }

    fn clear(folder: &Path) -> Result<()> {
        Ok(files::<P>(folder).clear_up()?)
    }
}
