//! What a client learns about files, folders and the card (MS-FSCC 2.4 and 2.5).

use crate::bytes::{len32, utf16, Out};
use crate::files::Meta;

const FOLDER: u32 = 0x10;
/// An ordinary file. Not "read only": a copy would keep that.
const FILE: u32 = 0x20;
/// Read the data, the attributes, the extra attributes and the rights, open what is below, wait for it.
pub const RIGHTS: u32 = 0x0012_00a9;
/// All of them.
pub const ALL_RIGHTS: u32 = 0x001f_01ff;
/// The parts in which the room on the card is counted.
const SECTOR: u32 = 512;

pub fn attributes(meta: &Meta) -> u32 {
    if meta.is_folder {
        FOLDER
    } else {
        FILE
    }
}

/// Created, read, written, changed: FAT and exFAT have more, but not for every system the same.
pub fn times(meta: &Meta) -> [u8; 32] {
    let time = meta.changed.to_le_bytes();
    std::array::from_fn(|i| time[i % 8])
}

/// About an open file. `None`: a question we do not know.
pub fn of_file(class: u8, meta: &Meta, rights: u32) -> Option<Vec<u8>> {
    let basic = |out: Out| out.put(&times(meta)).int(attributes(meta)).int(0);
    let standard = |out: Out| {
        let out = out.long(meta.on_card).long(meta.size).int(1).byte(0);
        out.byte(meta.is_folder.into()).short(0)
    };
    let out = Out::default();
    let out = match class {
        4 => basic(out),
        5 => standard(out),
        6 => out.long(meta.id),
        // no extra attributes
        7 => out.int(0),
        8 => out.int(rights),
        // position
        14 => out.long(0),
        // mode, alignment
        16 | 17 => out.int(0),
        18 => {
            // the name is left out, as other servers do
            let out = standard(basic(out)).long(meta.id).int(0).int(rights);
            out.long(0).int(0).int(0).int(0).int(0)
        }
        // streams: a file has only its data
        22 if meta.is_folder => out,
        22 => {
            let name = utf16("::$DATA");
            out.int(0)
                .int(len32(&name))
                .long(meta.size)
                .long(meta.on_card)
                .put(&name)
        }
        34 => out
            .put(&times(meta))
            .long(meta.on_card)
            .long(meta.size)
            .int(attributes(meta))
            .int(0),
        35 => out.int(attributes(meta)).int(0),
        _ => return None,
    };
    Some(out.0)
}

/// The room on the card, in bytes.
#[derive(Clone, Copy, Default)]
pub struct Room {
    pub all: u64,
    pub free: u64,
}

/// About the card.
pub fn of_card(class: u8, room: Room, started: u64, only_reading: bool) -> Option<Vec<u8>> {
    // 32 kB, a size that every client can count with
    const SECTORS: u32 = 64;
    let unit = u64::from(SECTORS * SECTOR);
    let (all, free) = (room.all / unit, room.free / unit);
    let out = Out::default();
    let out = match class {
        1 => {
            let name = utf16(crate::SHARE);
            out.long(started)
                .int(0x7467_0001)
                .int(len32(&name))
                .short(0)
                .put(&name)
        }
        3 => out.long(all).long(free).int(SECTORS).int(SECTOR),
        // a disk, and it is there
        4 => out.int(7).int(if only_reading { 0x22 } else { 0x20 }),
        5 => {
            // it keeps letter case and has Unicode names. The name is one that every client knows
            let name = utf16("NTFS");
            let only_reading = if only_reading { 0x0008_0000 } else { 0 };
            out.int(only_reading | 6)
                .int(255)
                .int(len32(&name))
                .put(&name)
        }
        7 => out.long(all).long(free).long(free).int(SECTORS).int(SECTOR),
        11 => out
            .int(SECTOR)
            .int(SECTOR)
            .int(SECTOR)
            .int(SECTOR)
            .int(3)
            .int(0)
            .int(0),
        _ => return None,
    };
    Some(out.0)
}

/// What everybody who is in may do (MS-DTYP 2.4.6): owner and group "Everyone", one entry in the list.
pub fn rights(all: u32) -> Vec<u8> {
    let everyone = [1, 1, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0];
    let out = Out::default()
        .byte(1)
        .byte(0)
        .short(0x8004)
        .int(20)
        .int(32)
        .int(0)
        .int(44);
    let out = out
        .put(&everyone)
        .put(&everyone)
        .byte(2)
        .byte(0)
        .short(28)
        .short(1)
        .short(0);
    out.byte(0).byte(0).short(20).int(all).put(&everyone).0
}

/// Where the name begins in each kind of entry. `None`: a kind we do not know.
pub fn name_at(class: u8) -> Option<usize> {
    Some(match class {
        1 => 64,
        2 => 68,
        3 => 94,
        12 => 12,
        37 => 104,
        38 => 80,
        _ => return None,
    })
}

/// An entry in the list of a folder. How far it is to the next one is written later.
pub fn entry(class: u8, name: &str, meta: &Meta) -> Vec<u8> {
    let name = utf16(name);
    let out = Out::default().zeros(8);
    if class == 12 {
        return out.int(len32(&name)).put(&name).0;
    }
    let out = out.put(&times(meta)).long(meta.size).long(meta.on_card);
    let out = out.int(attributes(meta)).int(len32(&name));
    // no extra attributes, no short name
    let out = match class {
        2 => out.int(0),
        3 => out.zeros(4 + 2 + 24),
        37 => out.zeros(4 + 2 + 24 + 2).long(meta.id),
        38 => out.zeros(4 + 4).long(meta.id),
        _ => out,
    };
    out.put(&name).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(is_folder: bool) -> Meta {
        Meta {
            is_folder,
            size: 5,
            on_card: 512,
            changed: 7,
            id: 9,
        }
    }

    /// The sizes in MS-FSCC.
    #[test]
    fn everything_has_its_size() {
        for (class, long) in [
            (4, 40),
            (5, 24),
            (6, 8),
            (7, 4),
            (8, 4),
            (14, 8),
            (16, 4),
            (17, 4),
            (18, 104),
            (34, 56),
            (35, 8),
        ] {
            assert_eq!(
                of_file(class, &meta(false), RIGHTS).unwrap().len(),
                long,
                "{class}"
            );
        }
        for (class, long) in [
            (1, 18 + 14),
            (3, 24),
            (4, 8),
            (5, 12 + 8),
            (7, 32),
            (11, 28),
        ] {
            assert_eq!(
                of_card(class, Room::default(), 1, true).unwrap().len(),
                long,
                "{class}"
            );
        }
        for class in [1, 2, 3, 12, 37, 38] {
            assert_eq!(
                entry(class, "ab", &meta(true)).len(),
                name_at(class).unwrap() + 4,
                "{class}"
            );
        }
        assert_eq!(rights(RIGHTS).len(), 44 + 28);
        assert!(
            of_file(99, &meta(true), RIGHTS).is_none()
                && of_card(99, Room::default(), 1, true).is_none()
        );
    }
}
