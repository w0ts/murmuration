//! The kernel's queue: it holds a packet until this says whether it passes. Without a listener, or with a full queue, the
//! kernel lets everything pass (the rule's `--queue-bypass`, and "fail open" here).

/// Any number nobody else uses.
pub const NUMBER: u16 = 7351;

#[cfg(any(target_os = "linux", target_os = "android"))]
mod socket {
    use std::io;
    use std::os::fd::OwnedFd;
    use std::time::Duration;

    use rustix::io::Errno;
    use rustix::net::netlink::{SocketAddrNetlink, NETFILTER};
    use rustix::net::sockopt::{set_socket_recv_buffer_size, set_socket_timeout, Timeout};
    use rustix::net::{bind, recv, sendto, socket_with};
    use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType};

    use crate::wire::{heard, requests, verdict, Heard};

    /// How long [`Queue::next`] waits: the thread looks whether it has to end.
    const WAIT: Duration = Duration::from_millis(200);
    const ROOM: usize = 1024 * 1024;

    pub struct Queue(OwnedFd);

    impl Queue {
        pub fn open() -> io::Result<Self> {
            let raw = SocketType::RAW;
            let flags = SocketFlags::CLOEXEC;
            let socket = socket_with(AddressFamily::NETLINK, raw, flags, Some(NETFILTER))?;
            bind(&socket, &SocketAddrNetlink::new(0, 0))?;
            set_socket_timeout(&socket, Timeout::Recv, Some(WAIT))?;
            set_socket_recv_buffer_size(&socket, ROOM)?;
            let queue = Queue(socket);
            for request in requests() {
                queue.send(&request)?;
                queue.answer()?;
            }
            Ok(queue)
        }

        fn send(&self, message: &[u8]) -> io::Result<()> {
            let kernel = SocketAddrNetlink::new(0, 0);
            sendto(&self.0, message, SendFlags::empty(), &kernel)?;
            Ok(())
        }

        fn answer(&self) -> io::Result<()> {
            let mut room = [0; 8192];
            let (length, _) = recv(&self.0, &mut room, RecvFlags::empty())?;
            match heard(&room[..length]).first() {
                Some(Heard::Answer(0)) => Ok(()),
                Some(Heard::Answer(e)) => Err(io::Error::from_raw_os_error(-e)),
                _ => Err(io::Error::other("the kernel's queue gave no answer")),
            }
        }

        /// Asks `judge` about what came: the packet, and whether it came in.
        pub fn next(&self, mut judge: impl FnMut(&[u8], bool) -> bool) -> io::Result<()> {
            let mut room = [0; 8192];
            let length = match recv(&self.0, &mut room, RecvFlags::empty()) {
                Ok((length, _)) => length,
                // nothing came, or too much at once: the kernel let that pass
                Err(Errno::AGAIN | Errno::INTR | Errno::NOBUFS) => return Ok(()),
                Err(e) => return Err(e.into()),
            };
            for one in heard(&room[..length]) {
                if let Heard::Packet { id, incoming, data } = one {
                    self.send(&verdict(id, judge(data, incoming)))?;
                }
            }
            Ok(())
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod socket {
    use std::io;

    /// Other systems have none.
    pub struct Queue;

    impl Queue {
        pub fn open() -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn next(&self, _: impl FnMut(&[u8], bool) -> bool) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

pub use socket::Queue;
