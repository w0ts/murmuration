//! The band "2.4 + 5 GHz": off 5 GHz for a video, and back afterwards. Address and lease outlive that.

use std::sync::atomic::Ordering;
use std::time::Instant;

use super::Join;
use crate::air::is_near;
use crate::band::{only_5, points, value, Band, Span, FROM_5};
use crate::known::Trouble;
use crate::run::{Done, Stop};
use crate::settings;
use crate::system::System;
use crate::video;

/// In dBm: a weaker one on 5 GHz is hardly faster than 2.4 GHz.
const STRONG: i32 = -70;

/// It listens on 5 GHz while it is connected on 2.4 GHz. Only when the network is heard there it goes.
#[derive(Default)]
pub(super) struct Seek {
    /// `None`: it has not been connected since 5 GHz is allowed again.
    until: Option<Instant>,
    /// From when on there is a result. `None`: wpa_supplicant has not taken the scan yet.
    ready: Option<Instant>,
}

impl Join {
    /// Those that the user wants on 5 GHz too, whatever counts now.
    pub(super) fn chosen_5(&self) -> Vec<usize> {
        let all = self.chosen.iter().enumerate();
        all.filter(|(_, band)| band.reaches_5())
            .map(|(on, _)| on)
            .collect()
    }

    /// Whether only 2.4 GHz may be used now. An aircraft that is near without a video does not move a connection, but nothing is
    /// searched for on 5 GHz.
    fn is_low(&self, s: &System) -> bool {
        let has_5 = !self.low && !self.chosen_5().is_empty();
        if has_5 && is_near(s.home(), &s.proc()) && !self.may_be_on_5() {
            self.video.leave_5();
        }
        self.video.look(s)
    }

    /// Connected there, or nobody can tell.
    fn may_be_on_5(&self) -> bool {
        let Some(status) = self.control.ask("STATUS") else {
            return true;
        };
        // new keys now and then, on a connection that is there
        let is_there = self.lease.is_some() && self.lost.is_none();
        let is_on = match value(&status, "wpa_state") {
            Some("COMPLETED") => true,
            Some("4WAY_HANDSHAKE" | "GROUP_HANDSHAKE") => is_there,
            _ => false,
        };
        is_on && self.span().is_none_or(|span| span.main >= FROM_5)
    }

    /// A video begins, or is over for some time: a connection on the wrong band is made again on the other one. True: just now.
    pub(super) fn mind_video(&mut self, s: &System) -> bool {
        let low = self.is_low(s);
        let changes = low != self.low;
        if changes {
            self.low = low;
            if !self.chosen_5().is_empty() {
                self.set_bands();
                self.log(video::log(low).into());
                // it may be on the band that counts no more
                self.good_point.clear();
                self.heard_inside.clear();
                self.moves = true;
            }
        }
        // it may not listen yet: then all of it again the next time
        if self.moves && self.move_band().is_some() {
            self.moves = false;
        }
        changes
    }

    fn move_band(&mut self) -> Option<()> {
        self.lets_go();
        for on in self.chosen_5() {
            let list = settings::list(&self.known[on].band.frequencies());
            for key in ["scan_freq", "freq_list"] {
                self.control
                    .ask(&format!("SET_NETWORK {on} {key} {list}"))?;
            }
            self.troubles[on] = None;
        }
        self.seeks_5 = (!self.low).then(Seek::default);
        if !self.low {
            // a connection or a try on 2.4 GHz goes on
            return match self.is_trying() {
                true => Some(()),
                false => self.control.ask("REASSOCIATE").map(drop),
            };
        }
        // one on 5 GHz, also while it is connected on 2.4 GHz
        self.control.ask("ABORT_SCAN")?;
        if self.is_quiet() {
            self.control.ask("STA_AUTOCONNECT 1")?;
            self.set_quiet(false);
        }
        if let Some((on, _)) = self.connected() {
            let span = self.span()?;
            if self.known[on].band.allows(span) {
                return Some(());
            }
            // off the air at once
            self.control.ask("DISCONNECT")?;
            (self.on, self.is_told) = (None, false);
            (self.lost, self.searches) = (Some(Instant::now()), true);
        } else {
            // also what is only beginning on 5 GHz
            if self.is_trying() {
                self.control.ask("DISCONNECT")?;
            }
        }
        self.control.ask("REASSOCIATE").map(drop)
    }

