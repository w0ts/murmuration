//! What the goggles' panel shows, read from the display controller without changing anything (the same reading as `tools/live`).

mod display;
pub mod jpeg;
mod picture;
pub mod video;

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use display::{copy, drawn, planes, shape, Kind, Plane, Registers, Screen, VIDEO};
use picture::Painter;

pub use picture::{Picture, STRIP};

/// Each way the picture has half the panel's points.
const SCALE: usize = 2;
/// The finished picture comes 30 to 50 times a second. Without one for so long the layers are read.
const COPY_WAIT: Duration = Duration::from_millis(120);
const COPY_LOOK: Duration = Duration::from_millis(3);
/// The finished picture that comes first may have been begun before the change: so one more is read.
const AGAIN: u32 = 2;
/// Read also when nothing says that it was drawn: a program can draw where the display is reading.
const ANYWAY: Duration = Duration::from_secs(1);
const REGISTERS_FOR: Duration = Duration::from_secs(1);

/// The number of the program whose video is on the panel. `root`: `/` on the goggles.
pub fn video_user(root: &Path) -> Option<u32> {
    let status = fs::read_to_string(root.join("proc/display/status")).ok()?;
    display::video_user(&status)
}

/// Where the picture lies that is in the video's layer.
pub fn video_at(root: &Path) -> Option<u64> {
    let text = fs::read_to_string(root.join("proc/display/plane")).ok()?;
    let plane = planes(&text).into_iter().find(|p| p.id == VIDEO)?;
    Some(plane.at).filter(|at| *at != 0)
}

pub struct Panel {
    proc: PathBuf,
    memory: File,
    registers: Registers,
    shape: Vec<(u32, bool, usize, usize, String)>,
    registers_at: Option<Instant>,
    painter: Painter,
    /// What the controller said when it was last asked.
    was: String,
    owed: u32,
    read_at: Option<Instant>,
}

impl Panel {
    /// `root`: `/` on the goggles.
    pub fn open(root: &Path) -> io::Result<Self> {
        Ok(Self {
            proc: root.join("proc/display"),
            memory: File::open(root.join("dev/mem"))?,
            registers: Registers::default(),
            shape: vec![],
            registers_at: None,
            painter: Painter::default(),
            was: String::new(),
            owed: AGAIN,
            read_at: None,
        })
    }

    /// Whether there may be something new. It costs little: ask often, and read only then.
    pub fn is_drawn(&mut self) -> bool {
        let now = drawn(&self.text("plane").unwrap_or_default());
        if now != self.was {
            (self.was, self.owed) = (now, AGAIN);
        }
        self.owed > 0 || self.read_at.is_none_or(|at| at.elapsed() >= ANYWAY)
    }

    pub fn read(&mut self) -> io::Result<Picture> {
        (self.read_at, self.owed) = (Some(Instant::now()), self.owed.saturating_sub(1));
        let screen = match self.copied()? {
            Some(screen) => screen,
            None => self
                .layers(None)?
                .ok_or(io::Error::other("the display does not say its size"))?,
        };
        self.painter.paint(&self.memory, &screen, SCALE)
    }

    /// Only the video's layer, without all that lies over it. `Err`: there is none, or it changed meanwhile.
    pub fn video(&mut self) -> io::Result<Picture> {
        (self.read_at, self.owed) = (Some(Instant::now()), self.owed.saturating_sub(1));
        // never what was read before: the layer may have had another program's picture then
        self.registers_at = None;
        let none = || io::Error::other("no video layer");
        let is_video = |s: &Screen| matches!(&s.layers[..], [one] if one.kind == Kind::Video);
        let screen = self.layers(Some(VIDEO))?.filter(is_video);
        let picture = self
            .painter
            .paint(&self.memory, &screen.ok_or_else(none)?, SCALE)?;
        let is_same = shape(&self.planes(Some(VIDEO))?) == self.shape;
        is_same.then_some(picture).ok_or_else(none)
    }

    fn planes(&self, only: Option<u32>) -> io::Result<Vec<Plane>> {
        let mut all = planes(&self.text("plane")?);
        all.retain(|p| only.is_none_or(|id| p.id == id));
        Ok(all)
    }

    fn text(&self, name: &str) -> io::Result<String> {
        fs::read_to_string(self.proc.join(name))
    }

    /// The controller's own finished picture. The one whose number has passed is complete.
    fn copied(&self) -> io::Result<Option<Screen>> {
        let end = Instant::now() + COPY_WAIT;
        let mut last: Option<Plane> = None;
        while Instant::now() < end {
            let all = planes(&self.text("plane")?);
            let Some(now) = copy(&all) else {
                return Ok(None);
            };
            let passed = |l: &&Plane| now.count.is_some() && l.count != now.count;
            if let Some(done) = last.as_ref().filter(passed) {
                return Ok(done.screen());
            }
            if now.at != 0 && now.count.is_some() {
                last = Some(now.clone());
            }
            sleep(COPY_LOOK);
        }
        Ok(None)
    }

    fn layers(&mut self, only: Option<u32>) -> io::Result<Option<Screen>> {
        let all = self.planes(only)?;
        let new = shape(&all);
        let old = |at: Instant| at.elapsed() > REGISTERS_FOR;
        if new != self.shape || self.registers_at.is_none_or(old) {
            self.registers = Registers::read(&self.text("regcfg")?);
            self.shape = new;
            self.registers_at = Some(Instant::now());
        }
        // not every version has it
        let status = self.text("status").unwrap_or_default();
        Ok(self.registers.screen(&all, &status))
    }
}
