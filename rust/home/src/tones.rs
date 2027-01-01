//! Brightness, contrast and colour of Analog's picture, a set for each of four cameras, in its data/analog/picture.conf. The
//! viewer reads the file when a picture starts; what changes after that it hears over a socket, at once. As Analog's tone.h
//! and dgram.h have them; tests/receivers_side.rs compares.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::Path;

use home_ui::tg;

use crate::keeper;
use crate::notes::{self, OnDisk};

pub const CONF: &str = "data/analog/picture.conf";
pub const SOCKET: &str = "run/analog/picture.sock";
pub const LABELS: [&str; 3] = ["Brightness", "Contrast", "Colour"];
pub const CAMERAS: usize = 4;
/// Each goes from -MOST to MOST
pub const MOST: i32 = 10;
/// Whoever writes the file has it meanwhile: Analog's own bar, too (forks/analog/adjust.c)
const LOCK: &str = "run/analog/picture.lock";
const MAGIC: u32 = 0x54;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tones {
    /// The one in use
    pub camera: usize,
    pub sets: [[i32; 3]; CAMERAS],
    /// Those of the drone that is on, in place of a camera's. They are not in this file: the drone keeps them (own_set.rs)
    pub own: Option<[i32; 3]>,
    /// Not saved: the file could not be read, and nobody writes over it
    pub is_unread: bool,
    pub known: Known,
}

/// What this program knows of the file: what differs from it was changed here. Two that show the same are the same, whatever that is
#[derive(Clone, Copy, Debug, Default)]
pub struct Known {
    camera: usize,
    sets: [[i32; 3]; CAMERAS],
    /// A change that is not in the file yet, because somebody else was writing
    waits: bool,
    /// What was in the file before the last save
    before: (usize, [[i32; 3]; CAMERAS]),
}

impl PartialEq for Known {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Known {}

/// Until it is dropped. Never waits: `WouldBlock`, when somebody else has it
pub(crate) fn lock(root: &Path) -> io::Result<File> {
    let path = root.join(LOCK);
    path.parent().map_or(Ok(()), fs::create_dir_all)?;
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    if tg::lock(&file) {
        Ok(file)
    } else {
        Err(io::ErrorKind::WouldBlock.into())
    }
}

fn within(v: i64) -> i32 {
    v.clamp((-MOST).into(), MOST.into()) as i32
}

/// N numbers with one space between, and nothing else on the line. One that is too large is as large as it can be
fn numbers<const N: usize>(text: &str) -> Option<[i64; N]> {
    let mut words = text.strip_suffix('\r').unwrap_or(text).split(' ');
    let mut out = [0; N];
    for to in &mut out {
        let word = words.next()?;
        let digits = word.strip_prefix('-').unwrap_or(word);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *to = word.parse().unwrap_or(if word.len() > digits.len() { i64::MIN } else { i64::MAX });
    }
    words.next().is_none().then_some(out)
}

/// A drone's own: "0 2 -1". `None`: not three of them, or one that is too large
pub fn three(text: &str) -> Option<[i32; 3]> {
    let all: [i64; 3] = numbers(text)?;
    all.iter().all(|v| v.abs() <= MOST.into()).then(|| all.map(within))
}

pub fn said([a, b, c]: [i32; 3]) -> String {
    format!("{a} {b} {c}")
}

impl Tones {
    /// Lines that make no sense are left out
    pub fn parse(text: &str) -> Self {
        let mut t = Self::default();
        for (key, value) in text.split('\n').filter_map(|l| l.split_once('=')) {
            if key == "camera" {
                let camera = numbers(value).and_then(|[n]| usize::try_from(n).ok()?.checked_sub(1));
                t.camera = camera.filter(|c| *c < CAMERAS).unwrap_or(t.camera);
            } else if let Some(set) = ["1", "2", "3", "4"].iter().position(|k| *k == key) {
                t.sets[set] = numbers(value).map_or(t.sets[set], |v: [i64; 3]| v.map(within));
            }
        }
        t
    }

    pub fn text(&self) -> String {
        let sets = (1..).zip(self.sets).map(|(i, [a, b, c])| format!("{i}={a} {b} {c}\n"));
        std::iter::once(format!("camera={}\n", self.camera + 1)).chain(sets).collect()
    }

    /// The set in use
    pub fn now(&self) -> [i32; 3] {
        self.own.unwrap_or(self.sets[self.camera % CAMERAS])
    }

    fn with(self, set: [i32; 3]) -> Self {
        if self.own.is_some() {
            return Self { own: Some(set), ..self };
        }
        let sets = std::array::from_fn(|i| if i == self.camera { set } else { self.sets[i] });
        Self { sets, ..self }
    }