    /// While an aircraft is near without a video, a connection on 5 GHz stays, but wpa_supplicant must not look for it by itself when
    /// it is lost: that is done on 2.4 GHz.
    pub(super) fn mind_aircraft(&mut self, s: &System) {
        let on_5 = self.on.is_some_and(|on| self.known[on].band.reaches_5());
        let is_quiet = if on_5 {
            is_near(s.home(), &s.proc())
        } else {
            // until it is on 2.4 GHz, see `move_band`
            self.is_quiet() && !self.low && is_near(s.home(), &s.proc())
        };
        self.keep_quiet(is_quiet);
    }

    fn keep_quiet(&self, is_quiet: bool) {
        if self.is_quiet() != is_quiet {
            let ask = format!("STA_AUTOCONNECT {}", u8::from(!is_quiet));
            // else again the next time
            if self.control.ask(&ask).is_some() {
                self.set_quiet(is_quiet);
            }
        }
    }
    fn is_quiet(&self) -> bool {
        self.is_quiet.load(Ordering::Relaxed)
    }
    fn set_quiet(&self, is_quiet: bool) {
        self.is_quiet.store(is_quiet, Ordering::Relaxed);
    }

    /// One look while it is connected.
    pub(super) fn seek_5(&mut self, s: &System) {
        let now = Instant::now();
        let ends = now + self.part(10);
        let Some(seek) = &mut self.seeks_5 else {
            return;
        };
        let (until, ready) = (*seek.until.get_or_insert(ends), seek.ready);
        // a video may have begun during this look
        if self.video.look(s) {
            self.mind_video(s);
            return;
        }
        let is_there = self.span().is_none_or(|span: Span| span.main >= FROM_5);
        if now >= until || is_there || is_near(s.home(), &s.proc()) {
            // also when no scan was taken: a connection that stands is not ended to look for a better one
            self.seeks_5 = None;
            return;
        }
        let Some(ready) = ready else {
            let all: Vec<String> = only_5().iter().map(i32::to_string).collect();
            let is_taken = self.takes(&format!("SCAN freq={}", all.join(",")));
            let ready = is_taken.then(|| now + self.part(2));
            self.seeks_5 = self.seeks_5.take().map(|seek| Seek { ready, ..seek });
            return;
        };
        let Some(on) = self.on.filter(|_| now >= ready) else {
            return;
        };
        let results = self.control.ask("SCAN_RESULTS").unwrap_or_default();
        let all = points(&results, &self.known[on].name, Band::Both);
        let best = all.iter().find(|one| one.mhz >= FROM_5);
        if let Some(best) = best.filter(|one| one.dbm >= STRONG) {
            self.seeks_5 = None;
            if self.goes_to(on, &best.address) {
                self.log(format!("back on 5 GHz: {} MHz", best.mhz));
            }
        }
    }

    /// Work that takes its time while it is connected, maybe on 5 GHz. `None`: a video began, and it was ended for that. An aircraft
    /// that comes near does not end it, see [`Self::mind_aircraft`].
    pub(super) fn unless_video<T>(
        &self,
        s: &System,
        work: impl FnOnce(&Stop) -> Done<T>,
    ) -> Done<Option<T>> {
        if self.low || self.chosen_5().is_empty() {
            return work(&s.stop).map(Some);
        }
        let (video, home, proc) = (self.video.clone(), s.home(), s.proc());
        // not all of this may be shared with another thread
        let (control, is_quiet) = (&self.control, &self.is_quiet);
        let begins = || {
            let is_new = !is_quiet.load(Ordering::Relaxed) && is_near(home, &proc);
            if is_new && control.ask("STA_AUTOCONNECT 0").is_some() {
                is_quiet.store(true, Ordering::Relaxed);
            }
            video.look(s)
        };
        s.stop.or_when(begins, work)
    }

    /// Not found on 2.4 GHz during video: it may be on 5 GHz.
    pub(super) fn pause(&mut self) {
        if self.low {
            for on in self.chosen_5() {
                self.troubles[on].get_or_insert(Trouble::Paused);
            }
        }
    }
}
