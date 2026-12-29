//! A line to another program that never makes us wait, not even for the call: one that is busy may have others waiting already.

use std::io;
use std::os::fd::{AsRawFd, FromRawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;

pub fn call(path: &Path) -> io::Result<UnixStream> {
    open(path, libc::SOCK_STREAM)
}

/// Each reading is one message, as the system's log sends them. It may be waited for: the caller says how long
pub fn packets(path: &Path) -> io::Result<UnixStream> {
    let line = open(path, libc::SOCK_SEQPACKET)?;
    line.set_nonblocking(false)?;
    Ok(line)
}

fn open(path: &Path, kind: libc::c_int) -> io::Result<UnixStream> {
    // SAFETY: a new socket, or -1
    let fd = unsafe { libc::socket(libc::AF_UNIX, kind, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: just opened, and nobody else has it
    let line = unsafe { UnixStream::from_raw_fd(fd) };
    line.set_nonblocking(true)?;
    // SAFETY: of these numbers and bytes nothing but zeros is a value
    let mut to: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    to.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let name = path.as_os_str().as_bytes();
    if name.len() >= to.sun_path.len() || name.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    to.sun_path.iter_mut().zip(name).for_each(|(to, b)| *to = *b as libc::c_char);
    // SAFETY: an open socket and a whole address; both calls keep nothing
    let called = unsafe {
        libc::fcntl(line.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) == 0
            && libc::connect(line.as_raw_fd(), (&raw const to).cast(), size_of_val(&to) as libc::socklen_t) == 0
    };
    if called {
        Ok(line)
    } else {
        Err(io::Error::last_os_error())
    }
}
