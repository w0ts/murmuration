//! The goggles as a computer's screen, over USB. This is the owner of PC Display's program: it starts it when a PC asks
//! or the user wants the waiting picture, and ends it when an aircraft needs the screen. The program itself talks to the PC.
//! How a PC's request comes here: `os/plugins/PCDISPLAY.md`. While nothing is shown and nothing is in the way it has no process
//! ([`Core::rest`]); each start looks at all that may be in the way anew.

mod request;
mod turn;

use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tg_plugin::{Core, Info, Page, Plugin, Result, Row, Tone};
use tg_screen::{Blocked, Guard};

pub use request::Request;
pub use tg_screen::Bridge;
use turn::Turn;

const NAME: &str = "PC display";
/// Which bridge fits (`OWNER_PAIR` in `mods/pcdisplay/bridge/owner.h`). The packing looks for this text in both programs.
pub const PAIR: &str = "tg-pcdisplay-pair=1";
/// The status while there may be no picture: a PC that asks is told the detail.
pub const NOT_NOW: &str = "Not available";
/// Nothing is shown.
pub const READY: &str = "Ready";
/// From the request until the program takes connections.
pub const STARTING: &str = "Starting";
const TICK: Duration = Duration::from_millis(200);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// Without anything to do before it rests: the next request often comes at once.
const RESTS_AFTER: Duration = Duration::from_secs(3);

/// Where things are. Only the tests have others than [`Goggles`].
pub struct Places {
    /// The system's folders are below it.
    pub root: PathBuf,
    pub bridge: Bridge,
}

pub trait Place {
    /// `own`: the plugin's folder.
    fn find(own: &Path) -> Places;
}

pub struct Goggles;

impl Place for Goggles {
    fn find(_: &Path) -> Places {
        Places {
            root: "/".into(),
            bridge: Bridge::goggles(),
        }
    }
}

pub struct PcDisplay<P = Goggles> {
    guard: Guard,
    turn: Turn,
    blocked: Blocked,
    /// The next look at what blocks it.
    looks: Instant,
    /// Why the last picture ended.
    why: Option<String>,
    /// What the user sees already.
    said: Option<Said>,
    /// Since when there is nothing to do.
    idle: Option<Instant>,
    place: PhantomData<P>,
}

/// Tone, text, detail; and the page.
type Said = (Tone, String, String, Page);

impl<P: Place> Plugin for PcDisplay<P> {
    fn info() -> Info {
        Info::new(NAME, "External display over USB").tick(TICK)
    }

    fn start(core: &mut Core) -> Result<Self> {
        let place = P::find(core.folder());
        if !place.bridge.program.exists() {
            return Err("PC Display not installed".into());
        }
        let guard = Guard::new(&place.root);
        let mut this = PcDisplay {
            blocked: Blocked::look(&guard, false),
            guard,
            turn: Turn::new(place.bridge),
            looks: Instant::now() + LOOKS_EVERY,
            why: None,
            said: None,
            idle: None,
            place: PhantomData,
        };
        this.show(core);
        Ok(this)
    }

    fn tick(&mut self, core: &mut Core) {
        self.go_on(core);
        if Instant::now() >= self.looks {
            self.look(core);
        }
        self.show(core);
        self.rest(core);
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        if let Some(counts) = self.blocked.pressed(&self.guard, row) {
            if counts {
                core.log("the user says that the aircraft is on the ground and disarmed");
            }
            self.look(core);
        } else if let Some(request) = Request::from_row(row) {
            self.look(core);
            if self.blocked.why.is_none() {
                self.why = None;
                self.turn.want(request);
                self.show(core);
                self.go_on(core);
                // who asked for it goes by "Starting": when its program cannot be started, too, the next tick says why
                return;
            }
        }
        self.show(core);
    }

    /// The core waits 4 s at most when it ends itself.
    fn stop(self) {
        self.turn.finish();
    }
}

impl<P: Place> PcDisplay<P> {
    fn go_on(&mut self, core: &mut Core) {
        if let Some(why) = self.turn.step(NAME) {
            core.log(&why);
            self.why = Some(why);
        }
    }

    /// What is in the way goes without a press, and the user's answer would be forgotten.
    fn rest(&mut self, core: &mut Core) {
        let busy = self.turn.has_screen() || self.blocked.why.is_some() || self.guard.has_answer();
        self.idle = (!busy).then(|| self.idle.unwrap_or_else(Instant::now));
        if self
            .idle
            .is_some_and(|since| since.elapsed() >= RESTS_AFTER)
        {
            core.rest();
        }
    }

    /// Ends the picture when there may be none.
    fn look(&mut self, core: &mut Core) {
        self.looks = Instant::now() + LOOKS_EVERY;
        // our own picture holds the screen's lock
        self.blocked = Blocked::look(&self.guard, self.turn.has_screen());
        if let (Some(why), true) = (&self.blocked.why, self.turn.is_wanted()) {
            core.log(&format!("the picture ends: {why}"));
            self.turn.end();
        }
    }

    fn show(&mut self, core: &mut Core) {
        let new = self.now();
        if self.said.as_ref() == Some(&new) {
            return;
        }
        core.status(new.0, &new.1, &new.2);
        core.page(new.3.clone());
        self.said = Some(new);
    }

    fn now(&self) -> Said {
        let (tone, text, detail) = self.status();
        let start = Row {
            id: Request::waiting().to_row(),
            label: "Start display".into(),
            help: "Full screen until Back. Then connect PC".into(),
            ..Row::default()
        };
        let start = (self.blocked.why.is_none() && !self.turn.has_screen()).then_some(start);
        let page = Page {
            note: self.blocked.note(),
            rows: self.blocked.row().into_iter().chain(start).collect(),
        };
        (tone, text, detail, page)
    }

    fn status(&self) -> (Tone, String, String) {
        let said = |tone, text: &str, detail: &str| (tone, text.to_string(), detail.to_string());
        if let Some(why) = &self.blocked.why {
            return said(self.blocked.tone(), NOT_NOW, why);
        }
        if self.turn.serves() {
            return said(Tone::Good, "PC connected", "");
        }
        if self.turn.waits() {
            return said(Tone::Good, "Waiting for PC", "Back: stop");
        }
        if self.turn.is_wanted() {
            return said(Tone::Warning, STARTING, "");
        }
        match &self.why {
            Some(why) => said(Tone::Warning, READY, why),
            None => said(Tone::Good, READY, "Connect on the PC, over USB"),
        }
    }
}