    pub fn step(self, which: usize, by: i32) -> Self {
        let now = self.now();
        self.with(std::array::from_fn(|i| if i == which { within(i64::from(now[i]) + i64::from(by)) } else { now[i] }))
    }

    /// The next camera, round. A drone with its own has one
    pub fn turn(self, forward: bool) -> Self {
        if self.own.is_some() {
            return self;
        }
        let by = if forward { 1 } else { CAMERAS - 1 };
        Self { camera: (self.camera + by) % CAMERAS, ..self }
    }

    /// Of the camera in use
    pub fn reset(self) -> Self {
        self.with([0; 3])
    }

    /// The set in use, for the socket
    pub fn word(&self) -> u32 {
        let [bright, contrast, colour] = self.now().map(|v| u32::from(v as u8));
        MAGIC << 24 | colour << 16 | contrast << 8 | bright
    }

    pub(crate) fn on_disk(file: &Path) -> OnDisk {
        notes::on_disk(file, 255, |key| matches!(key, "camera" | "1" | "2" | "3" | "4"))
    }

    pub fn load(root: &Path) -> Self {
        let text = Self::on_disk(&root.join(CONF)).text();
        Self { is_unread: text.is_none(), ..Self::parse(&text.unwrap_or_default()).as_known() }
    }

    /// As it is now in the file; what waits to be written there is newer
    pub fn look_again(&self, root: &Path) -> Self {
        if self.known.waits {
            *self
        } else {
            Self { own: self.own, ..Self::load(root) }
        }
    }

    pub fn waits(&self) -> bool {
        self.known.waits
    }

    fn as_known(self) -> Self {
        Self { known: Known { camera: self.camera, sets: self.sets, waits: false, before: self.known.before }, ..self }
    }

    /// What was changed here, in what is in the file now
    fn over(&self, is: &Self) -> Self {
        let was = &self.known;
        let newer = |i: usize, k: usize| if self.sets[i][k] == was.sets[i][k] { is.sets[i][k] } else { self.sets[i][k] };
        let sets = std::array::from_fn(|i| std::array::from_fn(|k| newer(i, k)));
        Self { camera: if self.camera == was.camera { is.camera } else { self.camera }, sets, ..*self }
    }

    /// What was taken for saved is not: the next save writes it, too
    pub fn is_not_saved(&mut self) {
        (self.known.camera, self.known.sets) = self.known.before;
    }

