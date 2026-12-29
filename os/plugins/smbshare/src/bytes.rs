//! Numbers and texts as SMB writes them: the lowest byte first, and UTF-16. Everything from the network is read with these,
//! and what lies outside a message is `None`.

pub fn part(all: &[u8], at: usize, long: usize) -> Option<&[u8]> {
    all.get(at..at.checked_add(long)?)
}

fn fixed<const N: usize>(all: &[u8], at: usize) -> Option<[u8; N]> {
    part(all, at, N)?.try_into().ok()
}

pub fn byte(all: &[u8], at: usize) -> Option<u8> {
    all.get(at).copied()
}

pub fn short(all: &[u8], at: usize) -> Option<u16> {
    fixed(all, at).map(u16::from_le_bytes)
}

pub fn int(all: &[u8], at: usize) -> Option<u32> {
    fixed(all, at).map(u32::from_le_bytes)
}

pub fn long(all: &[u8], at: usize) -> Option<u64> {
    fixed(all, at).map(u64::from_le_bytes)
}

pub fn sixteen(all: &[u8], at: usize) -> Option<[u8; 16]> {
    fixed(all, at)
}

/// Numbers one after the other; half a one at the end is none.
pub fn shorts(all: &[u8]) -> impl Iterator<Item = u16> + '_ {
    let (pairs, _) = all.as_chunks();
    pairs.iter().copied().map(u16::from_le_bytes)
}

/// `None` also for what is no text.
pub fn text(utf16: &[u8]) -> Option<String> {
    if !utf16.len().is_multiple_of(2) {
        return None;
    }
    char::decode_utf16(shorts(utf16))
        .collect::<Result<_, _>>()
        .ok()
}

pub fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// What we write.
#[derive(Default)]
pub struct Out(pub Vec<u8>);

impl Out {
    pub fn byte(mut self, n: u8) -> Self {
        self.0.push(n);
        self
    }
    pub fn short(self, n: u16) -> Self {
        self.put(&n.to_le_bytes())
    }
    pub fn int(self, n: u32) -> Self {
        self.put(&n.to_le_bytes())
    }
    pub fn long(self, n: u64) -> Self {
        self.put(&n.to_le_bytes())
    }
    pub fn put(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }
    pub fn zeros(mut self, count: usize) -> Self {
        self.0.resize(self.0.len() + count, 0);
        self
    }
}

/// How long a part is. Ours always fit.
pub fn len32(bytes: &[u8]) -> u32 {
    u32::try_from(bytes.len()).unwrap_or(u32::MAX)
}

pub fn len16(bytes: &[u8]) -> u16 {
    u16::try_from(bytes.len()).unwrap_or(u16::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read_outside() {
        let all = [1, 2, 3, 4, 5, 6, 7, 8, 9];
        assert_eq!((short(&all, 7), short(&all, 8)), (Some(0x0908), None));
        assert_eq!((int(&all, 5), int(&all, 6)), (Some(0x0908_0706), None));
        assert_eq!(long(&all, 2), None);
        assert_eq!(part(&all, usize::MAX, 2), None);
        assert_eq!(part(&all, 9, 0), Some(&[][..]));
    }

    #[test]
    fn texts_go_there_and_back() {
        for name in ["", "DJI_0001.MP4", "Flug über Köln 🚁"] {
            assert_eq!(text(&utf16(name)).as_deref(), Some(name));
        }
        assert_eq!(text(&[65]), None, "half a letter");
        assert_eq!(text(&[0, 0xd8]), None, "half a pair");
    }
}
