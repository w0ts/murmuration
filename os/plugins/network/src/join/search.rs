//! Searching for the networks that are known: the scans of a round, and another try for one that is heard but not joined. A try that is
//! under way is never disturbed: no scan, no switching off and on.

use std::time::{Duration, Instant};

use super::{Join, NOT_FOUND};
use crate::air::is_near;
use crate::band::{found, heard, points, seen_outside, value, Point, VIDEO_FROM};
use crate::known::Trouble;
use crate::run::Done;
use crate::system::System;

/// Of so many scans one listens on every channel. The others stay in the band: an access point that steers to 5 GHz does not answer
/// each time on 2.4 GHz.
const EVERYWHERE: usize = 3;
const LISTEN_WHERE: &str = "SCAN freq=2412-2484,4900-5900 passive=1";
const LISTEN_2_4: &str = "SCAN freq=2412-2484 passive=1";
const SCAN_2_4: &str = "SCAN freq=2412,2417,2422,2427,2432,2437,2442,2447,2452,2457,2462,2467,2472";
/// wpa_supplicant tries to connect, or is connected.
const TRIES: [&str; 6] = [
    "AUTHENTICATING",
    "ASSOCIATING",
    "ASSOCIATED",
    "4WAY_HANDSHAKE",
    "GROUP_HANDSHAKE",
    "COMPLETED",
];
/// Only after so many scans in a row that did not hear a network on its band, it is on others only.
const UNHEARD: usize = 8;
/// And only when it was not heard there for so many rounds: 5 minutes.
const FORGOTTEN: u32 = 15;
/// How often the chip is asked again for an access point in the band.
const STEERED: usize = 3;
/// Lines in the log about that, until it is connected.
const OUTSIDE_LOGGED: usize = 6;

/// How far a round is.
pub(super) struct Search {
    next: Instant,
    /// The scans that wpa_supplicant took.
    scans: usize,
    /// Since when one is heard on its band while wpa_supplicant does not join it.
    idle: Option<Instant>,
    next_try: Instant,
}

impl Search {
    pub(super) fn new() -> Self {
        let now = Instant::now();
        Search {
            next: now,
            scans: 0,
            idle: None,
            next_try: now,
        }
    }
}

/// How well a network is heard on its band. It outlives a round.
#[derive(Clone, Default)]
pub(super) struct Hearing {
    last: Option<Instant>,
    /// The scans since then, or since the first.
    without: usize,
}

impl Hearing {
    pub(super) fn now() -> Self {
        Hearing {
            last: Some(Instant::now()),
            without: 0,
        }
    }
}

impl Join {
    /// A part of the time that a round has, in twentieths: seconds on the goggles.
    pub(super) fn part(&self, twentieths: u32) -> Duration {
        self.patience * twentieths / 20
    }

    pub(super) fn is_trying(&self) -> bool {
        let status = self.control.ask("STATUS").unwrap_or_default();
        value(&status, "wpa_state").is_some_and(|state| TRIES.contains(&state))
    }

    /// One look of a round.
    pub(super) fn search(&mut self, s: &System, search: &mut Search) {
        let now = Instant::now();
        if self.is_trying() {
            (self.tried, self.is_left_out, search.idle) = (Some(now), false, None);
            return;
        }
        // wpa_supplicant tries again by itself up to 2 s after a failed try, and then scans for some 2 s first
        let settles = self.tried.is_some_and(|at| now < at + self.part(5));
        let heard = self.hear_networks(s);
        if heard.is_empty() {
            search.idle = None;
        } else {
            let since = *search.idle.get_or_insert(now);
            // it joins by itself right after a scan, and another scan would hold that up
            if now < since + self.part(2) {
                return;
            }
            if (!settles || self.is_left_out) && now >= search.next_try {
                self.try_again(&heard);
                (search.next, search.next_try) = (now + self.part(3), now + self.part(4));
            }
        }
        if settles || now < search.next {
            return;
        }
        // with a video or an aircraft near: seldom
        let is_low = self.low || is_near(s.home(), &s.proc());
        let scan = match search.scans % EVERYWHERE {
            2 if is_low => LISTEN_2_4,
            2 => LISTEN_WHERE,
            _ if is_low => SCAN_2_4,
            _ => "SCAN",
        };
        // busy, or it may not listen yet: again at the next look
        if self.takes(scan) {
            search.scans += 1;
            search.next = now + self.part(if is_low { 6 } else { 3 });
            // the scan before this one is over
            self.hearing.iter_mut().for_each(|one| one.without += 1);
            if self.look_outside() {
                self.tell_none(self.why_none(NOT_FOUND));
            }
        }
    }

    pub(super) fn takes(&self, scan: &str) -> bool {
        let answer = self.control.ask(scan);
        answer.is_some_and(|answer| !answer.starts_with("FAIL"))
    }

    /// Those that a scan found on their band, and where, when they may be tried now. "Only on another band" is over at once for one that
    /// is heard.
    fn hear_networks(&mut self, s: &System) -> Vec<(usize, i32)> {
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        let all = self.known.iter().enumerate();
        let mut heard: Vec<(usize, i32)> = all
            .filter_map(|(on, one)| Some((on, heard(&results, &one.name, one.band)?)))
            .collect();
        let mut news = false;
        for (on, _) in &heard {
            self.hearing[*on] = Hearing::now();
            if matches!(self.troubles[*on], Some(Trouble::Only { .. })) {
                self.troubles[*on] = None;
                news = true;
            }
        }
        if news {
            self.tell_none(self.why_none(NOT_FOUND));
        }
        let near = is_near(s.home(), &s.proc());
        heard.retain(|(on, _)| {
            let is_tried = !self.aside[*on] && self.troubles[*on] != Some(Trouble::Password);
            is_tried && !(near && self.known[*on].band.reaches_5())
        });
        heard
    }

