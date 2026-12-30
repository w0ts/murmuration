//! The network side: a port on the network's address alone, and answers to a PC that looks for the goggles there. There is
//! no password in it: who may watch says the sharing service (`plugins/share`).

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustix::net::sockopt;
use tg_sys::udp::{self, Way};

use crate::room::{Door, Room};
use crate::session::{Host, Peer};

const SEND_BUFFER: usize = 256 << 10;
/// A PC that vanished is noticed after about 20 s.
const QUIET: Duration = Duration::from_secs(10);
const ASK_AGAIN: Duration = Duration::from_secs(3);
const ASKS: u32 = 3;
const QUESTION: &[u8] = b"TGD?";
const ANSWERS_A_SECOND: u32 = 16;

#[derive(Clone, Copy)]
pub struct Ports {
    pub stream: u16,
    /// Where PCs look for the goggles.
    pub discovery: u16,
}

pub struct Lan {
    pub address: Ipv4Addr,
    interface: u32,
    room: Arc<Room>,
    ports: Ports,
    stream: Option<Door>,
    discovery: Option<Door>,
    /// What could not be opened.
    pub trouble: Option<String>,
}

impl Lan {
    pub fn new(
        address: Ipv4Addr,
        interface: &str,
        ports: Ports,
        host: &Arc<Host>,
    ) -> Result<Self, String> {
        if address.is_unspecified() {
            return Err("Invalid address".into());
        }
        Ok(Lan {
            address,
            interface: udp::interface(interface).ok_or(format!("No network {interface}"))?,
            room: Room::new(host),
            ports,
            stream: None,
            discovery: None,
            trouble: None,
        })
    }

    /// Opens what is not open yet. A port that is taken is tried again the next time.
    pub fn open(&mut self) {
        self.trouble = None;
        if self.stream.is_none() {
            match self.stream_door() {
                Ok(door) => self.stream = Some(door),
                Err(e) => self.taken(self.ports.stream, &e),
            }
        }
        if self.stream.is_some() && self.discovery.is_none() {
            match self.discovery_door() {
                Ok(door) => self.discovery = Some(door),
                Err(e) => self.taken(self.ports.discovery, &e),
            }
        }
    }

    fn taken(&mut self, port: u16, e: &io::Error) {
        self.trouble = Some(format!("Port {port} not available: {e}"));
    }

    /// `None`: no PC can connect.
    pub fn port(&self) -> Option<u16> {
        self.stream.as_ref().map(|_| self.ports.stream)
    }

    fn stream_door(&self) -> io::Result<Door> {
        let listener = TcpListener::bind((self.address, self.ports.stream))?;
        listener.set_nonblocking(true)?;
        let room = self.room.clone();
        Door::open(listener, move |listener| {
            let (stream, from) = listener.accept()?;
            tune(&stream)?;
            room.serve(stream.into(), Peer::Network(from.ip().to_string()))
        })
    }

    fn discovery_door(&self) -> io::Result<Door> {
        // questions to everyone on the network come only to a socket for every address: each one's way is checked
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, self.ports.discovery))?;
        udp::tell_the_way(&socket)?;
        let (address, interface) = (self.address, self.interface);
        let answer = format!("TGD! {address} {}\n", self.ports.stream);
        let mut quota = Quota::new(Duration::from_secs(1), ANSWERS_A_SECOND);
        Door::open(socket, move |socket| {
            let mut question = [0; 16];
            let Some((n, way)) = udp::receive(socket, &mut question)? else {
                return Ok(());
            };
            if !is_question(&question[..n], &way, address, interface) {
                return Ok(());
            }
            if quota.take() {
                udp::answer(socket, &way, answer.as_bytes())?;
            }
            Ok(())
        })
    }

    /// `why`: for the PCs that are connected.
    pub fn close(&mut self, why: &'static str) {
        (self.stream, self.discovery) = (None, None);
        self.room.close(why);
    }
}

fn is_question(text: &[u8], way: &Way, address: Ipv4Addr, interface: u32) -> bool {
    text == QUESTION && way.to == address && way.interface == interface && way.from.port() != 0
}

/// Frames go out at once, and a PC that vanished does not keep the place.
fn tune(stream: &TcpStream) -> io::Result<()> {
    stream.set_nodelay(true)?;
    sockopt::set_socket_keepalive(stream, true)?;
    sockopt::set_tcp_keepidle(stream, QUIET)?;
    sockopt::set_tcp_keepintvl(stream, ASK_AGAIN)?;
    sockopt::set_tcp_keepcnt(stream, ASKS)?;
    Ok(sockopt::set_socket_send_buffer_size(stream, SEND_BUFFER)?)
}

/// So many in this time.
pub struct Quota {
    time: Duration,
    most: u32,
    since: Instant,
    taken: u32,
}

impl Quota {
    pub fn new(time: Duration, most: u32) -> Self {
        Quota {
            time,
            most,
            since: Instant::now(),
            taken: 0,
        }
    }
    pub fn take(&mut self) -> bool {
        if self.since.elapsed() >= self.time {
            (self.since, self.taken) = (Instant::now(), 0);
        }
        self.taken += 1;
        self.taken <= self.most
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::SocketAddrV4;

    #[test]
    fn only_the_question_on_our_network_counts() {
        let ours = Ipv4Addr::new(192, 168, 4, 1);
        let from = SocketAddrV4::new(Ipv4Addr::new(192, 168, 4, 9), 5000);
        let way = Way {
            from,
            to: ours,
            interface: 3,
        };
        assert!(is_question(b"TGD?", &way, ours, 3));
        for text in ["TGD", "TGD?\n", "TGD!", ""] {
            assert!(!is_question(text.as_bytes(), &way, ours, 3), "{text}");
        }
        assert!(!is_question(b"TGD?", &way, ours, 4));
        assert!(!is_question(
            b"TGD?",
            &Way {
                to: Ipv4Addr::LOCALHOST,
                ..way
            },
            ours,
            3
        ));
        assert!(!is_question(
            b"TGD?",
            &Way {
                from: SocketAddrV4::new(*from.ip(), 0),
                ..way
            },
            ours,
            3
        ));
    }

    #[test]
    fn a_quota_starts_again() {
        let mut quota = Quota::new(Duration::from_millis(200), 2);
        assert_eq!(
            [quota.take(), quota.take(), quota.take()],
            [true, true, false]
        );
        std::thread::sleep(Duration::from_millis(210));
        assert!(quota.take());
    }
}
