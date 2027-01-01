//! "Automatic" for the hotspot's 2.4 GHz channel: one scan before hostapd starts, then the channel from 1 to 11 that is disturbed
//! least. A hotspot that runs is never moved: the driver finds nothing while it is an access point. The scan sends on 2.4 GHz, so
//! there is none unless Home says that DJI's link has nothing and no receiver is wanted; then the fixed channel counts.
//!
//! The rule and its numbers are from tinkerglass-mod-network (see NOTICE), measured there in one room, on 1 to 11: on the same
//! channel two networks take turns, which costs little; one to three channels apart neither hears the other and both lose data.

use std::time::{Duration, Instant};

use crate::air;
use crate::band::channel;
use crate::run::{run_long, Done, Fault, Stop};
use crate::system::System;
use crate::video::{self, Busy};

/// Of equal ones the first. 12 and 13 are not allowed everywhere.
const CHOICE: [i32; 11] = [1, 6, 11, 2, 3, 4, 5, 7, 8, 9, 10];
const LAST: i32 = 13;
/// dBm. A weaker network neither disturbs nor is disturbed.
const FAINT: i32 = -85;
/// From a channel to the middle of the second half of a 40 MHz network.
const HALF: i32 = 4;
/// 0.6 s, measured by the authors.
const SCAN: Duration = Duration::from_secs(5);
const SCAN_MAX: usize = 256 * 1024;
const PROPERTY: Duration = Duration::from_secs(1);
/// DJI's 2.4 GHz module for its remotes hops at 2460 to 2472 MHz and shows in no scan: a strong network on 12 while its service runs.
const MODULE: &str = "init.svc.dji_gfsk_agent";
const MODULE_AS: Heard = Heard {
    channel: 12,
    second: 0,
    dbm: -30,
};
/// After power-on Home has to say first what DJI's link has.
const HOME_SPEAKS: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_millis(200);

/// For the row "Channel".
const AUTOMATIC: &str = "Automatic";
const BACKPACK: &str = "Fixed: ELRS Backpack";
const BUSY: &str = "Fixed: drone or receiver active";
const UNKNOWN: &str = "Fixed: DJI link not known";
const FAILED: &str = "Fixed: scan failed";

/// The channel, and how it came to that.
pub struct Chosen {
    pub channel: i32,
    pub said: &'static str,
}

/// `fixed`: the one from Settings, or ELRS Backpack's. `Err`: it is stopped, or DJI has taken the Wi-Fi meanwhile: then nothing of it is
/// touched any more.
pub fn choose(s: &System, interface: &str, fixed: i32, log: impl Fn(String)) -> Done<Chosen> {
    let stays = |said| {
        log(format!("hotspot: channel {fixed}. {said}"));
        Ok(Chosen {
            channel: fixed,
            said,
        })
    };
    if s.is_beside_backpack() {
        return stays(BACKPACK);
    }
    let end = Instant::now() + HOME_SPEAKS;
    while air::waits_for_home(s.home(), &s.proc()) && Instant::now() < end {
        s.stop.nap(LOOK)?;
    }
    s.refuse_if_taken()?;
    if let Some(why) = forbids(s) {
        return stays(why);
    }
    let scanned = s
        .stop
        .or_when(|| forbids(s).is_some(), |stop| scan(s, interface, stop))?;
    s.refuse_if_taken()?;
    let Some(Some(mut heard)) = scanned else {
        // nothing of it goes on beside a video or hostapd
        is_done(s.switch_off(interface))?;
        return stays(forbids(s).unwrap_or(FAILED));
    };
    let module = has_module(s)?;
    s.refuse_if_taken()?;
    heard.extend(module.then_some(MODULE_AS));
    let (best, costs) = pick(&heard);
    let costs: Vec<String> = costs
        .iter()
        .map(|(c, cost)| format!("{c}:{cost}"))
        .collect();
    let module = if module { "on" } else { "off" };
    log(format!(
        "hotspot: channel {best}, automatic. Costs {}. DJI's 2.4 GHz module {module}",
        costs.join(" ")
    ));
    Ok(Chosen {
        channel: best,
        said: AUTOMATIC,
    })
}

/// Why there is no scan now.
fn forbids(s: &System) -> Option<&'static str> {
    video::busy(s).map(|busy| match busy {
        Busy::Active => BUSY,
        Busy::Unknown => UNKNOWN,
    })
}

/// A step that fails only costs the scan, never the hotspot.
fn is_done(step: Done<()>) -> Done<bool> {
    match step {
        Err(Fault::Stopped) => Err(Fault::Stopped),
        done => Ok(done.is_ok()),
    }
}

/// `None`: it failed. What it said names other people's networks: it is never logged.
fn scan(s: &System, interface: &str, stop: &Stop) -> Done<Option<Vec<Heard>>> {
    if !is_done(s.switch_on(interface))? {
        return Ok(None);
    }
    let mut iw = s.program("iw");
    iw.args(["dev", interface, "scan", "freq"]);
    iw.args((1..=LAST).map(|c| (2407 + 5 * c).to_string()));
    let said = run_long(&mut iw, SCAN, stop, SCAN_MAX)?;
    Ok(said.ok().map(|text| read(&text)))
}

