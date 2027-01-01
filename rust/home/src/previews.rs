//! The small pictures of the recordings. `home_player --picture` makes them (home-player, preview.rs), one at a time, when nothing
//! else runs. They are in Home's own folder and not on the card: nothing is written next to a recording.

use std::ffi::OsString;
use std::fs;
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::rc::Rc;
use std::time::SystemTime;

use home_ui::redraw::mix;
use home_ui::{child, tg, Canvas};

use crate::clips::Clip;
use crate::kit::{self, Area};
use crate::readings::Heat;

/// The largest one, as in home-player's preview.rs
pub const W: usize = 328;
pub const H: usize = 185;
/// So many are kept, of all cards: 24 MB at most. The oldest go first
pub const MOST: usize = 200;
/// A file that was written to so shortly ago is still being recorded
const STILL_S: i64 = 10;
/// After "not now", and between two pictures
const PAUSE_MS: i64 = 30_000;
const BETWEEN_MS: i64 = 1_000;
/// One that is killed so often gets none before Home is started again
const TRIES: usize = 3;
/// What holds them back for so long is said on the page, too
const LASTS_MS: i64 = 10_000;
/// SIGKILL, on every Linux
const KILLED: i32 = 9;
/// What the program says of why it made none, at most
const WHY_MAX: u64 = 160;
const MAGIC: &[u8] = b"TGP1";
const HEAD: usize = 8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Small {
    /// There may be one later
    NotYet,
    /// The recording gives none
    None,
    There(Picture),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    /// RGB565, line by line
    pixels: Rc<[u16]>,
    /// A hash of all that: it is drawn again with each page
    made: u64,
}

impl Picture {
    fn new(w: usize, h: usize, pixels: Rc<[u16]>) -> Self {
        let made = pixels.iter().fold(mix(w as u64, h as u64), |made, p| mix(made, u64::from(*p)));
        Self { w, h, pixels, made }
    }

    /// The colour at x, y of a picture that is made w by h: between the four pixels around it, in steps of 1/256
    pub fn at(&self, x: i32, y: i32, w: i32, h: i32) -> u32 {
        if (w, h) == (self.w as i32, self.h as i32) {
            return rgb(self.pixels[y as usize * self.w + x as usize]);
        }
        let place = |to: i32, room: i32, n: usize| {
            let at = ((2 * to + 1) * n as i32 * 128 / room - 128).clamp(0, (n as i32 - 1) * 256);
            ((at >> 8) as usize, (at & 255) as u32)
        };
        let ((left, right), (top, down)) = (place(x, w, self.w), place(y, h, self.h));
        let pixel = |x: usize, y: usize| rgb(self.pixels[y.min(self.h - 1) * self.w + x.min(self.w - 1)]);
        let row = |y: usize| kit::between(pixel(left, y), pixel(left + 1, y), right);
        kit::between(row(top), row(top + 1), down)
    }

    /// It is made for a place of this size, or one line higher, as all are that are not wide: then no pixel of it is made anew, which takes
    /// four times as long as all the rest, at each press
    fn fits(&self, w: i32, h: i32) -> bool {
        let (pw, ph) = (self.w as i32, self.h as i32);
        pw <= w && ph <= h + 1 && (pw == w || ph >= h)
    }

    /// How large it is in a place of this size
    fn shown(&self, w: i32, h: i32) -> (i32, i32) {
        let (pw, ph) = (self.w as i32, self.h as i32);
        match () {
            () if self.fits(w, h) => (pw, ph.min(h)),
            () if pw * h > ph * w => (w, (w * ph / pw).max(1)),
            () => ((h * pw / ph).max(1), h),
        }
    }

    /// `None`: not so many pixels
    pub fn of(w: usize, h: usize, pixels: &[u16]) -> Option<Self> {
        (!pixels.is_empty() && pixels.len() == w * h).then(|| Self::new(w, h, pixels.into()))
    }

