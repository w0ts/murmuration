//! For the tests: a made-up screen, and broken input.

use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::process;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};

use crate::display::{Display, Over, Picture, Size};
pub use tg_screen::testing::{dji, no_aircraft, Folder};

/// An address on this computer where nobody listens. Not from the range that the system gives away: another test could get it.
pub fn nowhere() -> SocketAddrV4 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    let first = 12_000 + (process::id() % 100) as u16 * 100;
    loop {
        let port = first + NEXT.fetch_add(1, Ordering::Relaxed);
        let address = SocketAddrV4::new(Ipv4Addr::LOCALHOST, port);
        if UdpSocket::bind(address).is_ok() {
            return address;
        }
    }
}

#[derive(Default)]
struct Seen {
    sizes: Vec<(u32, u32)>,
    pictures: Vec<(Vec<u8>, bool)>,
    open: usize,
    back: bool,
}

/// Keeps what it is shown.
#[derive(Clone, Default)]
pub struct Screen(Arc<Mutex<Seen>>);

impl Screen {
    pub fn sizes(&self) -> Vec<(u32, u32)> {
        self.0.lock().unwrap().sizes.clone()
    }
    pub fn pictures(&self) -> Vec<(Vec<u8>, bool)> {
        self.0.lock().unwrap().pictures.clone()
    }
    pub fn open(&self) -> usize {
        self.0.lock().unwrap().open
    }
    /// The user presses Back.
    pub fn back(&self) {
        self.0.lock().unwrap().back = true;
    }
}

struct Shown(Screen);

impl Display for Screen {
    fn open(&self, size: Size, _: &dyn Fn() -> bool) -> Result<Box<dyn Picture>, Over> {
        let mut seen = self.0.lock().unwrap();
        assert_eq!(seen.open, 0, "two pictures at once");
        seen.open = 1;
        seen.sizes.push((size.width, size.height));
        Ok(Box::new(Shown(self.clone())))
    }
}

impl Picture for Shown {
    fn show(&mut self, picture: &[u8], key: bool) -> Result<(), Over> {
        self.still()?;
        let mut seen = self.0 .0.lock().unwrap();
        seen.pictures.push((picture.into(), key));
        Ok(())
    }
    fn still(&mut self) -> Result<(), Over> {
        match self.0 .0.lock().unwrap().back {
            true => Err(Over::User),
            false => Ok(()),
        }
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.0 .0.lock().unwrap().open = 0;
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

pub fn unhex(text: &str) -> Vec<u8> {
    let byte = |at| u8::from_str_radix(&text[at..at + 2], 16).unwrap();
    (0..text.len()).step_by(2).map(byte).collect()
}

/// Exp-Golomb.
fn golomb(n: u32) -> String {
    let digits = format!("{:b}", n + 1);
    "0".repeat(digits.len() - 1) + &digits
}

/// Parameters (SPS, baseline) for a picture of this size.
pub fn sps(width: u32, height: u32) -> Vec<u8> {
    let whole = [width, height].map(|side| side.next_multiple_of(16));
    sps_with_edge(whole.into(), (width, height))
}

/// Of what is encoded, only a part is shown.
pub fn sps_with_edge(coded: (u32, u32), (width, height): (u32, u32)) -> Vec<u8> {
    let (columns, rows) = (coded.0 / 16, coded.1 / 16);
    let edges = [0, columns * 16 - width, 0, rows * 16 - height];
    let mut bits = [
        // number, frame number, order 2, one reference, no gaps
        [0, 0, 2, 1].map(golomb).concat() + "0",
        // whole frames, direct, an edge
        [columns - 1, rows - 1].map(golomb).concat() + "111",
        edges.map(|e| golomb(e / 2)).concat() + "01",
    ]
    .concat();
    bits += &"0".repeat(bits.len().next_multiple_of(8) - bits.len());
    let bytes = (0..bits.len()).step_by(8);
    let bytes = bytes.map(|at| u8::from_str_radix(&bits[at..at + 8], 2).unwrap());
    [0x67, 66, 0, 40].into_iter().chain(bytes).collect()
}

/// `avcC`, as a phone sends it.
pub fn record(sps: &[u8]) -> Vec<u8> {
    let head = [1, sps[1], sps[2], sps[3], 0xff, 0xe1, 0, sps.len() as u8];
    [&head, sps, &[1, 0, 3, 0x68, 1, 2]].concat()
}
