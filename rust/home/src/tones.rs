//! Brightness, contrast and colour of Analog's picture, a set for each of four cameras, in its data/analog/picture.conf. The
//! viewer reads the file when a picture starts; what changes after that it hears over a socket, at once. As Analog's tone.h
//! and dgram.h have them; test/tones_test.c compares.

use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::Path;

use crate::notes;

pub const CONF: &str = "data/analog/picture.conf";
pub const SOCKET: &str = "run/analog/picture.sock";
pub const LABELS: [&str; 3] = ["Brightness", "Contrast", "Colour"];
pub const CAMERAS: usize = 4;
/// Each goes from -MOST to MOST
pub const MOST: i32 = 10;
const MAGIC: u32 = 0x54;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tones {
    /// The one in use
    pub camera: usize,
    pub sets: [[i32; 3]; CAMERAS],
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
        self.sets[self.camera % CAMERAS]
    }

    fn with(self, set: [i32; 3]) -> Self {
        let sets = std::array::from_fn(|i| if i == self.camera { set } else { self.sets[i] });
        Self { sets, ..self }
    }

    pub fn step(self, which: usize, by: i32) -> Self {
        let now = self.now();
        self.with(std::array::from_fn(|i| if i == which { within(i64::from(now[i]) + i64::from(by)) } else { now[i] }))
    }

    /// The next camera, round
    pub fn turn(self, forward: bool) -> Self {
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

    pub fn load(root: &Path) -> Self {
        Self::parse(&notes::read(&root.join(CONF), 255).unwrap_or_default())
    }

    /// To the file, then to the picture: one that starts now reads the file
    pub fn store(&self, root: &Path) -> io::Result<()> {
        let saved = notes::store(&root.join(CONF), &self.text());
        // nobody listens: there is no picture, and the next one reads the file
        let _ = self.tell(root);
        saved
    }

    /// Never waits
    fn tell(&self, root: &Path) -> io::Result<()> {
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
    use std::fs;

    #[test]
    fn the_file() {
        let t = Tones::parse("camera=2\r\n1=1 1 1\n2=9 0 -99\n3=1  2 3\n4= 1 2 3\n5=1 1 1\n");
        assert_eq!(t, Tones { camera: 1, sets: [[1, 1, 1], [9, 0, -10], [0; 3], [0; 3]] });
        assert_eq!(Tones::parse(&t.text()), t);
        assert_eq!(Tones::parse("camera=9\ncamera=\n1=99999999999999999999 1 2 3\n1=1 2\n"), Tones::default());
        assert_eq!(Tones::parse("1=99999999999999999999 0 -99999999999999999999").sets[0], [10, 0, -10]);
    }

    #[test]
    fn steps() {
        let t = Tones { camera: 1, sets: [[1; 3], [9, 0, -10], [0; 3], [0; 3]] };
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
        let (root, t) = (d.path(""), Tones::default().step(1, -3));
        t.store(&root).unwrap();
        let picture = UnixDatagram::bind(d.path(SOCKET)).unwrap();
        t.store(&root).unwrap();
        let mut heard = [0; 8];
        assert_eq!((picture.recv(&mut heard).unwrap(), &heard[..4]), (4, &t.word().to_ne_bytes()[..]));
        assert_eq!(Tones::load(&root), t);
        assert!(t.store(&d.path("nowhere")).is_err());
    }
}