    /// As it is in a file, see [`Picture::parse`]
    pub fn bytes(&self) -> Vec<u8> {
        let side = |n: usize| u16::try_from(n).unwrap_or(u16::MAX).to_le_bytes();
        let pixels = self.pixels.iter().flat_map(|p| p.to_le_bytes());
        MAGIC.iter().copied().chain(side(self.w)).chain(side(self.h)).chain(pixels).collect()
    }

    /// A line of it
    pub(crate) fn line(&self, y: usize) -> &[u16] {
        &self.pixels[y * self.w..][..self.w]
    }

    /// Tells it apart from every other one, for [`Canvas::paint`]
    pub(crate) fn made(&self) -> u64 {
        self.made
    }

    /// A file, of so many pixels at most
    pub fn parse(b: &[u8], most: (usize, usize)) -> Option<Self> {
        let (head, body) = b.split_at_checked(HEAD)?;
        let side = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
        let (w, h) = (side(4), side(6));
        if !head.starts_with(MAGIC) || w > most.0 || h > most.1 || body.len() != w * h * 2 {
            return None;
        }
        let pixels: Rc<[u16]> = body.as_chunks().0.iter().copied().map(u16::from_le_bytes).collect();
        (!pixels.is_empty()).then(|| Self::new(w, h, pixels))
    }
}

fn rgb(p: u16) -> u32 {
    let (r, g, b) = (u32::from(p >> 11), u32::from(p >> 5 & 63), u32::from(p & 31));
    0xff00_0000 | (r << 3 | r >> 2) << 16 | (g << 2 | g >> 4) << 8 | b << 3 | b >> 2
}

impl Small {
    /// Nothing is seen below it in a place of this size
    pub fn hides(&self, w: i32, h: i32) -> bool {
        matches!(self, Small::There(p) if p.shown(w, h) == (w, h))
    }

    /// As large as fits, in its own shape; without one: an empty place
    pub fn draw(&self, c: &mut impl Canvas, b: Area) {
        if !self.hides(b.w, b.h) {
            c.rect(b.x, b.y, b.w, b.h, 8, kit::BACK);
        }
        let Small::There(p) = self else { return };
        let (w, h) = p.shown(b.w, b.h);
        // as it is made, without a line that is too much
        let (pw, ph) = if p.fits(b.w, b.h) { (p.w as i32, p.h as i32) } else { (w, h) };
        let (what, p) = (p.made, p.clone());
        c.paint(what, [b.x + (b.w - w) / 2, b.y + (b.h - h) / 2, w, h], Rc::new(move |x, y, _| p.at(x, y, pw, ph)));
    }
}

