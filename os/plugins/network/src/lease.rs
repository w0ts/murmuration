//! The address that a joined network lends the goggles. busybox's udhcpc asks for it and tells it to a script; that is the
//! plugin's own file, which only writes down what it is told.

use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use rustix::time::{clock_gettime, ClockId};
use tg_plugin::own_file;

use crate::run::{run, Done, Fault, Stop};

/// In the environment of the script: where to write it.
const FILE: &str = "TG_LEASE";
const LOST: &str = "nak";
const LONGEST: Duration = Duration::from_secs(15);
const AGAIN: Duration = Duration::from_secs(10);
const NO_ADDRESS: &str = "No IP address";

/// Since power-on, with the time asleep: a lease runs on meanwhile.
pub fn now() -> Duration {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    let clock = ClockId::Boottime;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    let clock = ClockId::Monotonic;
    let time = clock_gettime(clock);
    Duration::new(
        time.tv_sec.unsigned_abs(),
        u32::try_from(time.tv_nsec).unwrap_or_default(),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lease {
    pub address: String,
    prefix: u8,
    /// Or who lent the address, when it is in the same network.
    pub router: Option<Ipv4Addr>,
    time: Duration,
    since: Duration,
    ask_again: Duration,
    /// The network got the goggles' name with the request.
    pub named: bool,
}

/// What udhcpc runs: `event` is its first argument. The rest is in the environment.
pub fn event(event: &str) -> Result<(), Box<dyn std::error::Error>> {
    let file = PathBuf::from(std::env::var_os(FILE).ok_or("not from the plugin")?);
    let text = match event {
        "bound" | "renew" => {
            let get = |key| std::env::var(key).unwrap_or_default();
            let (router, server) = (get("router"), get("serverid"));
            // there may be several
            let near = router.split(' ').next().filter(|r| !r.is_empty());
            let near = near.unwrap_or(&server);
            format!("{} {} {} {near}", get("ip"), get("mask"), get("lease"))
        }
        LOST => LOST.into(),
        // no answer, or the start of a new try: the address is still lent
        _ => return Ok(()),
    };
    let new = file.with_extension("new");
    fs::write(&new, text)?;
    Ok(fs::rename(new, file)?)
}

/// Who asks for an address.
pub struct Client {
    pub busybox: PathBuf,
    /// The goggles' name in the router's list.
    pub host: String,
}

pub enum Kept {
    Same,
    /// The network lends another address now.
    Changed,
}

impl Lease {
    /// An address counts more than the name: whatever keeps it away, a busybox that cannot send one or a router that does
    /// not like it, it is asked for once more without. The inner `Err`: the network lends none, and what udhcpc said.
    pub fn get(
        client: &Client,
        interface: &str,
        folder: &Path,
        stop: &Stop,
    ) -> Done<Result<Self, String>> {
        let get = |host: Option<&str>| {
            let said = ask(
                &client.busybox,
                host,
                interface,
                folder,
                LONGEST,
                None,
                stop,
            )?;
            let lease = read(folder).flatten().map(|lease| Lease {
                named: host.is_some(),
                ..lease
            });
            Ok(lease.ok_or_else(|| said.unwrap_or_else(|e| e)))
        };
        let with_name = match get(Some(&client.host))? {
            Ok(lease) => return Ok(Ok(lease)),
            Err(said) => said,
        };
        Ok(get(None)?.map_err(|said| {
            format!("udhcpc with the goggles' name: {with_name}\nudhcpc without it: {said}")
        }))
    }

    /// With the size of its network, as `ip` takes it.
    pub fn with_prefix(&self) -> String {
        format!("{}/{}", self.address, self.prefix)
    }

    /// Another device's address in the same network.
    pub fn is_beside(&self, other: Ipv4Addr) -> bool {
        let Ok(own) = self.address.parse::<Ipv4Addr>() else {
            return false;
        };
        let own = u32::from(own);
        let other = u32::from(other);
        let rest = u32::MAX.checked_shr(self.prefix.into()).unwrap_or(0);
        // the first one is the network, the last one is everybody
        other != own && (own ^ other) & !rest == 0 && ![0, rest].contains(&(other & rest))
    }

    #[cfg(test)]
    pub fn lent(address: &str, prefix: u8, router: Option<Ipv4Addr>) -> Self {
        Lease {
            address: address.into(),
            prefix,
            router,
            time: LONGEST,
            since: Duration::ZERO,
            ask_again: LONGEST,
            named: true,
        }
    }

    /// Whether [`Self::keep`] has something to do.
    pub fn is_due(&self) -> bool {
        now() >= self.ask_again || now() >= self.since + self.time
    }

    /// Asks for the same address again when half of the time is over, and again until all of it is.
    pub fn keep(
        &mut self,
        client: &Client,
        interface: &str,
        folder: &Path,
        stop: &Stop,
    ) -> Done<Kept> {
        let end = self.since + self.time;
        let ended = || Fault::network("IP address lost", "the lease ended");
        if now() >= end {
            return Err(ended());
        }
        if now() < self.ask_again {
            return Ok(Kept::Same);
        }
        // as it was lent
        let host = self.named.then_some(client.host.as_str());
        let longest = LONGEST.min(end.saturating_sub(now()));
        let same = Some(self.address.as_str());
        let _said = ask(
            &client.busybox,
            host,
            interface,
            folder,
            longest,
            same,
            stop,
        )?;
        match read(folder) {
            Some(None) => Err(ended()),
            Some(Some(new)) => {
                let same = new.with_prefix() == self.with_prefix();
                *self = Lease {
                    named: self.named,
                    ..new
                };
                Ok(if same { Kept::Same } else { Kept::Changed })
            }
            None => {
                self.ask_again = now() + AGAIN;
                Ok(Kept::Same)
            }
        }
    }
}

fn file(folder: &Path) -> PathBuf {
    folder.join("lease")
}

/// What it said, for the log. Whether there is a lease is in the file: udhcpc does not tell when its script fails.
fn ask(
    busybox: &Path,
    host: Option<&str>,
    interface: &str,
    folder: &Path,
    longest: Duration,
    same: Option<&str>,
    stop: &Stop,
) -> Done<Result<String, String>> {
    let file = file(folder);
    // only what this run writes counts
    if file.exists() {
        fs::remove_file(&file).map_err(|e| Fault::new(NO_ADDRESS, e))?;
    }
    let mut command = Command::new(busybox);
    let script = own_file(&mut command).map_err(|e| Fault::new(NO_ADDRESS, e))?;
    command
        .env(FILE, &file)
        .args(["udhcpc", "-n", "-q", "-t", "4", "-T", "3"]);
    if let Some(host) = host {
        command.args(["-x", &format!("hostname:{host}")]);
    }
    if let Some(address) = same {
        command.args(["-r", address]);
    }
    command.args(["-i", interface, "-s"]).arg(script);
    run(&mut command, longest, stop)
}

/// `None`: nothing came. `Some(None)`: the address was taken back.
fn read(folder: &Path) -> Option<Option<Lease>> {
    let text = fs::read_to_string(file(folder)).ok()?;
    if text == LOST {
        Some(None)
    } else {
        parse(&text, now()).map(Some)
    }
}

/// Without a time it could not be kept: then it is none.
fn parse(text: &str, since: Duration) -> Option<Lease> {
    let (address, mask, seconds, router) = match text.split(' ').collect::<Vec<_>>()[..] {
        [address, mask, seconds] => (address, mask, seconds, ""),
        [address, mask, seconds, router] => (address, mask, seconds, router),
        _ => return None,
    };
    let own: Ipv4Addr = address.parse().ok()?;
    let prefix = mask
        .parse()
        .ok()
        .filter(|p| (1..=32).contains(p))
        .unwrap_or(24);
    let time = Duration::from_secs(seconds.parse().ok().filter(|s| *s > 0)?);
    Some(Lease {
        address: address.into(),
        prefix,
        router: router.parse().ok().filter(|r| is_near(own, *r, prefix)),
        time,
        since,
        ask_again: since + time / 2,
        named: false,
    })
}

/// In the same network, and not ourselves.
fn is_near(own: Ipv4Addr, other: Ipv4Addr, prefix: u8) -> bool {
    let differ = u32::from(own) ^ u32::from(other);
    let host = u32::MAX.checked_shr(prefix.into()).unwrap_or(0);
    differ != 0 && differ & !host == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_script_wrote() {
        let since = Duration::from_secs(100);
        let lease = parse("192.168.1.50 24 3600", since).unwrap();
        assert_eq!(
            (lease.with_prefix().as_str(), lease.ask_again),
            ("192.168.1.50/24", Duration::from_secs(1900))
        );
        assert_eq!(
            parse("10.0.0.2 8 60", since).unwrap().with_prefix(),
            "10.0.0.2/8"
        );
        assert_eq!(
            parse("10.0.0.2  60", since).unwrap().with_prefix(),
            "10.0.0.2/24"
        );
        let router = |text: &str| parse(text, since).unwrap().router;
        let near = Some(Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(router("10.0.0.2 24 60 10.0.0.1"), near);
        for none in ["10.0.1.1", "10.0.0.2", "x", ""] {
            assert_eq!(router(&format!("10.0.0.2 24 60 {none}")), None, "{none}");
        }
        for bad in [
            "",
            "10.0.0.2 24 ",
            "10.0.0.2 24 0",
            " 24 60",
            "x 24 60",
            "10.0.0.2 24 60 10.0.0.1 1",
        ] {
            assert_eq!(parse(bad, since), None, "{bad}");
        }
    }
}
