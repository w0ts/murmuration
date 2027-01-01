//! What the goggles do on one network interface of the cable: lend an address, say their name, take browsers. Each socket hears this
//! interface alone, so nobody in a Wi-Fi reaches them, and nothing goes from one to the other.

use std::fs;
use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags};
use rustix::net::{bind, listen, socket_with, sockopt, AddressFamily, SocketFlags, SocketType};
use tg_nearby::announce::GROUP;
use tg_sys::udp::only_on;

use crate::dhcp::{hardware, Hardware, Lender};
use crate::name::Known;

pub const LENDS: u16 = 67;
const ASKS: u16 = 68;
pub const PAGE: u16 = 80;
const WAITING: i32 = 8;
/// Of each kind at once: a computer that talks without a pause does not keep us from ending.
const AT_ONCE: usize = 32;
/// `ip` and `insmod` do not get them.
#[cfg(not(target_vendor = "apple"))]
const OURS_ONLY: SocketFlags = SocketFlags::CLOEXEC;
#[cfg(target_vendor = "apple")]
const OURS_ONLY: SocketFlags = SocketFlags::empty();
/// A second, of each kind: what comes on top stays in the kernel, which throws it away when its room is full.
const AT_MOST: usize = 200;
const LONGEST: usize = 9000;
/// After the first time, for a computer that was not listening yet, and then now and then.
const SAYS_AGAIN: [u64; 4] = [1, 2, 4, 60];

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub interface: String,
    pub address: Ipv4Addr,
    pub bits: u8,
    pub lends: Ipv4Addr,
}

impl Place {
    fn has(&self, other: IpAddr) -> bool {
        let IpAddr::V4(other) = other else {
            return false;
        };
        let differs = u32::from(other) ^ u32::from(self.address);
        differs.checked_shr(32 - u32::from(self.bits)).unwrap_or(0) == 0
    }
}

/// What may still be taken in this second.
struct Pace {
    since: Instant,
    left: usize,
}

impl Pace {
    fn new() -> Self {
        Pace {
            since: Instant::now(),
            left: AT_MOST,
        }
    }

    fn renew(&mut self, now: Instant) {
        if now - self.since >= Duration::from_secs(1) {
            (self.since, self.left) = (now, AT_MOST);
        }
    }

    /// `false`: not now.
    fn takes(&mut self) -> bool {
        let is_left = self.left > 0;
        self.left = self.left.saturating_sub(1);
        is_left
    }
}

pub struct Door {
    pub place: Place,
    /// The computer's own adapter.
    computer: Hardware,
    /// The kernel's list of who has which address.
    neighbours: PathBuf,
    known: Known,
    /// `None`: somebody else lends here.
    lending: Option<(UdpSocket, Lender)>,
    naming: UdpSocket,
    page: TcpListener,
    /// Of the lending, the name and the page.
    paces: [Pace; 3],
    said: usize,
    /// Somebody else asked for an address. `Some(false)`: and that was told.
    stranger: Option<bool>,
    says: Instant,
}

impl Door {
    /// `shown`: the goggles' name in the computer's lists. `lends`: nobody else does here. A second socket would take the questions away from
    /// the first one, also without an answer.
    pub fn open(
        root: &Path,
        place: Place,
        computer: Hardware,
        shown: &str,
        lends: bool,
    ) -> io::Result<Self> {
        let on = &place.interface;
        let lending = if lends {
            let socket = udp(on, LENDS)?;
            socket.set_broadcast(true)?;
            let lender = Lender::new(place.address, place.bits, place.lends, computer);
            Some((socket, lender))
        } else {
            None
        };
        let naming = udp(on, GROUP.port())?;
        naming.join_multicast_v4(GROUP.ip(), &place.address)?;
        sockopt::set_ip_multicast_if(&naming, &place.address)?;
        // as the standard wants it: receivers may check that it did not come from far away
        naming.set_multicast_ttl_v4(255)?;
        naming.set_ttl(255)?;
        naming.set_multicast_loop_v4(false)?;
        let page = socket_with(AddressFamily::INET, SocketType::STREAM, OURS_ONLY, None)?;
        only_on(&page, on)?;
        sockopt::set_socket_reuseaddr(&page, true)?;
        bind(&page, &SocketAddrV4::new(place.address, PAGE))?;
        listen(&page, WAITING)?;
        let page = TcpListener::from(page);
        page.set_nonblocking(true)?;
        Ok(Door {
            known: Known::new(place.address, shown),
            computer,
            neighbours: root.join("proc/net/arp"),
            place,
            lending,
            naming,
            page,
            paces: [Pace::new(), Pace::new(), Pace::new()],
            said: 0,
            stranger: None,
            says: Instant::now(),
        })
    }

