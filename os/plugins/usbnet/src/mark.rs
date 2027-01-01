//! What sets these goggles apart from others at the same computer: a number made once by chance. The computer knows the adapter again by
//! it, and two goggles have two networks. Not from the serial number: it would be seen in every network list.

use std::fs;
use std::io::{self, Read};
use std::net::Ipv4Addr;
use std::path::Path;

use crate::door::Place;

const FILE: &str = "mark";
/// 10.193 to 10.222: far from what routers, phones, Docker and VPNs like to take.
const FIRST: u8 = 193;
const MANY: u8 = 30;
pub const BITS: u8 = 29;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark([u8; 4]);

impl Mark {
    /// `folder`: it is kept there. When it cannot be, there is another one next time.
    pub fn of(folder: &Path) -> io::Result<Self> {
        if let Some(mark) = Self::known(folder) {
            return Ok(mark);
        }
        let file = folder.join(FILE);
        let mut new = [0; 4];
        fs::File::open("/dev/urandom")?.read_exact(&mut new)?;
        let text = new.map(|b| format!("{b:02x}")).concat();
        let kept = fs::create_dir_all(folder).and_then(|()| fs::write(&file, text));
        if let Err(e) = kept {
            eprintln!("the cable's network is another one next time: {e}");
        }
        Ok(Mark(new))
    }

    /// The one that is kept there.
    pub fn known(folder: &Path) -> Option<Self> {
        let kept = fs::read_to_string(folder.join(FILE)).ok()?;
        Self::parse(kept.trim())
    }

    fn parse(text: &str) -> Option<Self> {
        let is_whole = text.len() == 8 && text.bytes().all(|b| b.is_ascii_hexdigit());
        let all = is_whole.then(|| u32::from_str_radix(text, 16).ok())??;
        Some(Mark(all.to_be_bytes()))
    }

    /// Of the goggles' end, and of the computer's. The first number says that nobody sold them.
    pub fn hardware(self) -> [String; 2] {
        let [a, b, c, d] = self.0;
        [1, 2].map(|end| format!("02:{end:02x}:{a:02x}:{b:02x}:{c:02x}:{d:02x}"))
    }

    /// `turn`: another one, when the goggles have that network already.
    pub fn place(self, interface: &str, turn: u8) -> Place {
        let [a, b, c, _] = self.0;
        let first = FIRST + a.wrapping_add(turn) % MANY;
        let address = Ipv4Addr::new(10, first, b, (c & 0xf8) | 1);
        Place {
            interface: interface.into(),
            address,
            bits: BITS,
            lends: Ipv4Addr::from(u32::from(address) + 1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_stays_the_same() {
        let folder = std::env::temp_dir().join(format!("tg-usbnet-mark-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        let first = Mark::of(&folder).unwrap();
        assert_eq!(Mark::of(&folder).unwrap(), first);
        for broken in ["", "xyz", "+1234567", "123456789"] {
            fs::write(folder.join(FILE), broken).unwrap();
            Mark::of(&folder).unwrap();
            let kept = fs::read_to_string(folder.join(FILE)).unwrap();
            assert!(Mark::parse(&kept).is_some(), "{broken}");
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn its_network() {
        let mark = Mark([31, 7, 0xff, 9]);
        let place = mark.place("usb0", 0);
        assert_eq!(place.address, Ipv4Addr::new(10, 194, 7, 249));
        assert_eq!(place.lends, Ipv4Addr::new(10, 194, 7, 250));
        assert_eq!(mark.place("usb0", 1).address.octets()[1], 195);
        let [ours, theirs] = mark.hardware();
        assert_eq!(ours, "02:01:1f:07:ff:09");
        assert_ne!(ours, theirs);
        for a in 0..=255 {
            let first = Mark([a, 0, 0, 0]).place("", 255).address.octets()[1];
            assert!((193..=222).contains(&first));
        }
    }
}
