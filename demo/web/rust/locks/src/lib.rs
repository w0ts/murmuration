//! File::try_lock_shared for emscripten: Rust's own library says there that it is not supported. The page has a flock (web/c/page.c).

use std::fs::{File, TryLockError};
use std::io::{Error, ErrorKind};
use std::os::fd::AsRawFd;

pub fn try_lock_shared(file: &File) -> Result<(), TryLockError> {
    // SAFETY: an open file, and two numbers
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) } == 0 {
        return Ok(());
    }
    let why = Error::last_os_error();
    Err(if why.kind() == ErrorKind::WouldBlock { TryLockError::WouldBlock } else { TryLockError::Error(why) })
}
