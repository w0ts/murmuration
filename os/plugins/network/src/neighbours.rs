//! Who is in our network, from their own packets. Some boxes keep what goes to everybody from one half of the network: a Mac
//! on 5 GHz got none of our questions for its hardware address, and what it sent to us arrived (measured 2026-12-28). So the
//! goggles heard it and could not answer. This gives the kernel the address that stands on such a packet.
//!
//! The kernel's own knowledge goes first: nothing that it knows is replaced, and what it gets from here counts as old, so it
//! asks that device itself, straight away, before it relies on it.
//!
//! The last ones are kept for the next start: else the goggles could not reach a device that has not sent anything yet.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Duration;

use tg_sys::frame::{Frames, Hardware};

use crate::lease::Lease;
use crate::run::{run, Done};
use crate::system::{make_secrets_folder, secrets, write_own, System};

const TABLE: &str = "net/arp";
/// Its flag for one whose hardware address is known.
const KNOWN: u32 = 2;
/// For one connection: somebody could make up new ones without an end.
const MOST: usize = 32;
/// In one go.
const PACKETS: usize = 64;
const AT_ONCE: usize = 4;
/// So many times `PACKETS`: more than the socket holds, and a flood still ends.
const DRAIN: usize = 64;
/// Among the private files. A line for each: its address, its hardware address.
const KEPT: &str = "neighbours";
const LONGEST: Duration = Duration::from_secs(2);

pub struct Neighbours {
    interface: String,
    frames: Option<Frames>,
    learned: BTreeSet<Ipv4Addr>,
    /// Those that the kernel did not take: not tried again in this connection.
    refused: BTreeSet<Ipv4Addr>,
    /// The kept ones were not tried yet in this connection.
    is_new: bool,
    /// Each line is for the log once.
    said: BTreeSet<&'static str>,
}

impl Neighbours {
    pub fn new(interface: &str) -> Self {
        let frames = tg_sys::udp::interface(interface).and_then(|number| {
            Frames::first_words(number)
                .map_err(|e| eprintln!("neighbours: {e}"))
                .ok()
        });
        Neighbours {
            interface: interface.into(),
            frames,
            learned: BTreeSet::new(),
            refused: BTreeSet::new(),
            is_new: true,
            said: BTreeSet::new(),
        }
    }

    /// Another network, maybe.
    pub fn forget(&mut self) {
        self.learned.clear();
        self.refused.clear();
        self.is_new = true;
        // what still waits is from the network before
        (0..DRAIN)
            .take_while(|_| !self.heard().is_empty())
            .for_each(drop);
    }

    /// Sends nothing. Lines for the log, without anybody's address. `Err` only when all of it stops.
    pub fn learn(&mut self, s: &System, lease: &Lease) -> Done<Vec<String>> {
        let folder = secrets(&s.folder);
        let heard = self.heard();
        let mut all = if self.is_new {
            kept(&folder)
        } else {
            BTreeMap::new()
        };
        all.extend(&heard);
        if all.is_empty() {
            self.is_new = false;
            return Ok(vec![]);
        }
        let Ok(table) = fs::read_to_string(s.proc().join(TABLE)) else {
            return Ok(vec![]);
        };
        self.is_new = false;
        let mut leave = known(&table);
        leave.extend(&self.refused);
        let new = new_ones(&all, &leave, lease, &self.learned);
        let mut lines = vec![];
        for (address, hardware) in new {
            let mut ip = s.program("ip");
            ip.args(["neigh", "replace", &address.to_string()]);
            ip.args(["lladdr", &written(hardware), "nud", "stale"]);
            ip.args(["dev", &self.interface]);
            let line = match run(&mut ip, LONGEST, &s.stop)? {
                Ok(_) => {
                    self.learned.insert(address);
                    if heard.contains_key(&address) {
                        if let Err(e) = keep(&folder, address, hardware) {
                            eprintln!("neighbours: not kept: {e}");
                        }
                        "hardware address of a device taken from a packet"
                    } else {
                        "hardware address of a device restored"
                    }
                }
                Err(_) => {
                    self.refused.insert(address);
                    "hardware address of a device not accepted"
                }
            };
            if self.said.insert(line) {
                lines.push(line.into());
            }
        }
        Ok(lines)
    }