/// Also when nobody can tell.
fn has_module(s: &System) -> Done<bool> {
    let mut ask = s.program("getprop");
    let said = run_long(ask.arg(MODULE), PROPERTY, &s.stop, SCAN_MAX)?;
    Ok(said.map_or(true, |state| state.trim() != "stopped"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Heard {
    channel: i32,
    /// Where the other half of a 40 MHz network is: [`HALF`] above or below, or 0.
    second: i32,
    dbm: i32,
}

/// What `iw` says, on 2.4 GHz.
fn read(text: &str) -> Vec<Heard> {
    let mut all: Vec<Heard> = vec![];
    for line in text.lines() {
        if line.starts_with("BSS ") {
            all.push(Heard {
                channel: 0,
                second: 0,
                dbm: FAINT,
            });
        }
        let Some(one) = all.last_mut() else {
            continue;
        };
        let line = line.trim_start_matches([' ', '\t', '*']);
        let Some((key, value)) = line.split_once(": ") else {
            continue;
        };
        let number = value.split(' ').next().and_then(|n| n.parse::<f32>().ok());
        match (key, number) {
            ("freq", Some(mhz)) => one.channel = channel(mhz as i32),
            ("signal", Some(dbm)) => one.dbm = dbm as i32,
            ("secondary channel offset", _) if value.starts_with("above") => one.second = HALF,
            ("secondary channel offset", _) if value.starts_with("below") => one.second = -HALF,
            _ => {}
        }
    }
    all.retain(|one| (1..=LAST).contains(&one.channel));
    all
}

/// On the same channel they take turns; up to three apart they only disturb each other, the nearest most.
fn disturbs(apart: i32) -> i32 {
    match apart.abs() {
        0 => 1,
        near @ 1..=3 => 4 - near,
        _ => 0,
    }
}

/// The names of one access point count once: only the strongest of each kind. A second half is used now and then: a quarter.
fn cost(heard: &[Heard], of: i32) -> i32 {
    let strongest = |channel: i32, second: Option<i32>| {
        let same = heard
            .iter()
            .filter(|h| h.channel == channel && second.is_none_or(|s| h.second == s));
        same.map(|h| h.dbm - FAINT).max().unwrap_or(0).max(0)
    };
    let one = |channel: i32| {
        let half = |second: i32| strongest(channel, Some(second)) * disturbs(of - channel - second);
        4 * strongest(channel, None) * disturbs(of - channel) + half(-HALF) + half(HALF)
    };
    (1..=LAST).map(one).sum()
}

/// The best one, and what each costs.
fn pick(heard: &[Heard]) -> (i32, Vec<(i32, i32)>) {
    let costs: Vec<(i32, i32)> = CHOICE.iter().map(|c| (*c, cost(heard, *c))).collect();
    let best = costs.iter().min_by_key(|(_, cost)| *cost);
    (best.map_or(CHOICE[0], |(channel, _)| *channel), costs)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bss(channel: i32, dbm: i32, second: &str) -> String {
        format!(
            "BSS 02:11:22:33:44:55(on wlan0)\n\tfreq: {}\n\tbeacon interval: 100 TUs\n\tsignal: {dbm}.00 dBm\n\tSSID: freq: 2412\n\
             \tHT operation:\n\t\t * primary channel: {channel}\n\t\t * secondary channel offset: {second}\n",
            2407 + 5 * channel
        )
    }

    /// Each with its channel, its strength and its other half.
    fn picks(all: &[(i32, i32, &str)], module: bool) -> i32 {
        let text: String = all
            .iter()
            .map(|(c, dbm, second)| bss(*c, *dbm, second))
            .collect();
        let mut heard = read(&text);
        heard.extend(module.then_some(MODULE_AS));
        pick(&heard).0
    }

    /// The cases and what comes out are the authors'.
    #[test]
    fn the_least_disturbed_one() {
        const NO: &str = "no secondary";
        for (all, best) in [
            (&[][..], 1),
            (&[(3, -28, NO)], 11),
            (&[(1, -40, NO), (11, -40, NO)], 6),
            // all taken: it takes turns with the weakest
            (&[(1, -40, NO), (6, -40, NO), (11, -60, NO)], 11),
            (&[(1, -90, NO)], 1),
            (&[(1, -40, NO), (11, -60, NO)], 6),
            // a second half on 5: in step with it, not beside it
            (&[(1, -40, "above"), (11, -60, NO)], 5),
            (&[(11, -40, "below"), (1, -60, NO)], 7),
            (&[(3, -28, "above"), (6, -74, NO)], 11),
            // the names of one access point count once
            (
                &[
                    (6, -40, NO),
                    (6, -41, NO),
                    (6, -42, NO),
                    (1, -50, NO),
                    (11, -39, NO),
                ],
                1,
            ),
            (&[(7, -40, "above"), (7, -60, "below")], 3),
            (&[(1, -50, NO)], 6),
            (&[(1, -50, NO), (6, -50, NO)], 11),
        ] {
            assert_eq!(picks(all, false), best, "{all:?}");
        }
        assert_eq!(picks(&[(3, -28, "above"), (6, -74, NO)], true), 7);
        assert_eq!(picks(&[(1, -50, NO)], true), 6);
        assert_eq!(picks(&[(1, -50, NO), (6, -50, NO)], true), 1, "not on 11");
    }

    #[test]
    fn what_iw_says() {
        let one = |channel, second, dbm| Heard {
            channel,
            second,
            dbm,
        };
        let text = [
            bss(3, -28, "above"),
            bss(759, -20, "above"),
            bss(13, -70, "below"),
        ]
        .concat();
        assert_eq!(read(&text), [one(3, 4, -28), one(13, -4, -70)]);
        // a newer iw
        let text = "BSS x\n\tfreq: 2462.0\n\tsignal: -51.50 dBm\n";
        assert_eq!(read(text), [one(11, 0, -51)]);
        for odd in [
            "",
            "freq: 2412\n",
            "BSS x\n",
            "BSS x\n\tfreq: x\n",
            "BSS x\n\tfreq: 9e99\n",
        ] {
            assert!(read(odd).is_empty(), "{odd}");
        }
    }
}
