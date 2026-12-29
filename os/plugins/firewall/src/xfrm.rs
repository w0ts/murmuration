//! Policies of the kernel's IPsec part (XFRM), asked for by netlink and not by `ip`: the goggles' one is from 2017 and cannot
//! take many at once (`-batch`), and some 140 programs every 10 s would be too much. Only policies about what comes in.

use std::io;

use crate::nets::Net;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Tcp = 6,
    Udp = 17,
}

/// Which packets that come in. IPv4 only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packets {
    pub from: Net,
    pub to: Net,
    /// `None`: all.
    pub port: Option<(Kind, u16)>,
}

/// What happens to them, until it ends by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub pass: bool,
    /// A smaller one is asked first.
    pub priority: u32,
    pub seconds: u64,
}

/// The kernel, or a test's.
pub trait Policies: Send {
    fn set(&mut self, packets: &Packets, rule: Rule) -> io::Result<()>;
    /// One that has ended by itself is no fault.
    fn remove(&mut self, packets: &Packets) -> io::Result<()>;
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod socket {
    use std::io;
    use std::os::fd::OwnedFd;
    use std::time::Duration;

    use rustix::io::Errno;
    use rustix::net::netlink::{SocketAddrNetlink, XFRM};
    use rustix::net::sockopt::{set_socket_timeout, Timeout};
    use rustix::net::{bind, recv, sendto, socket_with};
    use rustix::net::{AddressFamily, RecvFlags, SendFlags, SocketFlags, SocketType};

    use super::{Packets, Policies, Rule};
    use crate::wire::{heard, Heard};
    use crate::xfrm_wire::{delete, update};

    /// The kernel answers before the question has returned. This is for one that does not.
    const LONGEST: Duration = Duration::from_millis(300);

    /// Opened at the first use: without Network and the switch the kernel is not asked for anything.
    #[derive(Default)]
    pub struct Kernel {
        socket: Option<OwnedFd>,
        number: u32,
    }

    fn open() -> io::Result<OwnedFd> {
        let (raw, flags) = (SocketType::RAW, SocketFlags::CLOEXEC);
        let socket = socket_with(AddressFamily::NETLINK, raw, flags, Some(XFRM))?;
        bind(&socket, &SocketAddrNetlink::new(0, 0))?;
        set_socket_timeout(&socket, Timeout::Recv, Some(LONGEST))?;
        set_socket_timeout(&socket, Timeout::Send, Some(LONGEST))?;
        Ok(socket)
    }

    fn ask(socket: &OwnedFd, message: &[u8]) -> io::Result<i32> {
        let kernel = SocketAddrNetlink::new(0, 0);
        sendto(socket, message, SendFlags::empty(), &kernel)?;
        let mut room = [0; 1024];
        let (length, _) = recv(socket, &mut room, RecvFlags::empty())?;
        match heard(&room[..length]).first() {
            Some(Heard::Answer(code)) => Ok(*code),
            _ => Err(io::Error::other("the kernel gave no answer")),
        }
    }

    impl Kernel {
        fn tell(&mut self, message: impl Fn(u32) -> Vec<u8>) -> io::Result<()> {
            let socket = match self.socket.take() {
                Some(socket) => socket,
                None => open()?,
            };
            self.number = self.number.wrapping_add(1);
            // after a fault here the next one gets a new socket: a late answer would be taken for its own
            let code = ask(&socket, &message(self.number))?;
            self.socket = Some(socket);
            if code == 0 {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(-code))
            }
        }
    }

    impl Policies for Kernel {
        fn set(&mut self, packets: &Packets, rule: Rule) -> io::Result<()> {
            self.tell(|number| update(number, packets, rule))
        }

        fn remove(&mut self, packets: &Packets) -> io::Result<()> {
            match self.tell(|number| delete(number, packets)) {
                Err(e) if e.raw_os_error() == Some(Errno::NOENT.raw_os_error()) => Ok(()),
                done => done,
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod socket {
    use std::io;

    use super::{Packets, Policies, Rule};

    /// Other systems have none.
    #[derive(Default)]
    pub struct Kernel;

    impl Policies for Kernel {
        fn set(&mut self, _: &Packets, _: Rule) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn remove(&mut self, _: &Packets) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

pub use socket::Kernel;