    fn heard(&self) -> BTreeMap<Ipv4Addr, Hardware> {
        let next = || self.frames.as_ref()?.sender().ok().flatten();
        std::iter::from_fn(next).take(PACKETS).collect()
    }
}

/// Those that the kernel should learn now.
fn new_ones(
    heard: &BTreeMap<Ipv4Addr, Hardware>,
    known: &BTreeSet<Ipv4Addr>,
    lease: &Lease,
    learned: &BTreeSet<Ipv4Addr>,
) -> Vec<(Ipv4Addr, Hardware)> {
    let is_new = |(address, hardware): &(Ipv4Addr, Hardware)| {
        lease.is_beside(*address)
            // the way to everything else: only the kernel finds that one
            && lease.router != Some(*address)
            && !known.contains(address)
            && is_one_device(*hardware)
    };
    let mut room = MOST.saturating_sub(learned.len());
    let mut has_room = |(address, _): &(Ipv4Addr, Hardware)| {
        let again = learned.contains(address);
        let fits = again || room > 0;
        room -= usize::from(fits && !again);
        fits
    };
    let all = heard.iter().map(|(a, h)| (*a, *h));
    all.filter(is_new)
        .filter(|one| has_room(one))
        .take(AT_ONCE)
        .collect()
}

/// Not everybody's, and not none.
fn is_one_device(hardware: Hardware) -> bool {
    hardware[0] & 1 == 0 && hardware != [0; 6]
}

/// Address, kind, flags, hardware address, mask, device.
fn known(table: &str) -> BTreeSet<Ipv4Addr> {
    let one = |line: &str| {
        let mut fields = line.split_whitespace();
        let address = fields.next()?.parse().ok()?;
        let flags = u32::from_str_radix(fields.nth(1)?.strip_prefix("0x")?, 16).ok()?;
        (flags & KNOWN != 0).then_some(address)
    };
    table.lines().filter_map(one).collect()
}

/// One that is wrong by now does no harm: the kernel gets no answer from it, and forgets it.
fn kept(folder: &Path) -> BTreeMap<Ipv4Addr, Hardware> {
    lines(folder).iter().filter_map(|line| read(line)).collect()
}

/// The newest one is the last.
fn lines(folder: &Path) -> Vec<String> {
    let text = fs::read_to_string(folder.join(KEPT)).unwrap_or_default();
    text.lines().take(AT_ONCE).map(Into::into).collect()
}

fn read(line: &str) -> Option<(Ipv4Addr, Hardware)> {
    let (address, hardware) = line.split_once(' ')?;
    let mut bytes = hardware.split(':').map(|b| u8::from_str_radix(b, 16));
    let mut all = [0; 6];
    for byte in &mut all {
        *byte = bytes.next()?.ok()?;
    }
    bytes
        .next()
        .is_none()
        .then_some((address.parse().ok()?, all))
}

/// Not written again when it is there: the storage wears out.
fn keep(folder: &Path, address: Ipv4Addr, hardware: Hardware) -> std::io::Result<()> {
    let new = format!("{address} {}", written(hardware));
    let mut all = lines(folder);
    if all.contains(&new) {
        return Ok(());
    }
    all.retain(|line| line.split(' ').next() != Some(&*address.to_string()));
    all.push(new);
    let from = all.len().saturating_sub(AT_ONCE);
    make_secrets_folder(folder)?;
    write_own(&folder.join(KEPT), &(all[from..].join("\n") + "\n"))
}

