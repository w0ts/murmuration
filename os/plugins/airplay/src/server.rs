//! Lets phones in: a fixed number of connections, each with a thread of its own.

use std::io;
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rustix::event::{poll, PollFd, PollFlags, Timespec};

use crate::announce::{Announcer, Told};
use crate::info;
use crate::mdns::Service;
use crate::session::{Connection, Event, Shared, Standing};
use crate::stop::Stop;
use crate::subnet::Subnet;

const CONNECTIONS_MAX: usize = 8;
const PAUSE: Duration = Duration::from_millis(200);
const TURN: Timespec = Timespec {
    tv_sec: 0,
    tv_nsec: 200_000_000,
};

pub struct Server {
    pub port: u16,
    stop: Stop,
    thread: Option<JoinHandle<()>>,
    // nobody new comes while the rest ends
    announcer: Option<Announcer>,
}

/// A place is not for somebody who only holds it. Long enough to read the code from the goggles.
const STRANGER_MAX: Duration = Duration::from_secs(40);
const PAIRING_MAX: Duration = Duration::from_secs(200);
/// Others that say they pair have a stranger's time.
const PAIRING_AT_ONCE: usize = 2;
/// The other places are for phones that are paired.
const UNPAIRED_MAX: usize = 5;

struct Open {
    stream: TcpStream,
    since: Instant,
    standing: Arc<Standing>,
    thread: JoinHandle<()>,
}

/// Who has to go, the oldest first in `open`: who had its time, however often it says something, and who came first when
/// there are too many that are not paired. A paired phone that comes back always finds a place.
fn leavers(open: &[(Instant, u8)], now: Instant) -> Vec<bool> {
    let strange = open.iter().filter(|(_, s)| *s != Standing::PAIRED).count();
    let (mut pairing, mut surplus) = (0, strange.saturating_sub(UNPAIRED_MAX));
    let mut goes = |(since, standing): &(Instant, u8)| {
        let age = now.duration_since(*since);
        match *standing {
            Standing::PAIRED => false,
            Standing::PAIRING if pairing < PAIRING_AT_ONCE => {
                pairing += 1;
                age > PAIRING_MAX
            }
            _ => {
                let too_many = surplus > 0;
                surplus = surplus.saturating_sub(1);
                too_many || age > STRANGER_MAX
            }
        }
    };
    open.iter().map(&mut goes).collect()
}

