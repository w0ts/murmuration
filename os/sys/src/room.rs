//! How much is free on a storage.

use std::ffi::CString;
use std::io;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

/// Bytes that a program may still write there.
pub fn left(path: &Path) -> io::Result<u64> {
    let path = CString::new(path.as_os_str().as_bytes())?;
    let mut about = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a C string and room for the answer; the function keeps neither.
    if unsafe { libc::statvfs(path.as_ptr(), about.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: it is filled in, as the answer says.
    let about = unsafe { about.assume_init() };
    Ok((about.f_bavail as u64).saturating_mul(about.f_frsize as u64))
}
