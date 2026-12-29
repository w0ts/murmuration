//! What the tests share.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use tg_sys::mdc::{Buffer, Channel, Media, Memory, Receive, Service, What};

static NEXT: AtomicU32 = AtomicU32::new(0);

/// A folder that is gone after the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("airdrop-{name}-{}-{n}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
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
    pub fn key(data: &[u8]) -> Self {
        Frame {
            memory: [data, b"\0\0\0\x01\x67"].concat(),
            len: data.len() as u32,
        }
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
