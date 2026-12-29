//! core.display's overlay card (device/sdk/tg_popup.h): a picture of ours over whatever the screen shows, that never takes a key.
//! It is shown while somebody holds the lock beside its file. There is one; a receiver takes it when Home does not.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::atomic::{fence, AtomicU32, Ordering};

use crate::contract::{FILE_OVERLAY, FILE_OVERLAY_LOCK, PATH_RUN};
use crate::{tg, tg_ui_close, tg_ui_open_canvas, tg_ui_pixels, Borrowed, Canvas, HEIGHT, WIDTH};

const MAGIC: u32 = 0x3250_4754;
/// `tg_popup_hdr`, in words: magic, seq, x, y, w, h, and what changed: x0, y0, x1, y1
const HEADER: usize = 10;
const SEQ: usize = 1;
const DIRTY: usize = 6;

/// The file, in memory. core.display reads it at any time: every word is an atomic one
struct Frame {
    words: NonNull<AtomicU32>,
    len: usize,
    at: (i32, i32, i32, i32),
    /// Which file it is
    file: (u64, u64),
}

impl Frame {
    /// `tmp`: a new file that nobody has yet. Written whole before it is mapped: with a hole in it, the first touch on a full
    /// storage would end the program (SIGBUS). This way it is an error
    fn new(tmp: &PathBuf, at: (i32, i32, i32, i32)) -> io::Result<Self> {
        let len = HEADER + (at.2 * at.3) as usize;
        let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(true).mode(0o644).custom_flags(libc::O_NOFOLLOW).open(tmp)?;
        file.write_all(&vec![0; len * 4])?;
        let is = file.metadata()?;
        // SAFETY: a new place for the whole of an open file; the mapping outlives the descriptor
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len * 4, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, file.as_raw_fd(), 0) };
        if p == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let words = NonNull::new(p.cast()).ok_or(io::ErrorKind::OutOfMemory)?;
        let frame = Self { words, len, at, file: (is.dev(), is.ino()) };
        for (word, v) in frame.words().iter().zip([MAGIC, 0, at.0 as u32, at.1 as u32, at.2 as u32, at.3 as u32]) {
            word.store(v, Ordering::Relaxed);
        }
        Ok(frame)
    }

    fn words(&self) -> &[AtomicU32] {
        // SAFETY: mapped as long as `self` lives, zeros at first, and aligned as every mapping is
        unsafe { std::slice::from_raw_parts(self.words.as_ptr(), self.len) }
    }

    /// The upper left of `canvas`, straight alpha, as wide as the frame. Whether anything changed
    fn write(&self, canvas: &[u32]) -> bool {
        let (head, pixels) = self.words().split_at(HEADER);
        let (w, h) = (self.at.2 as usize, self.at.3 as usize);
        let seq = head[SEQ].load(Ordering::Relaxed);
        head[SEQ].store(seq.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
        for (y, (to, from)) in pixels.chunks_exact(w).zip(canvas.as_chunks::<{ WIDTH as usize }>().0).enumerate() {
            for (x, (to, from)) in to.iter().zip(from).enumerate() {
                let new = premultiplied(*from);
                if to.load(Ordering::Relaxed) != new {
                    to.store(new, Ordering::Relaxed);
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y + 1);
                }
            }
        }
        if x1 == 0 && seq != 0 {
            head[SEQ].store(seq, Ordering::Release);
            return false;
        }
        if seq == 0 {
            (x0, y0, x1, y1) = (0, 0, w, h);
        }
        for (word, v) in head[DIRTY..].iter().zip([x0, y0, x1, y1]) {
            word.store(v as u32, Ordering::Relaxed);
        }
        // 0 is "no frame yet"
        head[SEQ].store(seq.wrapping_add(2).max(2), Ordering::Release);
        true
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        // SAFETY: mapped by new(), and this is its last use
        unsafe { libc::munmap(self.words.as_ptr().cast(), self.len * 4) };
    }
}

fn premultiplied(p: u32) -> u32 {
    let a = p >> 24;
    let one = |shift: u32| (((p >> shift & 255) * a + 127) / 255) << shift;
    match a {
        255 => p,
        _ => a << 24 | one(16) | one(8) | one(0),
    }
}

/// A canvas that nobody sees, and what of it is on the card
pub struct Card {
    ui: Borrowed<'static>,
    file: PathBuf,
    lock_file: PathBuf,
    lock: Option<File>,
    frame: Option<Frame>,
}