/// Where a recording's picture is. Another recording of the same name, or on another card, has another one
pub fn file(folder: &Path, clip: &Clip) -> PathBuf {
    let bytes = clip.name.as_os_str().as_bytes().iter().copied().chain([0]).chain(clip.when.to_le_bytes()).chain(clip.bytes.to_le_bytes());
    // FNV-1a: the same in every version of Home
    let sum = bytes.fold(0xcbf2_9ce4_8422_2325_u64, |sum, b| (sum ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    folder.join(format!("{sum:016x}.tgp"))
}

pub fn read(folder: &Path, clip: &Clip) -> Small {
    // a broken one is no better than one that cannot be had
    fs::read(file(folder, clip)).map_or(Small::NotYet, |b| parse(&b).unwrap_or(Small::None))
}

fn parse(b: &[u8]) -> Option<Small> {
    Picture::parse(b, (W, H)).map(Small::There)
}

/// With the recording
pub fn forget(folder: &Path, clip: &Clip) -> io::Result<()> {
    match fs::remove_file(file(folder, clip)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// All of them, when the goggles' storage is full: they can be made again. How many there were
pub fn give_up(folder: &Path) -> io::Result<usize> {
    let is_one = |entry: &fs::DirEntry| entry.path().extension().is_some_and(|end| end == "tgp");
    let count = match fs::read_dir(folder) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
        entries => entries?.flatten().filter(is_one).count(),
    };
    tidy(folder, 0).map(|()| count)
}

/// Keeps the newest `most`, and nothing that was left half made. Not while one is being made
pub fn tidy(folder: &Path, most: usize) -> io::Result<()> {
    let mut all: Vec<(SystemTime, PathBuf)> = Vec::new();
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        match path.extension().and_then(|end| end.to_str()) {
            Some("new") => fs::remove_file(&path)?,
            Some("tgp") => all.push((entry.metadata()?.modified()?, path)),
            _ => {}
        }
    }
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.iter().skip(most).try_for_each(|(_, path)| fs::remove_file(path))
}

/// What else runs. A picture is only made when nothing does
#[derive(Clone, Copy, Debug, Default)]
pub struct Quiet {
    /// Also one that starts or stops
    pub receiver: bool,
    /// A DJI aircraft is on, was lost, or nobody can tell
    pub aircraft: bool,
    /// A recording plays, or a video is being made of one
    pub playing: bool,
    /// A PC watches the screen, or another program shows its picture. Not one that only waits for somebody
    pub sharing: bool,
    pub heat: Heat,
    /// The goggles' storage: others need the rest
    pub full: bool,
    /// A key was just pressed, on a page where nobody waits for a picture
    pub keys: bool,
}

impl Quiet {
    pub fn is(&self) -> bool {
        self.why().is_none() && !self.keys
    }

    /// For the log and the page: what holds the pictures back for longer
    pub fn why(&self) -> Option<&'static str> {
        let all = [
            (self.receiver, "Receiver active"),
            (self.aircraft, "DJI drone may be active"),
            (self.playing, "Playback or export running"),
            (self.sharing, "Screen in use"),
            (self.heat == Heat::Hot, "High temperature"),
            (self.heat == Heat::Unknown, "Temperature unknown"),
            (self.full, "Storage almost full"),
        ];
        all.iter().find(|(is, _)| *is).map(|(_, why)| *why)
    }
}

/// Whose turn it is. Home starts the program, and tells it to end (SIGTERM) as soon as it is not quiet any more
#[derive(Debug, Default)]
pub struct Maker {
    not_before: i64,
    /// These goggles have no library for it
    never: bool,
    /// It was killed on these: for want of memory, most likely
    killed: Vec<PathBuf>,
}

impl Maker {
    /// `ms`: a clock that only goes on. `now`: the time of day in s. Which recording to make one of; the newest first
    pub fn next(&self, folder: &Path, clips: &[Clip], quiet: Quiet, ms: i64, now: i64) -> Option<usize> {
        if self.never || !quiet.is() || ms < self.not_before {
            return None;
        }
        // a lossless one is no video: the program cannot read it
        clips.iter().position(|c| c.parts == 0 && !(0..STILL_S).contains(&(now - c.when)) && self.may_be_tried(&file(folder, c)))
    }

    fn may_be_tried(&self, file: &Path) -> bool {
        !file.exists() && self.killed.iter().filter(|f| *f == file).count() < TRIES
    }

    /// The program has ended: its code, `None` for a signal
    pub fn ended(&mut self, code: Option<i32>, ms: i64) {
        const NEVER: i32 = 2;
        self.never |= code == Some(NEVER);
        self.not_before = ms + if matches!(code, Some(0 | 1)) { BETWEEN_MS } else { PAUSE_MS };
    }
}

/// What is there at this moment
pub struct Around<'a> {
    /// home_player
    pub program: &'a Path,
    pub card: &'a Path,
    /// Those that are seen
    pub clips: &'a [Clip],
    /// They are on the screen: only then they are in memory
    pub open: bool,
    pub quiet: Quiet,
    /// A clock that only goes on
    pub ms: i64,
    /// The time of day, s
    pub now: i64,
}

/// The pictures that are seen, and the program that makes them
#[derive(Debug, Default)]
pub struct Album {
    folder: PathBuf,
    /// In the list's order
    files: Vec<PathBuf>,
    pictures: Vec<Rc<Small>>,
    maker: Maker,
    /// Should Home end first, it ends by itself, after 20 s at most
    making: Option<(Child, PathBuf)>,
    /// What the log has of why there is none, until one is made: each reason once, whatever numbers are in it
    said: Vec<String>,
    /// What holds them back now, and since when
    waits: Option<(String, i64)>,
    /// The page says it
    tells: bool,
}

