//! The goggles' addresses `goggles.local`, `<name>.local` and `<device>.local` in the network that this plugin makes or joins.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use tg_nearby::hosts::{Hosts, Wanted};
use tg_nearby::names::Held;
use tg_nearby::subnet::Subnet;
use tg_plugin::{name, Network};

use crate::Places;

/// Each time that it does not work the next try comes twice as late, but only so often.
const DOUBLES_MAX: u32 = 4;

enum Event {
    Held(Held),
    Broken(String),
}

/// Nothing while there is no network.
#[derive(Default)]
pub struct Named {
    hosts: Option<Hosts>,
    events: Option<Receiver<Event>>,
    held: Held,
    job: Option<Job>,
}

/// What it does as long as this network is there.
struct Job {
    network: Network,
    own: String,
    place: Places,
    failed: u32,
    /// It does not work now.
    again: Option<Instant>,
}

impl Named {
    /// With each new connection: whoever is there may have one of the names. `network`: as the link said it. `own`: what they want
    /// to be called. Without this the number still works, so what goes wrong is only for the log, and tried again.
    pub fn start(&mut self, network: &Network, own: String, place: Places) {
        let job = self.job.as_ref();
        if job.is_none_or(|j| j.network.address != network.address) {
            self.held = Held::default();
        }
        self.job = Some(Job {
            network: network.clone(),
            own,
            place,
            failed: 0,
            again: Some(Instant::now()),
        });
    }

    /// Lines for the log. Empty: nothing is new.
    pub fn news(&mut self) -> Vec<String> {
        let mut lines = vec![];
        let is_due = |j: &Job| j.again.is_some_and(|at| Instant::now() >= at);
        if self.job.as_ref().is_some_and(is_due) {
            if let Err(why) = self.open() {
                lines.push(self.later(&why));
            }
        }
        while let Some(Ok(event)) = self.events.as_ref().map(Receiver::try_recv) {
            lines.push(match event {
                Event::Broken(why) => self.later(&why),
                Event::Held(held) => {
                    self.held = held;
                    if let Some(job) = &mut self.job {
                        job.failed = 0;
                    }
                    // not their own: the log can go to others
                    match &*self.held.shared {
                        "" => "no shared name in the network".into(),
                        shared => format!("in the network as {shared}.local"),
                    }
                }
            });
        }
        lines
    }

    fn open(&mut self) -> Result<(), String> {
        // the one before says goodbye first
        (self.hosts, self.events) = (None, None);
        let Some(job) = &mut self.job else {
            return Ok(());
        };
        job.again = None;
        let address = job.network.address.parse();
        let address = address.map_err(|e| format!("{e}"))?;
        let wanted = Wanted {
            address,
            names: Held {
                shared: name::SHARED.into(),
                own: job.own.clone(),
                device: name::host("", &job.network.host),
            },
        };
        let near = Subnet::of(address, Path::new(&job.place.root));
        let (tell, events) = mpsc::channel();
        let broken = tell.clone();
        // nobody listens any more: the plugin ends
        let tell = move |held| {
            let _ = tell.send(Event::Held(held));
        };
        let broken = move |e: std::io::Error| {
            let _ = broken.send(Event::Broken(e.to_string()));
        };
        let hosts = Hosts::start(wanted, job.place.group, near, tell, broken);
        self.hosts = Some(hosts.map_err(|e| e.to_string())?);
        self.events = Some(events);
        Ok(())
    }

    /// Nobody answers for the goggles now.
    fn later(&mut self, why: &str) -> String {
        (self.hosts, self.held) = (None, Held::default());
        let mut wait = Duration::ZERO;
        if let Some(job) = &mut self.job {
            wait = job.place.patience * (1 << job.failed.min(DOUBLES_MAX));
            job.failed += 1;
            job.again = Some(Instant::now() + wait);
        }
        format!(
            "no names in the network: {why}. Again in {} s",
            wait.as_secs()
        )
    }

    pub fn rename(&mut self, own: &str) {
        if let Some(job) = &mut self.job {
            job.own = own.into();
        }
        if let Some(hosts) = &self.hosts {
            hosts.rename(own.into());
        }
    }

    /// Those that count now, see [`Network`].
    pub fn names(&self) -> Vec<String> {
        self.held.all()
    }
}

#[cfg(test)]
mod tests {
    use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};

    use super::*;

    const PATIENCE: Duration = Duration::from_millis(100);

    fn until(named: &mut Named, is: impl Fn(&Named) -> bool) -> Vec<String> {
        let mut lines = vec![];
        let end = Instant::now() + Duration::from_secs(10);
        while !is(named) {
            assert!(Instant::now() < end, "{lines:?}");
            lines.extend(named.news());
            std::thread::sleep(Duration::from_millis(10));
        }
        lines
    }

    /// On this computer alone: `group` is an ordinary address here.
    #[test]
    fn it_tries_again_by_itself() {
        // somebody has the port and does not share it
        let other = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = other.local_addr().unwrap().port();
        let network = Network {
            address: "127.0.0.1".into(),
            host: "4a1f".into(),
            ..Network::default()
        };
        let place = Places {
            root: "/nowhere".into(),
            poll: PATIENCE,
            patience: PATIENCE,
            calm: PATIENCE,
            group: SocketAddrV4::new(Ipv4Addr::LOCALHOST, port),
        };
        let mut named = Named::default();
        named.start(&network, "mia".into(), place);
        let failed = |n: &Named, times| n.job.as_ref().unwrap().failed == times;
        let lines = until(&mut named, |n| failed(n, 2));
        assert_eq!(lines.len(), 2);
        assert!(
            lines[0].starts_with("no names in the network: "),
            "{lines:?}"
        );
        assert!(named.names().is_empty());
        // the name of now, not the one of then
        named.rename("attic");
        drop(other);
        until(&mut named, |n| n.names().len() == 3);
        assert_eq!(named.names(), ["goggles", "attic", "goggles-4a1f"]);
        assert!(failed(&named, 0));
    }
}