    pub fn lends(&self) -> bool {
        self.lending.is_some()
    }

    /// Without those that had enough for this second: a computer that talks without a pause does not keep the processor busy.
    pub fn waits(&self) -> impl Iterator<Item = PollFd<'_>> {
        let lending = self.lending.as_ref();
        let all = [
            lending.map(|(socket, _)| PollFd::new(socket, PollFlags::IN)),
            Some(PollFd::new(&self.naming, PollFlags::IN)),
            Some(PollFd::new(&self.page, PollFlags::IN)),
        ];
        let open = all.into_iter().zip(&self.paces);
        open.filter(|(_, pace)| pace.left > 0)
            .filter_map(|(one, _)| one)
    }

    /// Another computer may be there: it is told anew.
    pub fn greet(&mut self) {
        (self.said, self.says) = (0, Instant::now());
    }

    /// All that is there now. `enters`: a browser.
    pub fn serve(&mut self, enters: &impl Fn(TcpStream)) -> io::Result<()> {
        if Instant::now() >= self.says {
            self.say(true);
            let next = SAYS_AGAIN[self.said.min(SAYS_AGAIN.len() - 1)];
            self.said += 1;
            self.says = Instant::now() + Duration::from_secs(next);
        }
        let now = Instant::now();
        self.paces.iter_mut().for_each(|pace| pace.renew(now));
        let [lends, names, pages] = &mut self.paces;
        let mut message = [0; LONGEST];
        for _ in 0..AT_ONCE {
            let Some((socket, lender)) = self.lending.as_mut().filter(|_| lends.takes()) else {
                break;
            };
            let Some((long, _)) = there(socket.recv_from(&mut message))? else {
                break;
            };
            if self.stranger.is_none() && lender.is_strange(&message[..long]) {
                self.stranger = Some(true);
            }
            if let Some(reply) = lender.answer(&message[..long]) {
                // it may have no address yet that it could be sent to
                let to = SocketAddrV4::new(Ipv4Addr::BROADCAST, ASKS);
                lost(socket.send_to(&reply, to));
            }
        }
        for _ in 0..AT_ONCE {
            if !names.takes() {
                break;
            }
            let Some((long, from)) = there(self.naming.recv_from(&mut message))? else {
                break;
            };
            let is_plain = from.port() != GROUP.port();
            if !self.place.has(from.ip()) && is_plain {
                continue;
            }
            if let Some(reply) = self.known.answer(&message[..long], is_plain) {
                let to = if is_plain {
                    from
                } else {
                    SocketAddr::V4(GROUP)
                };
                lost(self.naming.send_to(&reply, to));
            }
        }
        for _ in 0..AT_ONCE {
            if !pages.takes() {
                break;
            }
            let Some((stream, from)) = there(self.page.accept())? else {
                break;
            };
            // the page asks for no login here, so not for somebody who comes through the computer
            let known = fs::read_to_string(&self.neighbours).unwrap_or_default();
            let on = &self.place.interface;
            if self.place.has(from.ip()) && has(&known, on, from.ip()) == Some(self.computer) {
                enters(stream);
            }
        }
        Ok(())
    }

    /// Once: somebody else asked for an address, and got none.
    pub fn stranger(&mut self) -> bool {
        let is_new = self.stranger == Some(true);
        self.stranger = self.stranger.map(|_| false);
        is_new
    }

    /// `false`: the goggles go.
    pub fn say(&self, there: bool) {
        for message in self.known.announcements(there) {
            lost(self.naming.send_to(&message, GROUP));
        }
    }
}

