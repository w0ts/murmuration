//! A part of a file as memory of this process, only to be read. For `/dev/mem`: a read there goes through a buffer of the kernel's, page
//! by page, so every byte is copied twice.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::ptr::null_mut;

const PAGE: u64 = 4096;

pub struct Map {
    start: *const u8,
    size: usize,
    /// Of the file, at `start`.
    first: u64,
}

// SAFETY: it is only read, and nothing in it belongs to a thread.
unsafe impl Send for Map {}

impl Map {
    /// The file must not get shorter meanwhile; `/dev/mem` never does.
    pub fn new(file: &File, at: u64, size: usize) -> io::Result<Self> {
        // SAFETY: it only answers.
        let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(PAGE);
        let first = at / page * page;
        let size = size + (at - first) as usize;
        // SAFETY: a new place of the kernel's choice, so nothing of ours is there; the file is open.
        let start = unsafe {
            libc::mmap(
                null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                first as libc::off_t,
            )
        };
        if start == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        Ok(Map {
            start: start.cast(),
            size,
            first,
        })
    }

    /// `false`, and nothing copied: that is not all in it.
    pub fn read(&self, at: u64, into: &mut [u8]) -> bool {
        let from = at.checked_sub(self.first).map(|n| n as usize);
        let Some(from) = from.filter(|n| n.checked_add(into.len()).is_some_and(|e| e <= self.size))
        else {
            return false;
        };
        // SAFETY: within the mapping, which is there while `self` is; `into` is memory of ours. Others write there meanwhile: these are
        // points of a picture, and any value of a byte is one.
        unsafe {
            self.start
                .add(from)
                .copy_to_nonoverlapping(into.as_mut_ptr(), into.len())
        };
        true
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: mapped by `new`, and nobody has a reference into it.
        unsafe { libc::munmap(self.start.cast_mut().cast(), self.size) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_reads_the_same_as_the_file() {
        let path = std::env::temp_dir().join(format!("tg-map-{}", std::process::id()));
        let bytes: Vec<u8> = (0..100_000u32).map(|n| (n * 7 / 3) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let map = Map::new(&File::open(&path).unwrap(), 50_001, 20_000).unwrap();
        std::fs::remove_file(path).unwrap();
        let mut got = [0; 100];
        assert!(map.read(50_001, &mut got));
        assert_eq!(got, bytes[50_001..50_101]);
        assert!(map.read(69_901, &mut got));
        assert_eq!(got, bytes[69_901..70_001]);
        assert!(
            !map.read(69_902, &mut got) && !map.read(10, &mut got) && !map.read(u64::MAX, &mut got)
        );
    }
}
