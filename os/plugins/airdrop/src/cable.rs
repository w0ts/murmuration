//! The page over the USB cable, for a computer that is not in the Wi-Fi of the goggles: its `adb` carries a port of the computer to a
//! socket in our folder. The name in the address line is [`crate::door::CABLE`].

use std::fs::{self, Permissions};
use std::io::{self, ErrorKind};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::Path;

/// In our own folder. The Mac app (tools/mirror, `CablePage.swift`) and tools/web-page.sh know the whole path.
pub const SOCKET: &str = "usb.sock";

/// Also over what a killed run left. Only programs with the system's rights reach it, such as `adb`'s.
pub fn open(file: &Path) -> io::Result<UnixListener> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(file)?;
    fs::set_permissions(file, Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}
