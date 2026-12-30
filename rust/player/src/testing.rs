//! What the tests share.

use std::fs::{self, File};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

/// An empty folder of its own, gone at the end
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        static NTH: AtomicU32 = AtomicU32::new(0);
        let nth = NTH.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("home-player-{name}-{}-{nth}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    pub fn put(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.path(name);
        fs::write(&path, bytes).unwrap();
        path
    }

    pub fn file(&self, name: &str, bytes: &[u8]) -> File {
        File::open(self.put(name, bytes)).unwrap()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

pub fn words(of: &[u32]) -> Vec<u8> {
    of.iter().flat_map(|n| n.to_be_bytes()).collect()
}

pub fn a_box(kind: &[u8; 4], inside: &[u8]) -> Vec<u8> {
    [&(8 + inside.len() as u32).to_be_bytes(), &kind[..], inside].concat()
}