/// `IP address, HW type, Flags, HW address, Mask, Device`: whose this address is. It has just answered, so the kernel knows.
fn has(known: &str, interface: &str, who: IpAddr) -> Option<Hardware> {
    known.lines().find_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let &[address, _, _, at, _, device] = &words[..] else {
            return None;
        };
        let is_it = device == interface && address.parse() == Ok(who);
        is_it.then(|| hardware(at)).flatten()
    })
}

/// Nobody may be there to hear it: it is said or asked again.
fn lost(sent: io::Result<usize>) {
    let is_alone = |e: &io::Error| {
        let kinds = [
            ErrorKind::NetworkDown,
            ErrorKind::NetworkUnreachable,
            ErrorKind::HostUnreachable,
            ErrorKind::WouldBlock,
        ];
        kinds.contains(&e.kind())
    };
    if let Err(e) = sent
        .map(drop)
        .or_else(|e| if is_alone(&e) { Ok(()) } else { Err(e) })
    {
        eprintln!("to the computer on the cable: {e}");
    }
}

fn there<T>(got: io::Result<T>) -> io::Result<Option<T>> {
    match got {
        Ok(got) => Ok(Some(got)),
        Err(e) => match e.kind() {
            ErrorKind::WouldBlock | ErrorKind::Interrupted => Ok(None),
            // a browser that left before it was let in, or a message that did not arrive
            ErrorKind::ConnectionAborted | ErrorKind::ConnectionRefused => Ok(None),
            _ => Err(e),
        },
    }
}

/// First the interface, then the port: the hotspot's dnsmasq has the same one on another interface.
fn udp(interface: &str, port: u16) -> io::Result<UdpSocket> {
    let socket = socket_with(AddressFamily::INET, SocketType::DGRAM, OURS_ONLY, None)?;
    only_on(&socket, interface)?;
    sockopt::set_socket_reuseaddr(&socket, true)?;
    bind(&socket, &SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port))?;
    let socket = UdpSocket::from(socket);
    socket.set_nonblocking(true)?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_on_the_cable() {
        let place = Place {
            interface: "usb0".into(),
            address: Ipv4Addr::new(10, 200, 7, 9),
            bits: 29,
            lends: Ipv4Addr::LOCALHOST,
        };
        for (other, is) in [
            ("10.200.7.10", true),
            ("10.200.7.15", true),
            ("10.200.7.16", false),
            ("192.168.1.7", false),
            ("fe80::1", false),
        ] {
            assert_eq!(place.has(other.parse().unwrap()), is, "{other}");
        }
    }

    #[test]
    fn whose_address_it_is() {
        let known =
            "IP address       HW type     Flags       HW address            Mask     Device\n\
            10.200.7.10      0x1         0x2         02:02:1f:07:ff:09     *        wlan0\n\
            10.200.7.10      0x1         0x2         02:02:1f:07:ff:0a     *        usb0\n\
            10.200.7.11      0x1         0x0         00:00:00:00:00:00     *        usb0\n";
        let whose = |who: &str| has(known, "usb0", who.parse().unwrap());
        assert_eq!(whose("10.200.7.10"), Some([2, 2, 0x1f, 7, 255, 10]));
        assert_eq!(whose("10.200.7.11"), Some([0; 6]));
        assert_eq!(whose("10.200.7.1"), None);
    }

    #[test]
    fn a_flood_waits_for_the_next_second() {
        let mut pace = Pace::new();
        let begun = pace.since;
        assert_eq!((0..1000).filter(|_| pace.takes()).count(), AT_MOST);
        pace.renew(begun + Duration::from_millis(900));
        assert!(!pace.takes());
        pace.renew(begun + Duration::from_secs(1));
        assert_eq!((0..1000).filter(|_| pace.takes()).count(), AT_MOST);
    }

    /// Without a socket that hears the cable alone nothing opens.
    #[test]
    fn it_never_opens_for_everybody() {
        let place = Place {
            interface: "no-such-one".into(),
            address: Ipv4Addr::LOCALHOST,
            bits: 8,
            lends: Ipv4Addr::LOCALHOST,
        };
        assert!(Door::open(Path::new("/"), place, [2; 6], "Mia", true).is_err());
    }
}
