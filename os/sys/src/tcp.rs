//! What the system knows of the way to the other side of a connection.

use std::net::TcpStream;
use std::time::Duration;

/// Of the way there and back, by the system's own count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Way {
    /// There and back, smoothed.
    pub takes: Duration,
    /// So many packets had to be sent once more since the connection began.
    pub again: u32,
}

/// The front of the kernel's `tcp_info`, which only ever grows at its end: 8 bytes, then numbers of 32 bits.
#[cfg(any(target_os = "linux", target_os = "android"))]
const WORDS: usize = 26;
/// `tcpi_rtt`, in microseconds.
#[cfg(any(target_os = "linux", target_os = "android"))]
const TAKES: usize = 17;
/// `tcpi_total_retrans`.
#[cfg(any(target_os = "linux", target_os = "android"))]
const AGAIN: usize = 25;

/// `None`: the system does not tell.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn way(stream: &TcpStream) -> Option<Way> {
    use std::os::fd::AsRawFd;
    let mut all = [0u32; WORDS];
    let mut size = size_of_val(&all) as libc::socklen_t;
    // SAFETY: the socket is open, and the system writes at most `size` bytes into `all`, for which any bits are a value.
    let done = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::IPPROTO_TCP,
            libc::TCP_INFO,
            all.as_mut_ptr().cast(),
            &mut size,
        )
    };
    (done == 0 && size as usize == size_of_val(&all)).then(|| Way {
        takes: Duration::from_micros(all[TAKES].into()),
        again: all[AGAIN],
    })
}

/// So many bytes are still here: not sent yet, or the other side has not said that it has them. `None`: the system does not tell.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn held(stream: &TcpStream) -> Option<usize> {
    use std::os::fd::AsRawFd;
    let mut held: libc::c_int = 0;
    // SAFETY: the socket is open, and the system writes one `int` into `held`. For a socket this is `SIOCOUTQ`.
    let done = unsafe { libc::ioctl(stream.as_raw_fd(), libc::TIOCOUTQ, &mut held) };
    usize::try_from(held).ok().filter(|_| done == 0)
}

/// The Mac counts in another way, and nobody asks there.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn way(_: &TcpStream) -> Option<Way> {
    None
}

/// See [`way`].
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn held(_: &TcpStream) -> Option<usize> {
    None
}

#[cfg(test)]
#[cfg(any(target_os = "linux", target_os = "android"))]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    use super::*;

    #[test]
    fn what_the_other_side_does_not_take_is_still_here() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut theirs = listener.accept().unwrap().0;
        assert_eq!(held(&ours), Some(0));
        ours.set_nonblocking(true).unwrap();
        let mut sent = 0;
        while let Ok(some) = ours.write(&[0; 4096]) {
            sent += some;
        }
        let waits = held(&ours).unwrap();
        assert!(waits > 0 && waits <= sent, "{waits} of {sent}");
        theirs.read_exact(&mut vec![0; sent]).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while held(&ours) != Some(0) {
            assert!(Instant::now() < end, "{:?} still here", held(&ours));
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_way_on_this_computer_is_short_and_loses_nothing() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut ours = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut theirs = listener.accept().unwrap().0;
        ours.write_all(b"there").unwrap();
        theirs.read_exact(&mut [0; 5]).unwrap();
        theirs.write_all(b"back").unwrap();
        ours.read_exact(&mut [0; 4]).unwrap();
        let way = way(&ours).unwrap();
        assert!(way.takes > Duration::ZERO && way.takes < Duration::from_secs(1));
        assert_eq!(way.again, 0);
    }
}
