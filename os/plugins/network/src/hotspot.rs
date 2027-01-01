//! The goggles make a network: hostapd serves it, dnsmasq gives out addresses.

use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use tg_plugin::Row;

use crate::band::{self, number, value};
use crate::control::Control;
use crate::run::{Daemon, Done, Fault};
use crate::settings;
use crate::system::System;

pub const ADDRESS: &str = "192.168.4.1";
const PREFIX: u8 = 24;
const COMES_UP: Duration = Duration::from_secs(5);
/// dnsmasq ends within this when it cannot use what it is given.
const DNSMASQ_SETTLES: Duration = Duration::from_millis(500);
const LOOK: Duration = Duration::from_millis(250);

pub struct Hotspot {
    interface: String,
    channel: i32,
    /// How it came to its channel, for the row. "": as it was set.
    pub said: &'static str,
    control: Control,
    // the order they end in
    dnsmasq: Daemon,
    hostapd: Daemon,
}

impl Hotspot {
    pub fn up(
        s: &System,
        interface: &str,
        name: &str,
        password: &str,
        channel: i32,
        country: Option<&str>,
    ) -> Done<Self> {
        let sockets = s.sockets();
        let text = settings::hostapd(
            interface,
            &sockets.to_string_lossy(),
            name,
            password,
            channel,
            country,
        );
        let file = s.write_for_wifi("hostapd.conf", &text)?;
        s.clear_address(interface)?;
        let mut hostapd = Daemon::start("hostapd", s.program("hostapd").arg(file))?;
        let control = Control {
            socket: sockets.join(interface),
            stop: s.stop.clone(),
        };
        wait_until_it_sends(s, &control, &mut hostapd)?;
        s.set_address(interface, &format!("{ADDRESS}/{PREFIX}"))?;
        s.switch_on(interface)?;
        let file = s.write(
            "dnsmasq.conf",
            &settings::dnsmasq(interface, &s.folder.to_string_lossy()),
        )?;
        let mut dnsmasq = Daemon::start(
            "dnsmasq",
            s.program("dnsmasq")
                .arg("--keep-in-foreground")
                .arg("-C")
                .arg(file),
        )?;
        s.stop.nap(DNSMASQ_SETTLES)?;
        hostapd.check()?;
        // it does not end with the chip: at the first start trying again is no use
        dnsmasq.check().map_err(|fault| match fault {
            Fault::Ended(user, log) => Fault::Failed(user, log),
            other => other,
        })?;
        Ok(Hotspot {
            interface: interface.into(),
            channel,
            said: "",
            control,
            dnsmasq,
            hostapd,
        })
    }

    /// Without dnsmasq nobody new gets an address.
    pub fn check(&mut self) -> Done<()> {
        self.hostapd.check()?;
        self.dnsmasq.check()
    }

    /// Its channel, and who is there.
    pub fn rows(&self, s: &System) -> Vec<Row> {
        let mhz = self
            .control
            .ask("STATUS")
            .and_then(|status| number(&status, "freq"));
        let channel = mhz.map_or(self.channel, band::channel);
        let read = |path: &Path| fs::read_to_string(path).unwrap_or_default();
        let devices = devices(
            &read(&s.root.join("proc/net/arp")),
            &read(&s.folder.join("dnsmasq.leases")),
            &self.interface,
        );
        let mut rows = vec![Row {
            id: "channel".into(),
            label: "Channel".into(),
            state: self.said.into(),
            value: channel.to_string(),
            ..Row::default()
        }];
        rows.extend(devices.into_iter().map(|(address, name)| Row {
            id: address.clone(),
            label: name.unwrap_or("Device".into()),
            value: address,
            ..Row::default()
        }));
        rows
    }
}

/// When it never answers, it is left at that: it runs.
fn wait_until_it_sends(s: &System, control: &Control, hostapd: &mut Daemon) -> Done<()> {
    let end = Instant::now() + COMES_UP;
    let mut state = None;
    loop {
        if let Some(status) = control.ask("STATUS") {
            state = value(&status, "state").map(str::to_string).or(state);
            if state.as_deref() == Some("ENABLED") {
                return Ok(());
            }
        }
        hostapd
            .check()
            .map_err(|_| Fault::new("Hotspot error", "hostapd ended: logcat -s hostapd"))?;
        if Instant::now() >= end {
            return match state {
                Some(state) => Err(Fault::new(
                    "Hotspot error",
                    format!("hostapd stays at {state}"),
                )),
                None => Ok(()),
            };
        }
        s.stop.nap(LOOK)?;
    }
}

/// Address and name of everyone who answered on this interface. `arp`: the system's table. `leases`: dnsmasq's.
fn devices(arp: &str, leases: &str, interface: &str) -> Vec<(String, Option<String>)> {
    let name = |address: &str| {
        let words = leases
            .lines()
            .map(|l| l.split_whitespace().collect::<Vec<_>>());
        words
            .filter(|w| w.len() >= 4 && w[2] == address && w[3] != "*")
            .map(|w| w[3].to_string())
            .next()
    };
    let complete = |flags: &str| {
        u32::from_str_radix(flags.trim_start_matches("0x"), 16).is_ok_and(|f| f & 2 != 0)
    };
    arp.lines()
        .filter_map(
            |line| match line.split_whitespace().collect::<Vec<_>>()[..] {
                [address, _, flags, _, _, on] if on == interface && complete(flags) => {
                    Some((address.into(), name(address)))
                }
                _ => None,
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn who_is_there() {
        let arp =
            "IP address       HW type     Flags       HW address            Mask     Device\n\
            192.168.4.50     0x1         0x2         aa:bb:cc:dd:ee:01     *        wlan0\n\
            192.168.4.51     0x1         0x0         00:00:00:00:00:00     *        wlan0\n\
            192.168.4.52     0x1         0x2         aa:bb:cc:dd:ee:03     *        wlan0\n\
            192.168.41.2     0x1         0x2         aa:bb:cc:dd:ee:04     *        usb0\n";
        let leases = "1700000000 aa:bb:cc:dd:ee:01 192.168.4.50 laptop 01:aa\n1700000000 aa:bb:cc:dd:ee:03 192.168.4.52 * *\n";
        let expected = [
            ("192.168.4.50".to_string(), Some("laptop".to_string())),
            ("192.168.4.52".to_string(), None),
        ];
        assert_eq!(devices(arp, leases, "wlan0"), expected);
        assert!(devices("", "", "wlan0").is_empty());
    }
}