    fn save(&mut self, root: &Path) -> io::Result<()> {
        let file = root.join(CONF);
        if self.is_unread {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // with one that is not written yet it is held: `WouldBlock`, too
        let lock = lock(root)?;
        let is = Self::on_disk(&file);
        notes::make_way(&file, &is)?;
        let is = Self::parse(&is.text().unwrap_or_default());
        let next = self.over(&is);
        keeper::store(&file, next.text(), Some(lock))?;
        *self = next.as_known();
        self.known.before = (is.camera, is.sets);
        Ok(())
    }

    /// To the file, then to the picture: one that starts now reads the file. A drone's own only to the picture. `WouldBlock`: somebody
    /// else is writing, and it waits; to be stored again
    pub fn store(&mut self, root: &Path) -> io::Result<()> {
        let saved = if self.own.is_some() && !self.known.waits { Ok(()) } else { self.save(root) };
        self.known.waits = saved.as_ref().is_err_and(|why| why.kind() == io::ErrorKind::WouldBlock);
        // nobody listens: there is no picture, and the next one reads the file
        let _ = self.tell(root);
        saved
    }

    /// Only to the picture: while a slider moves. Never waits
    pub fn tell(&self, root: &Path) -> io::Result<()> {
        let socket = UnixDatagram::unbound()?;
        socket.set_nonblocking(true)?;
        socket.send_to(&self.word().to_ne_bytes(), root.join(SOCKET))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn the_file() {
        let t = Tones::parse("camera=2\r\n1=1 1 1\n2=9 0 -99\n3=1  2 3\n4= 1 2 3\n5=1 1 1\n");
        assert_eq!(t, Tones { camera: 1, sets: [[1, 1, 1], [9, 0, -10], [0; 3], [0; 3]], ..Tones::default() });
        assert_eq!(Tones::parse(&t.text()), t);
        assert_eq!(Tones::parse("camera=9\ncamera=\n1=99999999999999999999 1 2 3\n1=1 2\n"), Tones::default());
        assert_eq!(Tones::parse("1=99999999999999999999 0 -99999999999999999999").sets[0], [10, 0, -10]);
    }

    #[test]
    fn steps() {
        let t = Tones { camera: 1, sets: [[1; 3], [9, 0, -10], [0; 3], [0; 3]], ..Tones::default() };
        let up = t.step(0, 1).step(0, 1).step(2, -1);
        assert_eq!(up.sets, [[1; 3], [10, 0, -10], [0; 3], [0; 3]]);
        assert_eq!((up.word(), up.reset().sets[1], up.reset().sets[0]), (0x54f6_000a, [0; 3], [1; 3]));
        assert_eq!((t.turn(true).camera, t.turn(false).turn(false).camera), (2, 3));
    }

    #[test]
    fn a_picture_hears_it() {
        let d = Folder::new("tones");
        for f in ["data/analog", "run/analog"] {
            fs::create_dir_all(d.path(f)).unwrap();
        }
        let (root, mut t) = (d.path(""), Tones::default().step(1, -3));
        t.store(&root).unwrap();
        let picture = UnixDatagram::bind(d.path(SOCKET)).unwrap();
        t.store(&root).unwrap();
        let mut heard = [0; 8];
        assert_eq!((picture.recv(&mut heard).unwrap(), &heard[..4]), (4, &t.word().to_ne_bytes()[..]));
        assert_eq!(Tones::load(&root), t);
        assert!(t.store(&d.path("nowhere")).is_err());
    }

    fn places(name: &str) -> (Folder, std::path::PathBuf) {
        let d = Folder::new(name);
        ["data/analog", "run/analog"].iter().for_each(|f| fs::create_dir_all(d.path(f)).unwrap());
        let root = d.path("");
        (d, root)
    }

    /// Analog's own bar, or a browser's change that came between
    #[test]
    fn a_change_of_somebody_else_stays() {
        let (d, root) = places("tones-two");
        fs::write(d.path(CONF), "camera=2\n1=4 0 0\n2=1 1 1\n3=2 2 2\n4=0 0 0\n").unwrap();
        let mut mine = Tones::load(&root);
        fs::write(d.path(CONF), "camera=2\n1=4 0 0\n2=1 1 5\n3=9 9 9\n4=0 0 0\n").unwrap();
        mine = mine.step(0, 1);
        mine.store(&root).unwrap();
        let both = "camera=2\n1=4 0 0\n2=2 1 5\n3=9 9 9\n4=0 0 0\n";
        assert_eq!((fs::read_to_string(d.path(CONF)).unwrap(), mine.text()), (both.into(), both.into()));
        // and what was written once is not changed again
        fs::write(d.path(CONF), both.replace("2=2 1 5", "2=-3 1 5")).unwrap();
        mine = mine.step(1, 1);
        mine.store(&root).unwrap();
        assert_eq!((mine.sets[1], Tones::load(&root)), ([-3, 2, 5], mine));
    }

    /// The thread told later that the storage did not take it (keeper.rs)
    #[test]
    fn what_was_not_saved_after_all_comes_with_the_next() {
        let (d, root) = places("tones-late");
        let mut t = Tones::load(&root).step(0, 3);
        t.store(&root).unwrap();
        fs::write(d.path(CONF), "camera=1\n1=0 0 0\n2=0 0 7\n3=0 0 0\n4=0 0 0\n").unwrap();
        t.is_not_saved();
        t = t.step(1, 2);
        t.store(&root).unwrap();
        assert_eq!(fs::read_to_string(d.path(CONF)).unwrap(), "camera=1\n1=3 2 0\n2=0 0 7\n3=0 0 0\n4=0 0 0\n");
    }

    #[test]
    fn it_does_not_wait_for_the_lock() {
        let (d, root) = places("tones-lock");
        let mut t = Tones::load(&root).step(0, 3);
        let held = fs::File::create(d.path("run/analog/picture.lock")).unwrap();
        assert!(home_ui::tg::lock(&held));
        let at = std::time::Instant::now();
        assert_eq!(t.store(&root).unwrap_err().kind(), io::ErrorKind::WouldBlock);
        assert!(at.elapsed().as_millis() < 100 && !d.path(CONF).exists());
        // it is not forgotten when the page is opened again, nor when a drone brings its own
        assert_eq!((t.waits(), t.look_again(&root).now()), (true, [3, 0, 0]));
        let mut own = Tones { own: Some([7, 0, 0]), ..t };
        drop(held);
        own.store(&root).unwrap();
        assert_eq!((own.waits(), own.now(), Tones::load(&root).sets[0]), (false, [7, 0, 0], [3, 0, 0]));
        // its own values are not for that file
        own = own.step(0, 1);
        own.store(&root).unwrap();
        assert_eq!(Tones::load(&root).sets[0], [3, 0, 0]);
    }
}