impl Open {
    fn close(&self) {
        // one that is closed already is what we want
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

impl Server {
    /// `group`: where the network is told about it.
    pub fn start(shared: Arc<Shared>, group: SocketAddrV4) -> io::Result<Self> {
        let listener = TcpListener::bind((shared.address, shared.ports.control))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let service = Service {
            name: shared.name.clone(),
            kind: info::KIND,
            host: shared.host.clone(),
            address: shared.address,
            port,
            text: info::record(&shared.ring, shared.codes.asks()),
        };
        let near = Subnet::of(shared.address, shared.guard.system());
        let tell = shared.tell.clone();
        let broken = move |e| {
            let why = format!("Not discoverable: {e}");
            // the plugin may be gone already
            let _ = tell.send(Event::Broken(why));
        };
        let trace = shared.trace.clone();
        let told = move |what: Told| match what {
            Told::Announced(name) => trace.say(|| format!("announced as {name:?}")),
            Told::Answered(ip) => trace.seldom(ip, "looked for us (mDNS), answered"),
        };
        let announcer = Some(Announcer::start(service, group, near, told, broken)?);
        let stop = Stop::default();
        let until = stop.clone();
        let run = move || {
            if let Err(e) = serve(&listener, &shared, &until) {
                let why = format!("Connection lost: {e}");
                // the plugin may be gone already
                let _ = shared.tell.send(Event::Broken(why));
            }
        };
        let thread = Some(thread::Builder::new().name("phones".into()).spawn(run)?);
        Ok(Server {
            port,
            stop,
            thread,
            announcer,
        })
    }

    /// Everything that runs ends first.
    pub fn end(&mut self) {
        self.announcer = None;
        self.stop.end();
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the phones' thread crashed");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.end();
    }
}

fn serve(listener: &TcpListener, shared: &Arc<Shared>, stop: &Stop) -> io::Result<()> {
    let mut open: Vec<Open> = vec![];
    let done = loop {
        if stop.is_over() {
            break Ok(());
        }
        open.retain(|o| !o.thread.is_finished());
        let now = Instant::now();
        let all: Vec<_> = open
            .iter()
            .map(|o| (o.since, o.standing.load(Ordering::Acquire)))
            .collect();
        let goes = open.iter().zip(leavers(&all, now));
        goes.filter(|(_, goes)| *goes).for_each(|(o, _)| o.close());
        match next(listener, shared, open.len() < CONNECTIONS_MAX) {
            Ok(None) => {}
            Ok(Some(one)) => open.push(one),
            Err(e) if is_for_good(&e) => break Err(e),
            Err(e) => {
                // no files or no memory left: only this one is lost
                shared
                    .trace
                    .say(|| format!("a connection was dropped: {e}"));
                thread::sleep(PAUSE);
            }
        }
    };
    open.iter().for_each(Open::close);
    for one in open {
        if one.thread.join().is_err() {
            eprintln!("a phone's thread crashed");
        }
    }
    done
}

/// The listener itself is broken, not one connection.
fn is_for_good(e: &io::Error) -> bool {
    use rustix::io::Errno;
    let broken = [Errno::BADF, Errno::INVAL, Errno::NOTSOCK, Errno::OPNOTSUPP];
    broken
        .iter()
        .any(|b| e.raw_os_error() == Some(b.raw_os_error()))
}

fn next(listener: &TcpListener, shared: &Arc<Shared>, room: bool) -> io::Result<Option<Open>> {
    match poll(&mut [PollFd::new(listener, PollFlags::IN)], Some(&TURN)) {
        Err(rustix::io::Errno::INTR) => return Ok(None),
        done => done?,
    };
    let (stream, phone) = match listener.accept() {
        Ok(new) => new,
        Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(None),
        // it went before it was in
        Err(e) if e.kind() == io::ErrorKind::ConnectionAborted => return Ok(None),
        Err(e) => return Err(e),
    };
    if !room {
        return Ok(None);
    }
    let ours = stream.try_clone()?;
    // one that is gone already is no reason to end
    let Ok(connection) = Connection::new(stream, phone, shared.clone()) else {
        return Ok(None);
    };
    let standing = connection.standing();
    let thread = thread::Builder::new().spawn(move || connection.run())?;
    Ok(Some(Open {
        stream: ours,
        since: Instant::now(),
        standing,
        thread,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW: u8 = Standing::STRANGER;
    const PAIRS: u8 = Standing::PAIRING;
    const PAIRED: u8 = Standing::PAIRED;

    fn after(time: Duration, all: &[u8]) -> Vec<bool> {
        let since = Instant::now();
        let all: Vec<_> = all.iter().map(|s| (since, *s)).collect();
        leavers(&all, since + time)
    }

    #[test]
    fn a_place_is_not_held_by_saying_little() {
        let second = Duration::from_secs(1);
        assert_eq!(after(STRANGER_MAX, &[NEW, PAIRS]), [false, false]);
        assert_eq!(
            after(STRANGER_MAX + second, &[NEW, PAIRS, PAIRED, PAIRS, PAIRS]),
            [true, false, false, false, true]
        );
        assert_eq!(after(PAIRING_MAX + second, &[PAIRS, PAIRED]), [true, false]);
    }

    #[test]
    fn those_that_are_not_paired_never_have_all_places() {
        const { assert!(UNPAIRED_MAX < CONNECTIONS_MAX) };
        let now = Duration::ZERO;
        assert_eq!(after(now, &[NEW; UNPAIRED_MAX]), [false; UNPAIRED_MAX]);
        assert_eq!(
            after(now, &[PAIRED, PAIRS, NEW, PAIRS, PAIRS, NEW, NEW]),
            [false, false, true, false, false, false, false]
        );
        assert_eq!(
            after(now, &[PAIRED; CONNECTIONS_MAX]),
            [false; CONNECTIONS_MAX]
        );
    }

    #[test]
    fn only_a_broken_listener_ends_the_server() {
        use rustix::io::Errno;
        for one in [
            Errno::MFILE,
            Errno::NFILE,
            Errno::NOBUFS,
            Errno::NOMEM,
            Errno::CONNABORTED,
            Errno::AGAIN,
        ] {
            assert!(!is_for_good(&one.into()), "{one:?}");
        }
        assert!(is_for_good(&Errno::BADF.into()));
        assert!(!is_for_good(&io::Error::other("no number")));
    }
}
