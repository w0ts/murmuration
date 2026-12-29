//! Answers to `goggles.local` and `<name of the goggles>.local` as long as this is there. One for all services: they say where
//! they are, this says where the goggles are.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use crate::announce::{Announcer, Line, Sockets};
use crate::names::{Held, Names};
use crate::subnet::Subnet;

/// One that never spoke here is reached so much later.
const MEETS_EVERY: Duration = Duration::from_secs(10);
const WAIT: Duration = Duration::from_millis(200);
/// Until the names are ours: the questions follow each other quickly.
const SOON: Duration = Duration::from_millis(50);

pub struct Hosts {
    renames: Sender<String>,
    /// Ends it.
    _announcer: Announcer,
}

/// How others may call the goggles.
pub struct Wanted {
    pub address: Ipv4Addr,
    pub names: Held,
}

impl Hosts {
    /// `group` and `near`: as for [`Announcer::start`]. `tell`: which names they have, each time that changes. `broken`: when it
    /// ends by itself.
    pub fn start(
        wanted: Wanted,
        group: SocketAddrV4,
        near: Subnet,
        tell: impl Fn(Held) + Send + 'static,
        broken: impl FnOnce(io::Error) + Send + 'static,
    ) -> io::Result<Self> {
        let sockets = Sockets::open(wanted.address, group)?;
        let (renames, renamed) = mpsc::channel();
        let announcer = Announcer::with(move |over| {
            if let Err(e) = run(&sockets, &wanted, near, &renamed, over, &tell) {
                broken(e);
            }
        })?;
        Ok(Hosts {
            renames,
            _announcer: announcer,
        })
    }

    /// The other name stays.
    pub fn rename(&self, own: String) {
        // when it has ended by itself, it was said
        let _ = self.renames.send(own);
    }
}

fn run(
    sockets: &Sockets,
    wanted: &Wanted,
    near: Subnet,
    renamed: &Receiver<String>,
    over: &AtomicBool,
    tell: &impl Fn(Held),
) -> io::Result<()> {
    let mut line = Line::open(sockets, wanted.address, near);
    let mut names = Names::new(wanted.address, wanted.names.clone(), Instant::now());
    let (mut told, mut meets) = (Held::default(), Instant::now());
    // others may hear it once more
    let mut repeats = false;
    while !over.load(Ordering::Acquire) {
        let now = Instant::now();
        for own in renamed.try_iter() {
            if let Some(goodbye) = names.rename(&own, now) {
                line.say(&goodbye);
            }
        }
        let due = names.act(now);
        if let Some(question) = &due.question {
            sockets.say(question);
        }
        match &due.announcement {
            Some(message) if due.is_new => line.say(message),
            Some(_) => repeats = true,
            None => {}
        }
        if repeats {
            repeats = names.announcement().is_some_and(|m| !line.repeat(&m));
        }
        if now >= meets {
            meets = now + MEETS_EVERY;
            line.meet(names.announcement().as_deref());
        }
        let wait = if names.is_asking() { SOON } else { WAIT };
        line.listen(wait, |message, _, plain| {
            names.hear(message, plain, Instant::now())
        })?;
        line.greet(names.announcement().as_deref());
        let held = names.held();
        if held != told {
            tell(held.clone());
            told = held;
        }
    }
    if let Some(goodbye) = names.goodbye() {
        line.say(&goodbye);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::nowhere;

    /// On this computer alone: `group` is an ordinary address here, and nothing goes to the network.
    #[test]
    fn it_answers_to_both_and_to_a_new_name() {
        let (home, group) = (Ipv4Addr::LOCALHOST, nowhere());
        let near = Subnet::of(home, std::path::Path::new("/nowhere"));
        let wanted = Wanted {
            address: home,
            names: Held {
                shared: "goggles".into(),
                own: "mia".into(),
                device: "goggles-4a1f".into(),
            },
        };
        let (tell, told) = mpsc::channel();
        let tell = move |held: Held| tell.send((held.shared, held.own)).unwrap();
        let hosts = Hosts::start(wanted, group, near, tell, |e| panic!("{e}")).unwrap();
        let next = || told.recv_timeout(Duration::from_secs(5)).unwrap();
        let is = |shared: &str, own: &str| (shared.to_string(), own.to_string());
        assert_eq!(next(), is("goggles", "mia"));
        let phone = std::net::UdpSocket::bind((home, 0)).unwrap();
        phone
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        let ask = [
            &[0, 9, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0][..],
            b"\x07goggles\x05local\x00\x00\x01\x00\x01",
        ];
        phone.send_to(&ask.concat(), group).unwrap();
        let mut answer = [0; 500];
        let (long, _) = phone.recv_from(&mut answer).unwrap();
        assert!(answer[..long].ends_with(&[0, 4, 127, 0, 0, 1]));
        hosts.rename("attic".into());
        assert_eq!(next(), is("goggles", ""));
        assert_eq!(next(), is("goggles", "attic"));
        let begun = Instant::now();
        drop(hosts);
        assert!(begun.elapsed() < Duration::from_secs(2));
    }
}
