//! What the tests of several parts need.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use home_ui::{Canvas, Edge, Font};

use crate::kit::{area, Area};

/// Two tests may begin in the same microsecond, with the same name
static FOLDERS: AtomicU32 = AtomicU32::new(0);

/// The grounds and the borders of what is drawn, each with its colour, and what can be pressed
#[derive(Default)]
pub struct Shapes {
    pub grounds: Vec<(Area, u32)>,
    /// With their width
    pub borders: Vec<(Area, i32, u32)>,
    pub spots: Vec<(Area, String)>,
    /// With their colour
    pub texts: Vec<(String, u32)>,
}

impl Shapes {
    pub fn words(&self) -> Vec<&str> {
        self.texts.iter().map(|(text, _)| &**text).collect()
    }

    pub fn spot_of(&self, what: &str) -> Area {
        self.spots.iter().find(|(_, is)| is == what).unwrap_or_else(|| panic!("no {what}")).0
    }

    /// The last ground that covers exactly this, and all borders there
    pub fn of(&self, b: Area) -> (Option<u32>, Vec<(i32, u32)>) {
        let ground = self.grounds.iter().rev().find(|(at, _)| *at == b).map(|(_, color)| *color);
        (ground, self.borders.iter().filter(|(at, ..)| *at == b).map(|(_, width, color)| (*width, *color)).collect())
    }

    /// Those that nobody overlooks
    pub fn thick(&self) -> usize {
        self.borders.iter().filter(|(_, width, _)| *width > 1).count()
    }
}

impl Canvas for Shapes {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, _: i32, color: u32) {
        let b = area(x, y, w, h);
        // what it covers is not seen any more
        self.borders.retain(|(at, ..)| *at != b);
        self.grounds.push((b, color));
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        self.borders.push((area(x, y, w, h), edge.width, color));
    }
    fn text(&mut self, _: Font, _: i32, _: i32, text: &str, color: u32) {
        self.texts.push((text.into(), color));
    }
    fn text_width(&mut self, _: Font, text: &str) -> i32 {
        14 * text.chars().count() as i32
    }
    fn line_height(&mut self, _: Font) -> i32 {
        30
    }
    fn wipe(&mut self, _: [i32; 4]) {}
    fn paint(&mut self, _: u64, _: [i32; 4], _: home_ui::Pixels) {}
    fn spot(&mut self, [x, y, w, h]: [i32; 4], _: u8, _: usize, what: &str) {
        self.spots.push((area(x, y, w, h), what.into()));
    }
}

/// An empty folder, gone when it is dropped
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        // A run that was killed left its folders, and process numbers come again. Short: a socket's path may have 100 letters
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().subsec_micros();
        let nth = FOLDERS.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("home-{}-{now:x}-{nth:x}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        // without a name: not with a slash at its end
        if name.is_empty() {
            self.0.clone()
        } else {
            self.0.join(name)
        }
    }

    pub fn put(&self, name: &str, text: impl AsRef<[u8]>, when: i64) {
        let path = self.path(name);
        path.parent().map(fs::create_dir_all).unwrap().unwrap();
        fs::write(&path, text).unwrap();
        let when = UNIX_EPOCH + Duration::from_secs(when as u64);
        File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
    }

    /// A script that can be started. Another process writes it: while it is open for writing here, whatever another test starts takes the open
    /// file along, and a program that is open for writing cannot run
    pub fn program(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        let made = Command::new("sh").args(["-c", r#"printf %s "$1" >"$0" && chmod 755 "$0""#]).arg(&path).arg(text).status();
        assert!(made.unwrap().success());
        path
    }

    /// A started program writes this, sooner or later. One that is told to end before it is done would leave a part
    pub fn comes_to_read(&self, name: &str, text: &str) {
        let (began, mut now) = (Instant::now(), String::new());
        while now != text && began.elapsed() < Duration::from_secs(10) {
            sleep(Duration::from_millis(2));
            now = fs::read_to_string(self.path(name)).unwrap_or_default();
        }
        assert_eq!(now, text);
    }
}

impl AsRef<Path> for Folder {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Somebody who holds a file's lock until this is dropped. Closing the file is not enough: a program that another test starts at that
/// moment has a copy of it until it runs, and the lock goes only with the last copy, or when it is given back
pub struct Held(File);

impl Held {
    /// Home looks at a lock by taking it: also that can last until such a program runs
    pub fn new(path: &Path) -> Self {
        let file = File::create(path).unwrap();
        file.lock().unwrap();
        Self(file)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}
