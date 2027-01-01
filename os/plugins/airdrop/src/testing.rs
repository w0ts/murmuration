//! What the tests share.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use plugin_share::client::Share;
use plugin_share::rules::{Mode, Rules};
use plugin_share::source::{self, Source};
pub use plugin_share::testing::slow;
use plugin_share::{Set, Ticket};
use tg_sys::mdc::{Buffer, Channel, Media, Memory, Receive, Service, What};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A folder that is gone after the test.
pub struct Folder(PathBuf, Mutex<Option<Sharing>>);

impl Folder {
    pub fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("airdrop-{name}-{}-{n}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder, Mutex::default())
    }
    pub fn path(&self, below: &str) -> PathBuf {
        if below.is_empty() {
            self.0.clone()
        } else {
            self.0.join(below)
        }
    }
    pub fn write(&self, below: &str, bytes: &[u8]) {
        let path = self.path(below);
        fs::create_dir_all(path.parent().unwrap_or(Path::new("/"))).unwrap();
        fs::write(path, bytes).unwrap();
    }
    /// `size` bytes that take no room, changed `seconds` after 1970.
    pub fn file(&self, below: &str, size: u64, seconds: u64) {
        self.write(below, b"");
        let file = File::options().write(true).open(self.path(below)).unwrap();
        file.set_len(size).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    }
}

/// The sharing service beside a web page. Its folder is short: a socket's path has at most 103 characters on a Mac.
struct Sharing {
    server: plugin_share::Server,
    folder: PathBuf,
}

/// The word of the link with this number.
pub fn word(link: u32) -> String {
    format!("abcdefghjk{link:02}")
}

pub fn setting(mode: Mode, link: u32) -> Set {
    Set {
        rules: Rules {
            view: mode,
            ..Rules::default()
        },
        view: Ticket {
            word: word(link),
            link,
            address: format!("http://attic.local/live/{}.mp4", word(link)),
        },
        ..Set::default()
    }
}

/// Both pictures. The feed's links count from 50 on.
pub fn both(view: Mode, feed: Mode) -> Set {
    let other = setting(feed, 51);
    Set {
        rules: Rules {
            view,
            feed,
            ..Rules::default()
        },
        feed: other.view,
        ..setting(view, 1)
    }
}

impl Folder {
    /// It goes with the folder. `root`: of the goggles.
    pub fn shares(&self, root: PathBuf, media: Arc<dyn Media>) -> Share {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder = Path::new("/tmp").join(format!("tgw-{}-{n}", std::process::id()));
        fs::create_dir_all(folder.join(plugin_share::ID)).unwrap();
        let config = plugin_share::Config {
            idle: Duration::from_millis(600),
            lingers: Duration::from_millis(200),
            most: [usize::MAX; 2],
            ..plugin_share::Config::usual(
                folder.join(plugin_share::ID).join(plugin_share::SOCKET),
                root,
                media,
                Duration::from_millis(30),
            )
        };
        let server = plugin_share::Server::start(config, setting(Mode::Password, 1)).unwrap();
        let share = Share::beside(&folder.join("airdrop"));
        *self.1.lock().unwrap() = Some(Sharing { server, folder });
        share
    }
    pub fn set(&self, mode: Mode, link: u32) {
        self.set_all(setting(mode, link));
    }
    pub fn set_all(&self, set: Set) {
        let sharing = self.1.lock().unwrap();
        sharing.as_ref().unwrap().server.set(set);
    }
    /// The feed's program, made up.
    pub fn feeds(&self) -> Source {
        let sharing = self.1.lock().unwrap();
        let folder = sharing.as_ref().unwrap().folder.join(source::ID);
        fs::create_dir_all(&folder).unwrap();
        Source::listen(&folder).unwrap()
    }
    /// As when it was killed.
    pub fn stops_sharing(&self) {
        *self.1.lock().unwrap() = None;
    }
}

impl Drop for Sharing {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// DJI's video service, made up.
#[derive(Default)]
pub struct Studio {
    to: Mutex<Option<Arc<dyn Receive>>>,
    is_closed: bool,
}

/// Its answer for a receiver.
struct Stage;

impl Service for Stage {
    fn receive(&mut self, _: &Channel) -> Result<(), String> {
        Ok(())
    }
}

impl Media for Studio {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        if self.is_closed {
            return Err("closed".into());
        }
        *self.to.lock().unwrap() = Some(to);
        Ok(Box::new(Stage))
    }
}

impl Studio {
    pub fn closed() -> Self {
        Studio {
            is_closed: true,
            ..Studio::default()
        }
    }
    /// Nobody has received yet.
    pub fn is_idle(&self) -> bool {
        self.to.lock().unwrap().is_none()
    }
    /// Once somebody receives.
    fn to(&self) -> Arc<dyn Receive> {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(to) = self.to.lock().unwrap().clone() {
                return to;
            }
            assert!(Instant::now() < until, "nobody receives");
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    pub fn send(&self, frame: &Frame) {
        self.to().came(frame);
    }
    pub fn end(&self) {
        self.to().died();
    }
}

pub struct Frame {
    memory: Vec<u8>,
    len: u32,
}

impl Frame {
    pub fn next(data: &[u8]) -> Self {
        Frame {
            memory: data.into(),
            len: data.len() as u32,
        }
    }
    /// A key picture with these parameters and all.
    pub fn whole(data: &[u8]) -> Self {
        let at = data
            .windows(4)
            .position(|w| w == b"\0\0\x01\x65")
            .unwrap_or(0);
        let (extra, rest) = data.split_at(at);
        Frame {
            memory: [rest, extra].concat(),
            len: rest.len() as u32,
        }
    }
    pub fn key(data: &[u8]) -> Self {
        Frame {
            memory: [data, b"\0\0\0\x01\x67"].concat(),
            len: data.len() as u32,
        }
    }
    /// The parameters, and the picture: as the feed's program has them.
    pub fn parts(&self) -> (&[u8], &[u8]) {
        let (data, extra) = self.memory.split_at(self.len as usize);
        (extra, data)
    }
}

impl Memory for Frame {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        let from = self.memory.get(at..at + into.len());
        from.map(|from| into.copy_from_slice(from)).is_some()
    }
}

impl Buffer for Frame {
    fn what(&self) -> What {
        What::Encoded {
            len: self.len,
            extra_at: self.len,
            extra_len: self.memory.len() as u32 - self.len,
        }
    }
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        read(self);
        true
    }
}
