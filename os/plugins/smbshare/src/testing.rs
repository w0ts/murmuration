//! What the tests share.

use std::fs;
use std::path::PathBuf;

/// A folder that is gone after the test.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("smbshare-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }
    pub fn path(&self, below: &str) -> PathBuf {
        self.0.join(below)
    }
    pub fn write(&self, below: &str, bytes: &[u8]) {
        let path = self.path(below);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `good`, each time broken in another way, and always in the same ways.
pub fn damaged(good: &[u8], times: u32) -> impl Iterator<Item = Vec<u8>> + '_ {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut any = move |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below.max(1) as u64) as usize
    };
    (0..times).map(move |_| {
        let mut bad = good.to_vec();
        for _ in 0..=any(3) {
            let at = any(bad.len());
            match any(4) {
                0 => bad.truncate(at),
                1 => bad.insert(at, any(256) as u8),
                2 if at < bad.len() => bad[at] = [0, 1, 0x7f, 0x80, 0xff][any(5)],
                _ if at < bad.len() => bad[at] ^= 1 << any(8),
                _ => {}
            }
        }
        bad
    })
}
