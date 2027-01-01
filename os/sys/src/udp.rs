//! UDP that tells on which network a packet came, and answers from the address it was sent to.

use std::ffi::{c_int, c_void};
use std::io;
use std::mem::zeroed;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::os::fd::AsRawFd;

/// How a packet came.
#[derive(Clone, Copy, Debug)]
pub struct Way {
    pub from: SocketAddrV4,
    /// This device's address on the network it came from, also when it was sent to everyone there.
    pub to: Ipv4Addr,
    /// The network interface's number, see [`interface`].
    pub interface: u32,
}

/// Room for one `in_pktinfo` with its header, aligned as the header has to be.
#[repr(C)]
union Control {
    bytes: [u8; 64],
    header: libc::cmsghdr,
}

/// `None`: there is no network interface with this name.
pub fn interface(name: &str) -> Option<u32> {
    let name = std::ffi::CString::new(name).ok()?;
    // SAFETY: the name is a C string.
    Some(unsafe { libc::if_nametoindex(name.as_ptr()) }).filter(|n| *n != 0)
}

/// From here on the socket only hears and speaks on this network interface, whatever address a packet has.
pub fn only_on(socket: &impl AsRawFd, interface: &str) -> io::Result<()> {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        // SAFETY: the pointer and the size are those of the name, which the kernel only reads.
        let done = unsafe {
            libc::setsockopt(
                socket.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_BINDTODEVICE,
                interface.as_ptr().cast(),
                interface.len() as libc::socklen_t,
            )
        };
        if done < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    // a Mac has no such thing, and only the tests run there: refused, so that nobody takes it for done
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    {
        let _ = (socket.as_raw_fd(), interface);
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Needed once before [`receive`].
pub fn tell_the_way(socket: &UdpSocket) -> io::Result<()> {
    let on: c_int = 1;
    let size = size_of::<c_int>() as libc::socklen_t;
    let value = (&raw const on).cast();
    // SAFETY: the socket is open, and the value is an int of this size.
    let done = unsafe {
        libc::setsockopt(
            socket.as_raw_fd(),
            libc::IPPROTO_IP,
            libc::IP_PKTINFO,
            value,
            size,
        )
    };
    if done < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// One packet, without waiting. `Ok(None)`: it was too long for `into`, or did not tell its way.
pub fn receive(socket: &UdpSocket, into: &mut [u8]) -> io::Result<Option<(usize, Way)>> {
    let mut part = libc::iovec {
        iov_base: into.as_mut_ptr().cast(),
        iov_len: into.len(),
    };
    let mut control = Control { bytes: [0; 64] };
    // SAFETY: for these two all zeros is a valid value.
    let (mut from, mut message): (libc::sockaddr_in, libc::msghdr) =
        unsafe { (zeroed(), zeroed()) };
    message.msg_name = (&raw mut from).cast();
    message.msg_namelen = size_of::<libc::sockaddr_in>() as libc::socklen_t;
    message.msg_iov = &mut part;
    message.msg_iovlen = 1;
    message.msg_control = (&raw mut control).cast();
    message.msg_controllen = size_of::<Control>() as _;
    // SAFETY: the message points to memory of ours with its right sizes, all of it alive through the call.
    let n = unsafe { libc::recvmsg(socket.as_raw_fd(), &mut message, libc::MSG_DONTWAIT) };
    if n < 0 {
        return Err(io::Error::last_os_error());
    }
    let cut = message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0;
    if cut || c_int::from(from.sin_family) != libc::AF_INET {
        return Ok(None);
    }
    let from = SocketAddrV4::new(
        Ipv4Addr::from(u32::from_be(from.sin_addr.s_addr)),
        u16::from_be(from.sin_port),
    );
    Ok(packet_info(&message).map(|info| {
        let to = Ipv4Addr::from(u32::from_be(ours(&info).s_addr));
        (
            n as usize,
            Way {
                from,
                to,
                interface: info.ipi_ifindex as u32,
            },
        )
    }))
}

/// Our own address, also for a question to everybody.
#[cfg(not(target_os = "macos"))]
fn ours(info: &libc::in_pktinfo) -> libc::in_addr {
    info.ipi_spec_dst
}

/// Only the tests run there. A Mac leaves the other field empty; this one is where the packet was sent to.
#[cfg(target_os = "macos")]
fn ours(info: &libc::in_pktinfo) -> libc::in_addr {
    info.ipi_addr
}

/// `message` is one that the system just filled.
fn packet_info(message: &libc::msghdr) -> Option<libc::in_pktinfo> {
    // SAFETY: the system filled the control part, and the walk stays within the length it set.
    let mut header = unsafe { libc::CMSG_FIRSTHDR(message) };
    while !header.is_null() {
        // SAFETY: not null, so a whole header lies there.
        let (level, kind) = unsafe { ((*header).cmsg_level, (*header).cmsg_type) };
        if level == libc::IPPROTO_IP && kind == libc::IP_PKTINFO {
            // SAFETY: a header of this kind has an `in_pktinfo` behind it; it was not cut, `receive` looked.
            return Some(unsafe {
                libc::CMSG_DATA(header)
                    .cast::<libc::in_pktinfo>()
                    .read_unaligned()
            });
        }
        // SAFETY: as for the first.
        header = unsafe { libc::CMSG_NXTHDR(message, header) };
    }
    None
}

/// Back the way it came. A full send buffer loses it, as the network may.
pub fn answer(socket: &UdpSocket, way: &Way, text: &[u8]) -> io::Result<()> {
    let mut part = libc::iovec {
        iov_base: text.as_ptr().cast::<c_void>().cast_mut(),
        iov_len: text.len(),
    };
    let mut control = Control { bytes: [0; 64] };
    // SAFETY: for these three all zeros is a valid value.
    let (mut to, mut info, mut message): (libc::sockaddr_in, libc::in_pktinfo, libc::msghdr) =
        unsafe { (zeroed(), zeroed(), zeroed()) };
    to.sin_family = libc::AF_INET as libc::sa_family_t;
    to.sin_port = way.from.port().to_be();
    to.sin_addr.s_addr = u32::from(*way.from.ip()).to_be();
    info.ipi_ifindex = way.interface as _;
    info.ipi_spec_dst.s_addr = u32::from(way.to).to_be();
    message.msg_name = (&raw mut to).cast();
    message.msg_namelen = size_of::<libc::sockaddr_in>() as libc::socklen_t;
    message.msg_iov = &mut part;
    message.msg_iovlen = 1;
    message.msg_control = (&raw mut control).cast();
    let size = size_of::<libc::in_pktinfo>() as libc::c_uint;
    // SAFETY: only computes sizes.
    let (space, len) = unsafe { (libc::CMSG_SPACE(size), libc::CMSG_LEN(size)) };
    assert!(space as usize <= size_of::<Control>());
    message.msg_controllen = space as _;
    // SAFETY: the control part has room for this one header and its data, as just checked.
    unsafe {
        let header = libc::CMSG_FIRSTHDR(&message);
        (*header).cmsg_level = libc::IPPROTO_IP;
        (*header).cmsg_type = libc::IP_PKTINFO;
        (*header).cmsg_len = len as _;
        libc::CMSG_DATA(header)
            .cast::<libc::in_pktinfo>()
            .write_unaligned(info);
    }
    // SAFETY: the message points to memory of ours with its right sizes, alive through the call; the text is only read.
    if unsafe { libc::sendmsg(socket.as_raw_fd(), &message, libc::MSG_DONTWAIT) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn socket(address: &str) -> UdpSocket {
        let socket = UdpSocket::bind(address).unwrap();
        socket
            .set_read_timeout(Some(std::time::Duration::from_secs(5)))
            .unwrap();
        socket
    }

    fn lo() -> u32 {
        interface("lo").or_else(|| interface("lo0")).unwrap()
    }

    #[test]
    fn it_tells_the_way_and_answers_back() {
        let (here, pc) = (socket("0.0.0.0:0"), socket("127.0.0.1:0"));
        tell_the_way(&here).unwrap();
        let port = here.local_addr().unwrap().port();
        pc.send_to(b"hello", ("127.0.0.1", port)).unwrap();
        here.peek_from(&mut [0; 8]).unwrap();
        let mut got = [0; 8];
        let (n, way) = receive(&here, &mut got).unwrap().unwrap();
        assert_eq!(
            (&got[..n], way.to, way.interface),
            (&b"hello"[..], Ipv4Addr::LOCALHOST, lo())
        );
        answer(&here, &way, b"yes").unwrap();
        let (n, from) = pc.recv_from(&mut got).unwrap();
        assert_eq!(
            (&got[..n], from.to_string()),
            (&b"yes"[..], format!("127.0.0.1:{port}"))
        );
    }

    #[test]
    fn a_packet_that_is_too_long_is_none() {
        let (here, pc) = (socket("0.0.0.0:0"), socket("127.0.0.1:0"));
        tell_the_way(&here).unwrap();
        pc.send_to(
            b"far too long",
            ("127.0.0.1", here.local_addr().unwrap().port()),
        )
        .unwrap();
        here.peek_from(&mut [0; 16]).unwrap();
        assert!(receive(&here, &mut [0; 4]).unwrap().is_none());
        assert_eq!(
            receive(&here, &mut [0; 4]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(interface("no such one"), None);
    }
}
