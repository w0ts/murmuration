//! For the tests.

use std::fs;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::path::PathBuf;
use std::process;
use std::sync::atomic::{AtomicU16, Ordering};

/// A folder that is gone after the test.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("tg-nearby-{name}-{}", process::id()));
        fs::create_dir_all(&folder).unwrap();
        Folder(folder)
    }
    pub fn put(&self, name: &str, text: &str) {
        let file = self.0.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// An address on this computer where nobody listens. Not from the range that the system gives away: another test could get it.
pub fn nowhere() -> SocketAddrV4 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let first = 23_000 + (process::id() % 100) as u16 * 100;
    loop {
        let port = first + NEXT.fetch_add(1, Ordering::Relaxed);
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        if UdpSocket::bind(address).is_ok() {
            return address;
        }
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