impl Album {
    /// `folder`: Home's own, for nothing else. What is in it too much goes
    pub fn new(folder: PathBuf) -> Self {
        // there is none before the first picture
        let _ = tidy(&folder, MOST);
        Self { folder, ..Self::default() }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// One for each of these, as step() last found them
    pub fn of(&self, clips: &[Clip]) -> Vec<Rc<Small>> {
        let one = |c| self.known(&file(&self.folder, c)).cloned().unwrap_or_else(|| Small::NotYet.into());
        clips.iter().map(one).collect()
    }

    fn known(&self, file: &Path) -> Option<&Rc<Small>> {
        self.files.iter().position(|f| f == file).map(|i| &self.pictures[i])
    }

    /// Whether it matters what else runs
    pub fn wants(&self, clips: &[Clip], ms: i64, now: i64) -> bool {
        self.making.is_some() || self.maker.next(&self.folder, clips, Quiet::default(), ms, now).is_some()
    }

    pub fn is_making(&self) -> bool {
        self.making.is_some()
    }

    /// Why there are none, when it lasts
    pub fn waits(&self) -> Option<&str> {
        self.waits.as_ref().filter(|_| self.tells).map(|(why, _)| why.as_str())
    }

    /// Some ten times a second. There is something new to see
    pub fn step(&mut self, a: &Around) -> bool {
        let new = self.make(a);
        // nothing is to come: all are there, or cannot be had
        if self.waits.is_some() && self.maker.next(&self.folder, a.clips, Quiet::default(), i64::MAX, a.now).is_none() {
            self.waits = None;
        }
        let tells = self.waits.as_ref().is_some_and(|(_, since)| a.ms - since >= LASTS_MS);
        new | (std::mem::replace(&mut self.tells, tells) != tells)
    }

    fn make(&mut self, a: &Around) -> bool {
        let goes_on = self.goes_on(a);
        if !a.open {
            (self.files, self.pictures) = (Vec::new(), Vec::new());
        }
        let new = a.open && self.look(a.clips);
        if goes_on || !a.open {
            return new;
        }
        if let Some(why) = a.quiet.why().filter(|_| self.wants(a.clips, a.ms, a.now)) {
            self.say(why, a.ms);
        }
        if let Some(i) = self.maker.next(&self.folder, a.clips, a.quiet, a.ms, a.now) {
            let start =
                fs::create_dir_all(&self.folder).and_then(|()| child::start(Command::new(a.program).args(arguments(a.card, &self.folder, &a.clips[i]))));
            match start {
                Ok(child) => self.making = Some((child, file(&self.folder, &a.clips[i]))),
                Err(why) => {
                    self.say(&format!("Start failed: {why}"), a.ms);
                    self.maker.ended(None, a.ms);
                }
            }
        }
        new
    }

    fn say(&mut self, why: &str, ms: i64) {
        let of = |why: &str| why.chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        let reason = of(why);
        let since = self.waits.take().filter(|(was, _)| of(was) == reason).map_or(ms, |(_, since)| since);
        self.waits = Some((why.into(), since));
        if !self.said.contains(&reason) {
            tg::log('I', &format!("no small pictures now: {why}"));
            self.said.push(reason);
        }
    }

    /// Told to end, not killed: it takes away the file that it began. Again each time, for it may only just have started
    fn goes_on(&mut self, a: &Around) -> bool {
        let Some((making, _)) = &mut self.making else { return false };
        let is_told = !a.open || !a.quiet.is();
        if is_told {
            child::end(making);
        }
        let (code, signal) = match making.try_wait() {
            Ok(None) => return true,
            Ok(Some(status)) => (status.code(), status.signal()),
            Err(_) => (None, None),
        };
        let why = told(making);
        match code {
            Some(0) => (self.said, self.waits) = (Vec::new(), None),
            _ if is_told => {}
            _ if signal == Some(KILLED) => self.say("Stopped: low memory", a.ms),
            _ if why.is_empty() => self.say(&format!("Stopped: error {}", code.map_or("a signal".into(), |code| code.to_string())), a.ms),
            _ => self.say(&why, a.ms),
        }
        if let Some((_, file)) = self.making.take().filter(|_| signal == Some(KILLED)) {
            // what it began says that there is none to be had, which is right only when the recording made it crash
            let _ = fs::remove_file(&file);
            self.maker.killed.push(file);
        }
        if code == Some(0) {
            let _ = tidy(&self.folder, MOST); // again after the next one
        }
        self.maker.ended(code, a.ms);
        false
    }

    fn look(&mut self, clips: &[Clip]) -> bool {
        let files: Vec<PathBuf> = clips.iter().map(|c| file(&self.folder, c)).collect();
        let known = |f: &PathBuf| self.known(f).filter(|p| ***p != Small::NotYet).cloned();
        // what is there of one that is being made says that it cannot be had
        let is_made = |f: &PathBuf| self.making.as_ref().is_some_and(|(_, making)| making == f);
        let one = |(f, c): (&PathBuf, &Clip)| if is_made(f) { Small::NotYet.into() } else { known(f).unwrap_or_else(|| read(&self.folder, c).into()) };
        let pictures: Vec<_> = files.iter().zip(clips).map(one).collect();
        let new = pictures != self.pictures;
        (self.files, self.pictures) = (files, pictures);
        new
    }
}

/// The reason that the program gave. It has ended, and reading never waits
fn told(program: &mut Child) -> String {
    let mut text = Vec::new();
    if let Some(out) = program.stdout.take() {
        // what came before a fault counts
        let _ = out.take(WHY_MAX).read_to_end(&mut text);
    }
    String::from_utf8_lossy(&text).lines().next().unwrap_or_default().trim().to_string()
}

/// What the program is started with
pub fn arguments(card: &Path, folder: &Path, clip: &Clip) -> [OsString; 3] {
    ["--picture".into(), clip.file(card, 1).into(), file(folder, clip).into()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn clip(name: &str, when: i64) -> Clip {
        Clip { name: name.into(), when, bytes: 5, parts: 0 }
    }

    fn put(root: &Folder, clip: &Clip, w: u16, h: u16, body: &[u8], when: i64) {
        let name = file(Path::new(""), clip);
        root.put(name.to_str().unwrap(), [MAGIC, &w.to_le_bytes(), &h.to_le_bytes(), body].concat(), when);
    }

    /// What was drawn, the ground of a tile as `None`, and what each picture shows at its corner
    #[derive(Default)]
    struct Drawn(Vec<([i32; 4], Option<u32>)>);

    impl Canvas for Drawn {
        fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, _: i32, _: u32) {
            self.0.push(([x, y, w, h], None));
        }
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: home_ui::Edge, _: u32) {}
        fn text(&mut self, _: home_ui::Font, _: i32, _: i32, _: &str, _: u32) {}
        fn text_width(&mut self, _: home_ui::Font, _: &str) -> i32 {
            0
        }
        fn line_height(&mut self, _: home_ui::Font) -> i32 {
            0
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, area: [i32; 4], f: home_ui::Pixels) {
            self.0.push((area, Some(f(1, 0, 0))));
        }
    }

