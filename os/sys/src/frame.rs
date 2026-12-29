//! Packets to the hardware address of one device, whatever address the packet itself has; and who sends to a UDP port. Needs
//! root. Only on Linux.

use std::io;
use std::net::Ipv4Addr;

pub type Hardware = [u8; 6];

#[cfg(any(target_os = "linux", target_os = "android"))]
mod system {
    use std::mem::{size_of, zeroed};
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    use super::*;

    /// Of a packet: enough for its first header.
    const HEAD: usize = 20;
    const ICMP: u32 = 1;
    const TCP: u32 = 6;
    const UDP: u32 = 17;
    const MDNS: u32 = 5353;
    /// Of TCP: the first packet of a connection has only the first of them.
    const SYN: u32 = 0x02;
    const SYN_ACK: u32 = 0x12;
    /// Steps of a filter, as in `linux/bpf_common.h`, which libc does not have.
    const BYTE_AT: u16 = 0x30;
    const HALF_BEHIND: u16 = 0x48;
    const BYTE_BEHIND: u16 = 0x50;
    const AND: u16 = 0x54;
    const HEAD_LONG: u16 = 0xb1;
    const IS: u16 = 0x15;
    const KEEP: u16 = 0x06;
    const LONG: libc::socklen_t = size_of::<libc::sockaddr_ll>() as _;

    pub struct Frames {
        socket: OwnedFd,
        interface: u32,
    }

    impl Frames {
        /// Hears only what comes to UDP `port`.
        pub fn open(interface: u32, port: u16) -> io::Result<Self> {
            Self::with(
                interface,
                &mut [
                    // the protocol
                    step(BYTE_AT, 0, 0, 9),
                    step(IS, 0, 4, UDP),
                    // the length of the first header, and the port behind it
                    step(HEAD_LONG, 0, 0, 0),
                    step(HALF_BEHIND, 0, 0, 2),
                    step(IS, 0, 1, port.into()),
                    step(KEEP, 0, 0, HEAD as u32),
                    step(KEEP, 0, 0, 0),
                ],
            )
        }

        /// Hears what somebody begins with: a ping, a new connection, a search for services.
        pub fn first_words(interface: u32) -> io::Result<Self> {
            Self::with(
                interface,
                &mut [
                    step(BYTE_AT, 0, 0, 9),
                    step(IS, 8, 0, ICMP),
                    step(HEAD_LONG, 0, 0, 0),
                    step(IS, 0, 3, TCP),
                    step(BYTE_BEHIND, 0, 0, 13),
                    step(AND, 0, 0, SYN_ACK),
                    step(IS, 3, 4, SYN),
                    step(IS, 0, 3, UDP),
                    step(HALF_BEHIND, 0, 0, 2),
                    step(IS, 0, 1, MDNS),
                    step(KEEP, 0, 0, HEAD as u32),
                    step(KEEP, 0, 0, 0),
                ],
            )
        }

        fn with(interface: u32, steps: &mut [libc::sock_filter]) -> io::Result<Self> {
            let kind = libc::SOCK_DGRAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK;
            // SAFETY: three numbers. With protocol 0 it hears nothing before it has its filter
            let socket = unsafe { libc::socket(libc::AF_PACKET, kind, 0) };
            check(socket as isize)?;
            // SAFETY: it was just opened, and nobody else has it
            let socket = unsafe { OwnedFd::from_raw_fd(socket) };
            let frames = Frames { socket, interface };
            frames.only(steps)?;
            let address = frames.address([0; 6]);
            // SAFETY: the address is borrowed for the call, with its own length
            let bound =
                unsafe { libc::bind(frames.socket.as_raw_fd(), (&raw const address).cast(), LONG) };
            check(bound as isize)?;
            Ok(frames)
        }

        /// The kernel leaves out all others: a video does not wake us.
        fn only(&self, steps: &mut [libc::sock_filter]) -> io::Result<()> {
            let filter = libc::sock_fprog {
                len: steps.len() as u16,
                filter: steps.as_mut_ptr(),
            };
            // SAFETY: the kernel copies the steps during the call; both are alive until then
            let done = unsafe {
                libc::setsockopt(
                    self.socket.as_raw_fd(),
                    libc::SOL_SOCKET,
                    libc::SO_ATTACH_FILTER,
                    (&raw const filter).cast(),
                    size_of::<libc::sock_fprog>() as _,
                )
            };
            check(done as isize)
        }

        fn address(&self, to: Hardware) -> libc::sockaddr_ll {
            // SAFETY: numbers only, for which zero is a value
            let mut address: libc::sockaddr_ll = unsafe { zeroed() };
            address.sll_family = libc::AF_PACKET as _;
            address.sll_protocol = (libc::ETH_P_IP as u16).to_be();
            address.sll_ifindex = self.interface as _;
            address.sll_halen = to.len() as _;
            address.sll_addr[..to.len()].copy_from_slice(&to);
            address
        }

        /// `packet` begins with its IPv4 header.
        pub fn send(&self, to: Hardware, packet: &[u8]) -> io::Result<()> {
            let address = self.address(to);
            // SAFETY: both are borrowed for the call, with their own lengths
            let sent = unsafe {
                libc::sendto(
                    self.socket.as_raw_fd(),
                    packet.as_ptr().cast(),
                    packet.len(),
                    0,
                    (&raw const address).cast(),
                    LONG,
                )
            };
            check(sent)
        }

        /// Who sent the next one. `None`: no more for now.
        pub fn sender(&self) -> io::Result<Option<(Ipv4Addr, Hardware)>> {
            let mut head = [0; HEAD];
            let mut from = self.address([0; 6]);
            let mut long = LONG;
            // SAFETY: the kernel writes no more than the lengths it is given
            let got = unsafe {
                libc::recvfrom(
                    self.socket.as_raw_fd(),
                    head.as_mut_ptr().cast(),
                    HEAD,
                    0,
                    (&raw mut from).cast(),
                    &raw mut long,
                )
            };
            match check(got) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                done => done?,
            }
            let [.., a, b, c, d, _, _, _, _] = head;
            let mut hardware = [0; 6];
            hardware.copy_from_slice(&from.sll_addr[..6]);
            Ok(Some((Ipv4Addr::new(a, b, c, d), hardware)))
        }
    }

    const fn step(code: u16, jt: u8, jf: u8, k: u32) -> libc::sock_filter {
        libc::sock_filter { code, jt, jf, k }
    }

    fn check(done: isize) -> io::Result<()> {
        if done < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod system {
    use super::*;

    pub struct Frames {}

    impl Frames {
        pub fn open(_: u32, _: u16) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn first_words(_: u32) -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn send(&self, _: Hardware, _: &[u8]) -> io::Result<()> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn sender(&self) -> io::Result<Option<(Ipv4Addr, Hardware)>> {
            Ok(None)
        }
    }
}

pub use system::Frames;
