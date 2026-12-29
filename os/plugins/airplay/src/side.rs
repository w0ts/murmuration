//! What a phone wants beside the picture: a connection for events, questions about its clock, and somebody who takes the
//! sound. The sound is thrown away. This also ends the picture when it may not go on.

use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};

use crate::stop::Stop;
use tg_screen::Guard;

const TURN: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 200_000_000,
};
const ASKS_EVERY: Duration = Duration::from_secs(2);
const LOOKS_EVERY: Duration = Duration::from_secs(1);
/// In one turn, from each socket: the others get theirs too.
const AT_ONCE: u32 = 64;
/// "What time is it?" as in RTP over UDP; the times in it are zero, as the answer is not used.
const QUESTION: [u8; 32] = {
    let mut all = [0; 32];
    all[0] = 0x80;
    all[1] = 0xd2;
    all[3] = 7;
    all
};

pub struct Side {
    pub phone: IpAddr,
    /// The phone's clock.
    pub clock: Option<u16>,
    pub events: TcpListener,
    pub timing: UdpSocket,
    /// The sound and its control.
    pub sound: [UdpSocket; 2],
}

impl Side {
    /// `Err`: why the picture may not go on. A trouble here alone does not end it.
    pub fn run(&self, guard: &Guard, stop: &Stop) -> Result<(), String> {
        let failed = |e: io::Error| format!("Connection lost: {e}");
        self.events.set_nonblocking(true).map_err(failed)?;
        for socket in self.sockets() {
            socket.set_nonblocking(true).map_err(failed)?;
        }
        let mut open: Option<TcpStream> = None;
        let (mut ask, mut look) = (Instant::now(), Instant::now());
        while !stop.is_over() {
            let now = Instant::now();
            if now >= look {
                guard.may_go_on()?;
                look = now + LOOKS_EVERY;
            }
            if let Some(port) = self.clock.filter(|_| now >= ask) {
                // one that is lost is followed by the next
                let _ = self
                    .timing
                    .send_to(&QUESTION, SocketAddr::new(self.phone, port));
                ask = now + ASKS_EVERY;
            }
            self.wait(open.as_ref()).map_err(failed)?;
            self.sockets().for_each(throw_away);
            // the last one alone counts, and nobody waits for it: it needs no `stop`
            if let Some(stream) = self.new_events().map_err(failed)? {
                open = Some(stream);
            }
            open = open.filter(is_still_open);
        }
        Ok(())
    }

    fn sockets(&self) -> impl Iterator<Item = &UdpSocket> {
        self.sound.iter().chain([&self.timing])
    }

    fn wait(&self, open: Option<&TcpStream>) -> io::Result<()> {
        let mut all = vec![PollFd::new(&self.events, PollFlags::IN)];
        all.extend(self.sockets().map(|s| PollFd::new(s, PollFlags::IN)));
        all.extend(open.map(|s| PollFd::new(s, PollFlags::IN)));
        match poll(&mut all, Some(&TURN)) {
            Err(rustix::io::Errno::INTR) => Ok(()),
            done => Ok(done.map(|_| ())?),
        }
    }

    fn new_events(&self) -> io::Result<Option<TcpStream>> {
        match self.events.accept() {
            Ok((stream, from)) if from.ip() == self.phone => {
                stream.set_nonblocking(true)?;
                Ok(Some(stream))
            }
            Ok(_) => Ok(None),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn throw_away(socket: &UdpSocket) {
    let mut buffer = [0; 2048];
    for _ in 0..AT_ONCE {
        if socket.recv_from(&mut buffer).is_err() {
            return;
        }
    }
}

fn is_still_open(stream: &TcpStream) -> bool {
    let mut stream = stream;
    let mut buffer = [0; 2048];
    match stream.read(&mut buffer) {
        Ok(got) => got > 0,
        Err(e) => e.kind() == io::ErrorKind::WouldBlock,
    }
}