    /// The pixel at (1, 0) is white, its neighbours are black
    fn drawn(w: usize, h: usize) -> Vec<([i32; 4], Option<u32>)> {
        let small = Small::There(Picture::new(w, h, (0..w * h).map(|i| if i == 1 { 0xffff } else { 0 }).collect()));
        let mut c = Drawn::default();
        small.draw(&mut c, crate::kit::area(90, 748, 328, 184));
        c.0
    }

    #[test]
    fn nothing_below_a_picture_that_hides_it() {
        let white = Some(0xffff_ffff);
        assert_eq!(drawn(328, 184), [([90, 748, 328, 184], white)]);
        // 4:3 is one line higher than its place: that line goes, and none of its pixels is made anew
        assert_eq!(drawn(246, 185), [([90, 748, 328, 184], None), ([131, 748, 246, 184], white)]);
        assert_eq!(drawn(328, 185), [([90, 748, 328, 184], white)]);
        // smaller ones are still made larger, in their own shape
        assert_eq!(drawn(164, 46)[1].0, [90, 794, 328, 92]);
    }

    #[test]
    fn a_picture() {
        let root = Folder::new("previews");
        let (a, b) = (clip("100MEDIA/A.MOV", 1), clip("100MEDIA/B.MOV", 1));
        assert_eq!(read(root.as_ref(), &a), Small::NotYet);
        put(&root, &a, 2, 1, &[1, 2, 3, 4], 5);
        assert_eq!(read(root.as_ref(), &a), Small::There(Picture::new(2, 1, [0x201, 0x403].into())));
        assert_eq!(read(root.as_ref(), &Clip { when: 2, ..a.clone() }), Small::NotYet);
        for (w, h, body) in [(0, 0, &[][..]), (2, 1, &[1, 2, 3]), (500, 1, &[0; 1000]), (0, 0, &[1])] {
            put(&root, &b, w, h, body, 5);
            assert_eq!(read(root.as_ref(), &b), Small::None);
        }
        root.put(file(Path::new(""), &b).to_str().unwrap(), "TGP", 5);
        assert_eq!(read(root.as_ref(), &b), Small::None);
        forget(root.as_ref(), &a).unwrap();
        forget(root.as_ref(), &a).unwrap();
        assert_eq!(read(root.as_ref(), &a), Small::NotYet);
    }

