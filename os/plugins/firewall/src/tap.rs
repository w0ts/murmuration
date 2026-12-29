//! The frames of one network device: all that go in and out are seen, and we can send our own. And the kernel's word when a
//! way changes.

#[cfg(any(target_os = "linux", target_os = "android"))]
mod socket {
    use std::io;
    use std::net::{IpAddr, Ipv4Addr};
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::time::Duration;

    use nix::ifaddrs::getifaddrs;
    use nix::sys::socket::{bind, recvfrom, LinkAddr};
    use rustix::io::Errno;
    use rustix::net::netlink::SocketAddrNetlink;
    use rustix::net::sockopt::{set_socket_recv_buffer_size, set_socket_recv_buffer_size_force};
    use rustix::net::sockopt::{set_socket_timeout, Timeout};
    use rustix::net::{eth, recv, send, socket_with};
    use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType};

    use crate::frame::Mac;

    /// Long ones are not cut yet.
    const LONGEST: usize = 65536 + 64;
    const ROOM: usize = 4 * 1024 * 1024;
    /// `PACKET_OUTGOING`
    const OUTGOING: u8 = 4;
    /// `RTMGRP_IPV4_IFADDR` and `RTMGRP_IPV4_ROUTE`
    const CHANGES: u32 = 0x10 | 0x40;

    pub struct Tap {
        socket: OwnedFd,
        device: usize,
        pub mac: Mac,
        room: Vec<u8>,
    }

    impl Tap {
        pub fn open(device: &str, wait: Duration) -> io::Result<Self> {
            let link = getifaddrs()?
                .filter(|a| a.interface_name == device)
                .find_map(|a| a.address?.as_link_addr().copied())
                .ok_or(io::ErrorKind::NotFound)?;
            let mac = link.addr().ok_or(io::ErrorKind::Unsupported)?;
            let raw = SocketType::RAW;
            let flags = SocketFlags::CLOEXEC;
            let socket = socket_with(AddressFamily::PACKET, raw, flags, Some(eth::ALL))?;
            bind(socket.as_raw_fd(), &link)?;
            set_socket_timeout(&socket, Timeout::Recv, Some(wait))?;
            // more than others may have; what the kernel allows is enough too
            set_socket_recv_buffer_size_force(&socket, ROOM)
                .or_else(|_| set_socket_recv_buffer_size(&socket, ROOM))?;
            Ok(Tap {
                socket,
                device: link.ifindex(),
                mac,
                room: vec![0; LONGEST],
            })
        }

        /// The next frame, and whether it goes out. `None`: nothing came.
        pub fn next(&mut self) -> io::Result<Option<(&[u8], bool)>> {
            use nix::errno::Errno;
            let got = recvfrom::<LinkAddr>(self.socket.as_raw_fd(), &mut self.room);
            let (length, from) = match got {
                Ok(got) => got,
                Err(Errno::EAGAIN | Errno::EINTR | Errno::ENOBUFS) => return Ok(None),
                Err(e) => return Err(e.into()),
            };
            // from before it was bound to the device
            let from = from.filter(|f| f.ifindex() == self.device);
            Ok(from.map(|f| (&self.room[..length], f.pkttype() == OUTGOING)))
        }

        /// A full device loses it, as it does with everybody's.
        pub fn send(&self, frame: &[u8]) -> io::Result<()> {
            match send(&self.socket, frame, SendFlags::empty()) {
                Ok(_) | Err(Errno::NOBUFS | Errno::AGAIN | Errno::INTR | Errno::MSGSIZE) => Ok(()),
                Err(e) => Err(e.into()),
            }
        }
    }

    /// All IPv4 addresses of the goggles.
    pub fn own() -> io::Result<Vec<IpAddr>> {
        let all = getifaddrs()?.filter_map(|a| Some(a.address?.as_sockaddr_in()?.ip()));
        Ok(all.map(|a: Ipv4Addr| a.into()).collect())
    }

    pub struct Changes(OwnedFd);

    impl Changes {
        pub fn open(wait: Duration) -> io::Result<Self> {
            let raw = SocketType::RAW;
            let flags = SocketFlags::CLOEXEC;
            // its protocol 0 is about routes
            let socket = socket_with(AddressFamily::NETLINK, raw, flags, None)?;
            rustix::net::bind(&socket, &SocketAddrNetlink::new(0, CHANGES))?;
            set_socket_timeout(&socket, Timeout::Recv, Some(wait))?;
            Ok(Changes(socket))
        }
        /// Until something changes, or for a while.
        pub fn wait(&self) -> io::Result<()> {
            let mut room = [0; 8192];
            match recv(&self.0, &mut room, RecvFlags::empty()) {
                Ok(_) | Err(Errno::AGAIN | Errno::INTR | Errno::NOBUFS) => Ok(()),
                Err(e) => Err(e.into()),
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod socket {
    use std::io::{self, ErrorKind::Unsupported};
    use std::net::IpAddr;
    use std::time::Duration;

    use crate::frame::Mac;

    /// Other systems have none.
    pub struct Tap {
        pub mac: Mac,
    }
    impl Tap {
        pub fn open(_: &str, _: Duration) -> io::Result<Self> {
            Err(Unsupported.into())
        }
        pub fn next(&mut self) -> io::Result<Option<(&[u8], bool)>> {
            Err(Unsupported.into())
        }
        pub fn send(&self, _: &[u8]) -> io::Result<()> {
            Err(Unsupported.into())
        }
    }
    pub fn own() -> io::Result<Vec<IpAddr>> {
        Err(Unsupported.into())
    }
    pub struct Changes;
    impl Changes {
        pub fn open(_: Duration) -> io::Result<Self> {
            Err(Unsupported.into())
        }
        pub fn wait(&self) -> io::Result<()> {
            Err(Unsupported.into())
        }
    }
}

pub use socket::{own, Changes, Tap};