impl Card {
    pub fn new() -> Option<Self> {
        // SAFETY: the toolkit copies the name; NULL means that there is no memory or no font. Nobody else has it
        let ui = unsafe { Borrowed::new(tg_ui_open_canvas(c"home".as_ptr())) }?;
        let run = tg::path(PATH_RUN);
        Some(Self { ui, file: run.join(FILE_OVERLAY), lock_file: run.join(FILE_OVERLAY_LOCK), lock: None, frame: None })
    }

    /// Whether the card is ours
    pub fn take(&mut self) -> bool {
        if self.lock.is_none() {
            let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o644).open(&self.lock_file);
            self.lock = file.ok().filter(tg::lock);
            if self.lock.is_some() {
                // what somebody before us left would be shown until our first frame
                let _ = fs::remove_file(&self.file);
            }
        }
        self.lock.is_some()
    }

    pub fn is_ours(&self) -> bool {
        self.lock.is_some()
    }

    /// What we showed last is still what the card shows
    pub fn is_shown(&self) -> bool {
        self.lock.is_some() && self.is_there()
    }

    fn is_there(&self) -> bool {
        self.frame.as_ref().is_some_and(|f| fs::metadata(&self.file).is_ok_and(|m| (m.dev(), m.ino()) == f.file))
    }

    /// It is gone from the screen. A file that is not ours stays: a receiver's, that was shown while we stood still
    pub fn give(&mut self) {
        if self.is_there() {
            let _ = fs::remove_file(&self.file);
        }
        self.frame = None;
        self.lock = None;
    }

    pub fn canvas(&mut self) -> &mut impl Canvas {
        &mut self.ui
    }

    /// What is in the canvas' upper left corner, `w` x `h`, is shown at `x`, `y`
    pub fn show(&mut self, (x, y, w, h): (i32, i32, i32, i32)) -> io::Result<()> {
        if self.lock.is_none() || w <= 0 || h <= 0 || w > WIDTH || h > HEIGHT {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // SAFETY: the canvas is open
        let all = unsafe { tg_ui_pixels(self.ui.ui.as_ptr()) };
        let all = NonNull::new(all).ok_or(io::ErrorKind::OutOfMemory)?;
        // SAFETY: the canvas is as large as this, and nobody draws while `self` is borrowed
        let canvas = unsafe { std::slice::from_raw_parts(all.as_ptr(), (WIDTH * HEIGHT) as usize) };
        if let Some(frame) = self.frame.as_ref().filter(|f| f.at == (x, y, w, h) && self.is_there()) {
            frame.write(canvas);
            return Ok(());
        }
        // whole before core.display sees it
        let tmp = self.file.with_file_name("overlay.home");
        let new = Frame::new(&tmp, (x, y, w, h)).and_then(|frame| {
            frame.write(canvas);
            fs::rename(&tmp, &self.file).map(|()| frame)
        });
        self.frame = Some(new.inspect_err(|_| {
            // half of it would keep the last room of a full storage
            let _ = fs::remove_file(&tmp);
        })?);
        Ok(())
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        self.give();
        // SAFETY: opened by new(), and this is its last use
        unsafe { tg_ui_close(self.ui.ui.as_ptr()) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_as_core_display_reads_it() {
        let tmp = std::env::temp_dir().join(format!("home-card-{}", std::process::id()));
        let large = Frame::new(&tmp, (0, 0, 1400, 160)).unwrap();
        let is = fs::metadata(&tmp).unwrap();
        assert!(is.blocks() * 512 >= is.len(), "a hole: on a full storage it would end Home");
        drop(large);
        let frame = Frame::new(&tmp, (7, 9, 3, 2)).unwrap();
        let mut canvas = vec![0u32; WIDTH as usize * 2];
        canvas[1] = 0x80ff_0040;
        assert!(frame.write(&canvas));
        let words = || fs::read(&tmp).unwrap().chunks(4).map(|b| u32::from_ne_bytes(b.try_into().unwrap())).collect::<Vec<_>>();
        assert_eq!(words(), [MAGIC, 2, 7, 9, 3, 2, 0, 0, 3, 2, 0, 0x8080_0020, 0, 0, 0, 0]);
        assert!(!frame.write(&canvas));
        canvas[WIDTH as usize + 2] = 0xff01_0203;
        assert!(frame.write(&canvas));
        assert_eq!(words(), [MAGIC, 4, 7, 9, 3, 2, 2, 1, 3, 2, 0, 0x8080_0020, 0, 0, 0, 0xff01_0203]);
        fs::remove_file(&tmp).unwrap();
    }
}