    #[test]
    fn whose_turn_it_is() {
        let root = Folder::new("turn");
        let clips = [clip("new.MOV", 995), Clip { parts: 2, ..clip("OpenOFDM/OFDM_1.cells", 9) }, clip("a.MOV", 8), clip("b.MOV", 7)];
        let mut maker = Maker::default();
        let next = |m: &Maker, quiet, ms, now| m.next(root.as_ref(), &clips, quiet, ms, now);
        let quiet = Quiet::default();
        assert_eq!(next(&maker, quiet, 0, 1000), Some(2));
        assert_eq!(next(&maker, quiet, 0, 1005), Some(0));
        assert_eq!(next(&maker, quiet, 0, 100), Some(0)); // the goggles' clock was wrong when it was recorded, or is now
        for busy in [
            Quiet { receiver: true, ..quiet },
            Quiet { aircraft: true, ..quiet },
            Quiet { playing: true, ..quiet },
            Quiet { sharing: true, ..quiet },
            Quiet { heat: Heat::Hot, ..quiet },
            Quiet { heat: Heat::Unknown, ..quiet },
            Quiet { full: true, ..quiet },
            Quiet { keys: true, ..quiet },
        ] {
            assert_eq!(next(&maker, busy, 0, 1000), None);
        }
        put(&root, &clips[2], 0, 0, &[], 5);
        maker.ended(Some(1), 100);
        assert_eq!((next(&maker, quiet, 1099, 1000), next(&maker, quiet, 1100, 1000)), (None, Some(3)));
        maker.ended(Some(3), 2000);
        assert_eq!((next(&maker, quiet, 31_999, 1000), next(&maker, quiet, 32_000, 1000)), (None, Some(3)));
        maker.ended(None, 40_000);
        assert_eq!(next(&maker, quiet, 50_000, 1000), None);
        maker.ended(Some(2), 60_000);
        assert_eq!(next(&maker, quiet, 1 << 40, 1000), None);
    }

    #[test]
    fn old_ones_go() {
        let root = Folder::new("tidy");
        let clips: Vec<_> = (0..5).map(|i| clip("A.MOV", i)).collect();
        for (c, when) in clips.iter().zip(10..) {
            put(&root, c, 0, 0, &[], when);
        }
        root.put("half.tgp.new", "x", 99);
        root.put("other", "x", 1);
        tidy(root.as_ref(), 2).unwrap();
        let left: Vec<_> = clips.iter().map(|c| file(root.as_ref(), c).exists()).collect();
        assert_eq!(left, [false, false, false, true, true]);
        assert!(!root.path("half.tgp.new").exists() && root.path("other").exists());
        assert!(tidy(&root.path("nowhere"), 2).is_err());
    }