    /// Whether a network is found only on channels that its band leaves out. True: that is news.
    pub(super) fn look_outside(&mut self) -> bool {
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        let mut news = false;
        for (on, one) in self.known.iter().enumerate() {
            // during video 5 GHz only pauses
            let is_paused = self.low && self.chosen[on].reaches_5();
            let trouble = &mut self.troubles[on];
            if is_paused || !matches!(trouble, None | Some(Trouble::Only { .. })) {
                continue;
            }
            let hearing = &self.hearing[on];
            let forgotten = self.patience * FORGOTTEN;
            let is_unheard = hearing.without >= UNHEARD
                && hearing.last.is_none_or(|last| last.elapsed() >= forgotten);
            let only = seen_outside(&results, &one.name, one.band)
                .filter(|_| is_unheard)
                .map(|channels| Trouble::only(one.band, &channels));
            news |= only.is_some() && only != *trouble;
            *trouble = only;
        }
        news
    }

    /// After failed tries wpa_supplicant leaves out the network for 10 s to 5 minutes: only switching it off and on ends that. It
    /// then takes what the last scan found, or scans. The access point that failed stays left out.
    fn try_again(&mut self, heard: &[(usize, i32)]) {
        for (on, mhz) in heard {
            // it may have begun since the look
            if self.is_trying() {
                return;
            }
            if !self.is_heard {
                let slot = self.known[*on].slot;
                self.log(format!(
                    "network {slot} is heard on {mhz} MHz and not joined: tried again"
                ));
            }
            self.control.ask(&format!("DISABLE_NETWORK {on}"));
            if self.control.ask(&format!("ENABLE_NETWORK {on}")).is_none() {
                // the next round switches it on
                self.aside[*on] = true;
            }
        }
        (self.is_heard, self.is_left_out) = (true, false);
    }

    /// The last scan heard this access point, and in the band only.
    pub(super) fn is_heard_inside(&self) -> bool {
        let Some(one) = self.on.map(|on| &self.known[on]) else {
            return false;
        };
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        let mut all = found(&results, &one.name).filter(|p| p.address == self.point);
        let is_heard = all.next().map(|p| one.band.has(p.mhz));
        is_heard == Some(true) && all.all(|p| one.band.has(p.mhz))
    }

    /// It was asked for by its address and came, and the driver still names a channel that no scan heard it on. Then the scan counts:
    /// the only network is not left out for that. Never beside the video, nor when the channel is not known.
    fn counts_as_inside(&mut self, on: usize) -> bool {
        let is_beside_video = self.span().is_none_or(|span| span.to > VIDEO_FROM);
        if self.steered == 0 || is_beside_video || !self.is_heard_inside() {
            return false;
        }
        self.heard_inside.push(self.point.clone());
        self.troubles[on] = None;
        self.log("the driver's channel does not count: the scan heard this access point in the band only".into());
        true
    }

    /// Once the driver was wrong, it is not believed about the network's other access points either.
    pub(super) fn is_known_inside(&mut self) -> bool {
        if self.heard_inside.is_empty() || self.heard_inside.contains(&self.point) {
            return !self.heard_inside.is_empty();
        }
        let is_inside = self.is_heard_inside();
        if is_inside {
            self.heard_inside.push(self.point.clone());
        }
        is_inside
    }

    /// The network took the goggles, but outside of the band: the access point or the chip chose that, for wpa_supplicant only asks in
    /// the band. So off 5 GHz at once, and the access points that are heard in the band are asked for by their address, one after the
    /// other. False: there is none, or that was tried already.
    pub(super) fn asks_in_the_band(&mut self, s: &System) -> Done<bool> {
        let Some(on) = self.on else {
            return Ok(false);
        };
        let Some(Trouble::Band(place)) = self.troubles[on].clone() else {
            return Ok(false);
        };
        // it would search on 5 GHz
        let waits = self.known[on].band.reaches_5() && is_near(s.home(), &s.proc());
        if waits {
            return Ok(false);
        }
        if self.counts_as_inside(on) {
            return Ok(true);
        }
        if self.steered >= STEERED {
            return Ok(false);
        }
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        let one = &self.known[on];
        let points = points(&results, &one.name, one.band);
        if points.is_empty() {
            return Ok(false);
        }
        let Point { address, mhz, .. } = &points[self.steered % points.len()];
        if self.outside < OUTSIDE_LOGGED {
            // then the driver names another channel than the scan
            let inside = points.iter().find(|one| one.address == self.point);
            let heard = inside.map_or(String::new(), |one| {
                format!(", which a scan heard on {} MHz", one.mhz)
            });
            self.log(format!(
                "connected on {place}{heard}: access point {} of {} on {mhz} MHz is asked for",
                self.steered % points.len() + 1,
                points.len()
            ));
        }
        self.outside += 1;
        let point = address.clone();
        // for this connection, or the next one is the chip's choice again
        self.stay_there(s)?;
        self.steered += 1;
        Ok(self.goes_to(on, &point))
    }
}
