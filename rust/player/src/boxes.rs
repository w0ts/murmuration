//! The boxes a MOV or MP4 is made of (ISO 14496-12).

use std::fs::File;
use std::os::unix::fs::FileExt;

/// On one level: a broken file must not keep us
const BOXES: usize = 256;

/// What is in a box, without its head
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub at: u64,
    pub end: u64,
}

impl Part {
    pub fn whole(file: &File) -> Option<Self> {
        Some(Self { at: 0, end: file.metadata().ok()?.len() })
    }

    pub fn len(self) -> u64 {
        self.end.saturating_sub(self.at)
    }

    pub fn is_empty(self) -> bool {
        self.len() == 0
    }

    /// Without so many bytes at the start; more than there are: nothing is left
    pub fn from(self, bytes: u64) -> Self {
        Self { at: self.at.saturating_add(bytes), ..self }
    }

    /// Fills all of `into`, or nothing counts
    pub fn read(self, file: &File, from: u64, into: &mut [u8]) -> Option<()> {
        let at = self.at.checked_add(from)?;
        if at.checked_add(into.len() as u64)? > self.end {
            return None;
        }
        file.read_exact_at(into, at).ok()
    }

    pub fn get<const N: usize>(self, file: &File, from: u64) -> Option<[u8; N]> {
        let mut bytes = [0; N];
        self.read(file, from, &mut bytes).map(|()| bytes)
    }

    pub fn u32(self, file: &File, from: u64) -> Option<u32> {
        self.get(file, from).map(u32::from_be_bytes)
    }

    fn boxes(self, file: &File) -> impl Iterator<Item = ([u8; 4], Part)> + '_ {
        let mut rest = self;
        std::iter::from_fn(move || {
            let (short, kind) = (rest.u32(file, 0)?, rest.get(file, 4)?);
            let (head, size) = match short {
                0 => (8, rest.len()),
                1 => (16, u64::from_be_bytes(rest.get(file, 8)?)),
                _ => (8, u64::from(short)),
            };
            if size < head || size > rest.len() {
                return None;
            }
            let inside = Part { at: rest.at + head, end: rest.at + size };
            rest.at += size;
            Some((kind, inside))
        })
        .take(BOXES)
    }

    /// The first box of this kind in there
    pub fn find(self, file: &File, kind: &[u8; 4]) -> Option<Part> {
        self.all(file, *kind).next()
    }

    pub fn all(self, file: &File, kind: [u8; 4]) -> impl Iterator<Item = Part> + '_ {
        self.boxes(file).filter(move |(k, _)| *k == kind).map(|(_, part)| part)
    }
}
