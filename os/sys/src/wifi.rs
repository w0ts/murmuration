//! Asks hostapd and wpa_supplicant over their control sockets, as `hostapd_cli` and `wpa_cli` do. Those would write a
//! socket of their own to the flash for each question.

use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::Path;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

const ANSWER_MAX: usize = 16 * 1024;

static NEXT: AtomicU32 = AtomicU32::new(0);

/// `patience`: for the answer.
pub fn ask(socket: &Path, what: &str, patience: Duration) -> io::Result<String> {
    let own = Own::new()?;
    own.socket.connect(socket)?;
    // one that no longer reads fails this question and does not hold up everything else
    own.socket.set_nonblocking(true)?;
    own.socket.send(what.as_bytes())?;
    own.socket.set_nonblocking(false)?;
    own.socket.set_read_timeout(Some(patience))?;
    let mut answer = vec![0; ANSWER_MAX];
    let n = own.socket.recv(&mut answer)?;
    Ok(String::from_utf8_lossy(&answer[..n]).into_owned())
}

/// Of a `key=value` line. A name of a network may hold any text, so only at the start of a line.
pub fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines()
        .find_map(|line| line.strip_prefix(key)?.strip_prefix('='))
        .map(str::trim_end)
}

/// The address the answer goes to.
pub struct Own {
    pub socket: UnixDatagram,
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    file: PathBuf,
}

fn own_name() -> String {
    format!(
        "tg-wifi-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(any(target_os = "linux", target_os = "android"))]
impl Own {
    /// A name that no filesystem holds.
    pub fn new() -> io::Result<Self> {
        #[cfg(target_os = "android")]
        use std::os::android::net::SocketAddrExt;
        #[cfg(target_os = "linux")]
        use std::os::linux::net::SocketAddrExt;
        let address = std::os::unix::net::SocketAddr::from_abstract_name(own_name())?;
        Ok(Own {
            socket: UnixDatagram::bind_addr(&address)?,
        })
    }
}

/// For the tests on a Mac, which has no such names.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
impl Own {
    pub fn new() -> io::Result<Self> {
        let file = std::env::temp_dir().join(own_name());
        Ok(Own {
            socket: UnixDatagram::bind(&file)?,
            file,
        })
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
impl Drop for Own {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}
