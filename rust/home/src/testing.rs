//! What the tests of several parts need.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread::sleep;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Two tests may begin in the same microsecond, with the same name
static FOLDERS: AtomicU32 = AtomicU32::new(0);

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
