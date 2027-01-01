//! What starts by itself: at power-on, and again after another start of the core in the same power-on. And those that the network
//! does not come without.

use std::collections::BTreeSet;

use tg_plugin::{Need, Status};

use super::{Entry, Phase, Supervisor, NETWORK_OFF};

pub(super) fn queued() -> Status {
    Status {
        text: "Queued".into(),
        ..Status::default()
    }
}

impl Supervisor {
    /// Everything that the user has on, also what waits or has failed.
    pub fn wanted(&self) -> impl Iterator<Item = &str> {
        self.plugins
            .iter()
            .filter(|p| p.wanted)
            .map(|p| p.id.as_str())
    }

    /// Whether the user switched the network off by hand.
    pub fn is_network_off(&self) -> bool {
        self.network_off
    }

    pub fn at_power_on(&self) -> &BTreeSet<String> {
        &self.store.now.at_power_on
    }

    /// The core calls this once per power-on.
    pub fn power_on(&mut self) {
        self.queue(&self.at_power_on().clone());
        self.start_queued();
    }

    /// These start with [`Self::start_queued`]; until then they say so. Not one that the user switched off meanwhile.
    pub fn queue(&mut self, ids: &BTreeSet<String>) {
        let ids = self.without_lost(ids);
        for p in self.plugins.iter_mut().filter(|p| ids.contains(&p.id)) {
            if p.info.follows.is_empty() && !p.off_by_hand {
                (p.wanted, p.queued) = (true, true);
            }
        }
    }

    /// Whether the network comes is its own choice: nobody else brings it up here, and what needs it waits for it.
    pub fn start_queued(&mut self) {
        let by_hand = self.network_off;
        let stays_off = self.giver().is_some_and(|g| {
            let p = &self.plugins[g];
            by_hand || !(p.phase.is_on() || p.queued)
        });
        self.network_off = stays_off;
        for i in 0..self.plugins.len() {
            let gives = self.giver() == Some(i);
            let p = &mut self.plugins[i];
            if !std::mem::take(&mut p.queued) || stays_off && gives {
                continue;
            }
            if stays_off && p.info.needs.contains(&Need::Network) {
                // off, and not failed: nothing went wrong
                p.phase = Phase::Off;
                p.status.text = NETWORK_OFF.into();
                p.with_network = true;
                eprintln!("{}: not started: {NETWORK_OFF}", p.id);
                continue;
            }
            let id = p.id.clone();
            self.switch(&id, true);
        }
        self.network_off = by_hand;
    }

    /// After another start of the core in the same power-on: what was off then the user had switched off.
    pub fn were_off(&mut self, but: &BTreeSet<String>, network_off: bool) {
        let auto = &self.store.now.at_power_on;
        for p in &mut self.plugins {
            // or just now, while the choices could not be read
            p.off_by_hand |= auto.contains(&p.id) && !but.contains(&p.id);
        }
        let is_on = self.giver().is_some_and(|g| self.plugins[g].wanted);
        self.network_off |= network_off && !is_on;
    }

    /// Instead of a start: they say why not. One press starts each of them.
    pub fn not_started(&mut self, ids: &BTreeSet<String>, why: &str) {
        for p in self.plugins.iter_mut().filter(|p| ids.contains(&p.id)) {
            if p.info.follows.is_empty() {
                (p.wanted, p.queued) = (true, false);
                p.phase = Phase::Failed(why.into());
            }
        }
    }

    /// Once for each start of the network, by whomever: those that watch over it and that the user wants.
    pub(super) fn start_guards(&mut self) {
        if std::mem::replace(&mut self.guards_asked, true) {
            return;
        }
        for i in 0..self.plugins.len() {
            if self.is_wanted_guard(i) && !self.plugins[i].phase.is_on() {
                eprintln!("{}: starts with the network", self.plugins[i].id);
                self.plugins[i].wanted = true;
                self.switch_one(i, true);
            }
        }
    }

    fn is_wanted_guard(&self, i: usize) -> bool {
        let p = &self.plugins[i];
        let auto = self.store.now.at_power_on.contains(&p.id) && !p.off_by_hand;
        p.info.guards_network && (p.wanted || auto)
    }

    /// The network starts, though one that should watch over it does not run.
    pub(super) fn tell_unguarded(&self) {
        for i in (0..self.plugins.len()).filter(|i| self.is_wanted_guard(*i)) {
            let p = &self.plugins[i];
            if p.phase != Phase::On {
                eprintln!("the network starts without {}", p.id);
            }
        }
    }
}

impl Entry {
    pub(super) fn is_queued(&self) -> bool {
        self.queued && self.phase == Phase::Off
    }

    pub(super) fn shown_phase(&self) -> &Phase {
        if self.is_queued() {
            &Phase::Waiting
        } else {
            &self.phase
        }
    }
}