    #[test]
    fn what_it_is_started_with() {
        let a = clip("100MEDIA/A.MOV", 1);
        let [what, from, to] = arguments(Path::new("/card/DCIM"), Path::new("/own"), &a);
        assert_eq!((what.to_str(), from.to_str()), (Some("--picture"), Some("/card/DCIM/100MEDIA/A.MOV")));
        assert_eq!(Path::new(&to), file(Path::new("/own"), &a));
    }

    /// Steps until `done` or five seconds are over; `ms` runs ten times as fast
    fn until(album: &mut Album, around: &mut Around, done: impl Fn(&Album) -> bool) {
        for _ in 0..500 {
            album.step(around);
            if done(album) {
                return;
            }
            around.ms += 100;
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("it takes too long");
    }

    #[test]
    fn one_after_the_other() {
        let root = Folder::new("album");
        let script = "#!/bin/sh\n[ $1 = --picture ] || exit 9\necho \"$2\" >>\"$0.log\"\ncase $2 in *SLOW*) trap 'rm \"$3\"; exit 3' TERM ;; esac\nprintf 'TGP1\\1\\0\\1\\0\\377\\377' >\"$3\"\ncase $2 in *SLOW*) while :; do sleep 0.05; done ;; esac\n";
        root.program("player", script);
        let (program, card) = (root.path("player"), root.path("card"));
        let clips = [clip("A.MOV", 9), clip("B.MOV", 8), clip("SLOW.MOV", 7)];
        let mut album = Album::new(root.path("own"));
        let mut around = Around { program: &program, card: &card, clips: &clips, open: false, quiet: Quiet::default(), ms: 0, now: 1000 };
        assert!(!album.step(&around) && album.making.is_none() && !root.path("own").exists());

        around.open = true;
        until(&mut album, &mut around, |a| a.making.is_some() && file(a.folder(), &clips[2]).exists());
        let white = Small::There(Picture::new(1, 1, [0xffff].into()));
        let is: Vec<_> = album.of(&clips).iter().map(|p| **p == white).collect();
        assert_eq!(is, [true, true, false]); // what is half made is not shown
        assert_eq!(*album.of(&[clip("X.MOV", 1)])[0], Small::NotYet);

        around.quiet.receiver = true;
        until(&mut album, &mut around, |a| a.making.is_none());
        assert!(!file(album.folder(), &clips[2]).exists() && file(album.folder(), &clips[0]).exists());
        let started = fs::read_to_string(root.path("player.log")).unwrap();
        assert_eq!(started.lines().filter_map(|l| l.rsplit('/').next()).collect::<Vec<_>>(), ["A.MOV", "B.MOV", "SLOW.MOV"]);
    }

    /// Out of memory: tried again, but not for ever, and the next one gets its turn
    #[test]
    fn killed() {
        let root = Folder::new("killed");
        root.program("player", "#!/bin/sh\necho \"$2\" >>\"$0.log\"\nprintf x >\"$3\"\ncase $2 in *LARGE*) kill -9 $$ ;; esac\n");
        let (program, card, clips) = (root.path("player"), root.path("card"), [clip("LARGE.MOV", 9), clip("B.MOV", 8)]);
        let mut album = Album::new(root.path("own"));
        let mut around = Around { program: &program, card: &card, clips: &clips, open: true, quiet: Quiet::default(), ms: 0, now: 1000 };
        for _ in 0..TRIES + 1 {
            until(&mut album, &mut around, |a| a.making.is_some());
            until(&mut album, &mut around, |a| a.making.is_none());
            around.ms += PAUSE_MS;
        }
        let started = fs::read_to_string(root.path("player.log")).unwrap();
        assert_eq!((started.matches("LARGE").count(), started.matches("B.MOV").count()), (TRIES, 1));
        assert_eq!(clips.each_ref().map(|c| file(album.folder(), c).exists()), [false, true]);
    }

    /// The log says why there is none: each reason once, until one is made
    #[test]
    fn why_there_is_none() {
        let root = Folder::new("why");
        let script = "#!/bin/sh\n[ -e \"$0.good\" ] && { printf x >\"$3\"; exit 0; }\necho x >>\"$0.log\"\necho \"Not enough memory: $(($(wc -l <\"$0.log\"))) MB are free\"\nexit 3\n";
        root.program("player", script);
        let (program, card, clips) = (root.path("player"), root.path("card"), [clip("A.MOV", 9)]);
        let mut album = Album::new(root.path("own"));
        let mut around =
            Around { program: &program, card: &card, clips: &clips, open: true, quiet: Quiet { heat: Heat::Hot, ..Quiet::default() }, ms: 0, now: 1000 };
        for _ in 0..3 {
            album.step(&around);
        }
        assert_eq!((&album.said[..], album.waits()), (&["High temperature".to_string()][..], None));
        around.ms += LASTS_MS;
        assert!(album.step(&around) && album.waits() == Some("High temperature") && !album.step(&around));
        assert_eq!(Quiet { heat: Heat::Unknown, ..Quiet::default() }.why(), Some("Temperature unknown"));
        around.quiet = Quiet { keys: true, ..Quiet::default() };
        album.step(&around);
        assert_eq!(album.said.len(), 1);
        around.quiet = Quiet::default();
        for _ in 0..2 {
            until(&mut album, &mut around, |a| a.making.is_some());
            until(&mut album, &mut around, |a| a.making.is_none());
            around.ms += PAUSE_MS;
        }
        assert_eq!(fs::read_to_string(root.path("player.log")).unwrap().len(), 4, "it was tried twice");
        assert_eq!(album.said, ["High temperature", "Not enough memory:  MB are free"]);
        // the next step starts the third try, which looks for this file
        root.put("player.good", "", 1);
        album.step(&around);
        assert_eq!(album.waits(), Some("Not enough memory: 2 MB are free"));
        until(&mut album, &mut around, |a| a.making.is_some());
        until(&mut album, &mut around, |a| a.making.is_none());
        assert!(album.said.is_empty() && album.waits().is_none() && file(album.folder(), &clips[0]).exists());
    }

    #[test]
    fn no_program() {
        let root = Folder::new("no-program");
        let (clips, nowhere) = ([clip("A.MOV", 9)], root.path("nowhere"));
        let mut album = Album::new(root.path("own"));
        let mut around = Around { program: &nowhere, card: &nowhere, clips: &clips, open: true, quiet: Quiet::default(), ms: 0, now: 1000 };
        album.step(&around);
        assert!(album.making.is_none() && *album.of(&clips)[0] == Small::NotYet && album.said.len() == 1);
        around.ms = PAUSE_MS - 1;
        assert_eq!(album.maker.next(&nowhere, &clips, around.quiet, around.ms, around.now), None);
    }

    #[test]
    fn made_larger_and_smaller() {
        let two = Picture::new(2, 1, [0xffff, 0].into());
        assert!(two.made != Picture::new(1, 2, [0xffff, 0].into()).made && two.made != Picture::new(2, 1, [0xffff, 1].into()).made);
        assert_eq!([0, 1].map(|x| two.at(x, 0, 2, 1)), [0xffff_ffff, 0xff00_0000]);
        let line: Vec<_> = (0..8).map(|x| two.at(x, 0, 8, 1) & 255).collect();
        assert!(line.is_sorted_by(|a, b| a >= b) && line[0] == 255 && line[7] == 0 && line[3] > 128 && line[4] < 128, "{line:?}");
        assert_eq!(two.at(0, 0, 1, 1) & 255, 127);
        assert_eq!([0xf800, 0x07e0, 0x001f].map(rgb), [0xffff_0000, 0xff00_ff00, 0xff00_00ff]);
    }
}