fn written(hardware: Hardware) -> String {
    hardware.map(|byte| format!("{byte:02x}")).join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: Hardware = [2, 0, 0, 0, 0, 0xa3];
    const TABLE: &str = "\
IP address       HW type     Flags       HW address            Mask     Device
192.0.2.200      0x1         0x2         02:00:00:00:00:a1     *        wlan0
192.0.2.60       0x1         0x2         02:00:00:00:00:a2     *        wlan0
192.0.2.70       0x1         0x0         00:00:00:00:00:00     *        wlan0
";

    /// Of the range for examples (RFC 5737)
    fn at(last: u8) -> Ipv4Addr {
        Ipv4Addr::new(192, 0, 2, last)
    }

    fn new(heard: &[(Ipv4Addr, Hardware)], learned: &BTreeSet<Ipv4Addr>) -> Vec<Ipv4Addr> {
        let lease = Lease::lent("192.0.2.150", 24, Some(at(200)));
        let heard = heard.iter().copied().collect();
        let new = new_ones(&heard, &known(TABLE), &lease, learned);
        new.into_iter().map(|(address, _)| address).collect()
    }

    #[test]
    fn learns_only_one_that_the_kernel_did_not_find() {
        let none = BTreeSet::new();
        assert_eq!(
            new(&[(at(70), MAC), (at(71), MAC)], &none),
            [at(70), at(71)]
        );
        for (not, why) in [
            (at(60), "the kernel knows it"),
            (at(200), "the box"),
            (at(150), "our own"),
            (at(255), "everybody"),
            (at(0), "the network"),
            (Ipv4Addr::new(198, 51, 100, 70), "another network"),
            (Ipv4Addr::new(8, 8, 8, 8), "from outside"),
            (Ipv4Addr::UNSPECIFIED, "one without an address yet"),
        ] {
            assert!(new(&[(not, MAC)], &none).is_empty(), "{why}");
        }
        for hardware in [[0xff; 6], [1, 0, 0x5e, 0, 0, 0xfb], [0; 6]] {
            assert!(new(&[(at(70), hardware)], &none).is_empty());
        }
    }

    /// Also when the kernel lost the box's own.
    #[test]
    fn never_the_box() {
        let lease = Lease::lent("192.0.2.150", 24, Some(at(200)));
        let heard = [(at(200), MAC)].into();
        assert!(new_ones(&heard, &known(""), &lease, &[].into()).is_empty());
    }

    #[test]
    fn has_room_for_a_few() {
        let all: Vec<_> = (1..=50).map(|n| (at(n), MAC)).collect();
        assert_eq!(new(&all, &BTreeSet::new()).len(), AT_ONCE);
        let nearly: BTreeSet<_> = (100..131).map(at).collect();
        assert_eq!(new(&all, &nearly), [at(1)], "31 of 32");
        let full: BTreeSet<_> = (70..102).map(at).collect();
        assert_eq!(new(&[(at(69), MAC), (at(70), MAC)], &full), [at(70)]);
    }

    #[test]
    fn the_last_few_are_kept() {
        let name = format!("network-kept-{}", std::process::id());
        let home = std::env::temp_dir().join(name);
        let folder = home.join("data/network");
        assert!(kept(&folder).is_empty());
        for n in 1..=5 {
            keep(&folder, at(n), MAC).unwrap();
        }
        assert_eq!(kept(&folder), (2..=5).map(|n| (at(n), MAC)).collect());
        // its hardware address is another one now
        keep(&folder, at(2), [2; 6]).unwrap();
        assert_eq!((kept(&folder).len(), kept(&folder)[&at(2)]), (4, [2; 6]));
        let text = "192.0.2.9 02:00\nx 02:00:00:00:00:01\n192.0.2.8 02:00:00:00:00:01:02\n\n";
        fs::write(folder.join(KEPT), text).unwrap();
        assert!(kept(&folder).is_empty());
        fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn written_as_ip_takes_it() {
        assert_eq!(written([0xf2, 0xc6, 0, 1, 0x0a, 0xb1]), "f2:c6:00:01:0a:b1");
    }
}
