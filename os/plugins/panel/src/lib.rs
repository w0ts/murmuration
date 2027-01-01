//! What the goggles' panel shows, read from the display controller without changing anything (the same reading as `tools/live`).

pub mod camera_share;
mod display;
pub mod flight;
pub mod jpeg;
mod picture;
mod still;
mod text;
pub mod video;
pub mod whole;

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use display::{copy, drawn, drawn_over, planes, shape, Kind, Plane, Registers, Screen, VIDEO};
use picture::Painter;

pub use picture::{Over, Picture, STRIP};
pub use still::Still;

/// Each way the picture has half the panel's points.
const SCALE: usize = 2;
/// The video alone, where the processor has little time for it.
const SCALE_UNDER: usize = 4;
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
    text::user(&mut || text::whole(&root.join("proc/display/status")).ok())
}

/// Whether the video on the panel is this program's. "No" is believed only when the display has said it twice.
pub fn has_video(root: &Path, program: u32) -> bool {
    text::is_user(program, &mut || {
        text::whole(&root.join("proc/display/status")).ok()
    })
}

/// Where the picture lies that is in the video's layer.
pub fn video_at(root: &Path) -> Option<u64> {
    let text = text::whole(&root.join("proc/display/plane")).ok()?;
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
    /// The same of what lies over the video.
    over: Seen,
}

/// For who reads it apart.
#[derive(Default)]
struct Seen {
    was: String,
    is_new: bool,
    read_at: Option<Instant>,
}

impl Seen {
    fn look(&mut self, now: String) -> bool {
        self.is_new |= now != self.was;
        self.was = now;
        self.is_new || self.read_at.is_none_or(|at| at.elapsed() >= ANYWAY)
    }

    fn read(&mut self) {
        (self.is_new, self.read_at) = (false, Some(Instant::now()));
    }
}

/// What lies over the video. Nothing of the video itself: a receiver may draw into the picture that is on the panel, and the display
/// does not know of that.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct News {
    /// It may be new.
    pub over: bool,
    /// The display says so. Else it is only looked at again after a while, see [`ANYWAY`].
    pub is_over_drawn: bool,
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
            over: Seen::default(),
        })
    }

    /// As [`Panel::is_drawn`], for what lies over the video.
    pub fn news(&mut self) -> News {
        let over = drawn_over(&self.text("plane").unwrap_or_default());
        News {
            over: self.over.look(over),
            is_over_drawn: self.over.is_new,
        }
    }

    /// The video alone, a quarter as wide and high as the panel. Black: there is none. `None`: it cannot be told apart.
    pub fn under(&mut self) -> io::Result<Option<Picture>> {
        let Some((under, _)) = self.apart()? else {
            return Ok(None);
        };
        let picture = self.painter.paint(&self.memory, &under, SCALE_UNDER)?;
        Ok(Some(picture))
    }

    /// All that lies over the video. `None`: it cannot be told apart.
    pub fn over(&mut self) -> io::Result<Option<Over>> {
        self.over.read();
        let Some((_, over)) = self.apart()? else {
            return Ok(None);
        };
        Ok(Some(self.painter.over(&self.memory, &over, SCALE)?))
    }

    fn apart(&mut self) -> io::Result<Option<(Screen, Screen)>> {
        let none = || io::Error::other("the display does not say its size");
        Ok(self.layers(None)?.ok_or_else(none)?.apart())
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
        text::whole(&self.proc.join(name))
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
