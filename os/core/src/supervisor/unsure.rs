//! When nobody can tell what the user chose: the file is damaged, or the storage does not give it. Then what opens something to others has its
//! closed value (`Setting::unsure`), and nothing starts by itself but those that watch over the network.
//!
//! Damaged: that is written at once, and the Wi-Fi stays off until somebody switches it on. Not readable: nothing is written, the Wi-Fi waits,
//! and all goes on as chosen once the file can be read.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use tg_plugin::wire::ToPlugin;
use tg_plugin::{login, Settings, Status, Tone};

use super::{Entry, Phase, Supervisor};
use crate::store::{Choices, Found};
use crate::{before_share, device_login, old_band};

/// Between two tries to read it.
const AGAIN: Duration = Duration::from_secs(2);

/// What the network says meanwhile.
pub(super) struct Says {
    unreadable: Status,
    lost: Status,
}

impl Says {
    pub(super) fn new() -> Self {
        let status = |text: &str| Status {
            tone: Tone::Warning,
            text: text.into(),
            ..Status::default()
        };
        Says {
            unreadable: status("Not started: settings unreadable"),
            lost: status("Wi-Fi networks lost: settings damaged"),
        }
    }
}

impl Supervisor {
    /// The storage does not give the file with the choices.
    pub fn is_unreadable(&self) -> bool {
        self.store.found == Found::Unreadable
    }

    /// It was damaged when this core looked at it.
    pub fn was_damaged(&self) -> bool {
        self.was_damaged
    }

    /// After the file was looked at: what is older is taken over, or all is closed.
    pub(super) fn settle(&mut self) {
        match self.store.found {
            Found::Unreadable => {
                eprintln!("settings unreadable: closed, and the network waits");
                self.store.now = self.closed();
            }
            Found::Damaged => {
                self.close_for_good();
                if let Err(e) = self.store.keep(self.store.now.clone()) {
                    eprintln!("the closed settings are not saved yet: {e}");
                }
            }
            Found::New | Found::Whole => self.take_over(),
        }
    }

    fn close_for_good(&mut self) {
        eprintln!("settings damaged: closed, Wi-Fi networks lost");
        self.was_damaged = true;
        self.store.now = Choices {
            lost: true,
            ..self.closed()
        };
    }

    /// The closed value of each setting that has one. Who watches over the network comes with it.
    fn closed(&self) -> Choices {
        let mut closed = Choices::default();
        for p in &self.plugins {
            if p.info.guards_network {
                closed.at_power_on.insert(p.id.clone());
            }
            let of = p.info.settings.iter();
            let of = of.filter_map(|s| Some((s.key.clone(), s.unsure.clone()?)));
            let of: Settings = of.collect();
            if !of.is_empty() {
                closed.settings.insert(p.id.clone(), of);
            }
        }
        closed
    }

    fn take_over(&mut self) {
        let (store, plugins) = (&mut self.store, &self.plugins);
        if let Some(new) = device_login::taken_over(&store.now) {
            // else it is tried again at the next start
            match store.keep(new) {
                Ok(()) => eprintln!("the login is taken over from a service"),
                Err(e) => eprintln!("the login is not taken over yet: {e}"),
            }
        }
        let has_band = plugins.iter().filter(|p| p.id == old_band::ID).any(|p| {
            let mut all = p.info.settings.iter();
            all.any(|s| s.key == old_band::KEY && s.allows(old_band::NEW))
        });
        if let Some(new) = old_band::taken_over(&store.now).filter(|_| has_band) {
            // else it counts for this start, and is tried again at the next one
            if let Err(e) = store.keep(new.clone()) {
                eprintln!("the band of the Wi-Fi is not taken over yet: {e}");
                store.now = new;
            }
        }
        if let Some(new) = before_share::view_noted(&store.now) {
            if let Err(e) = store.keep(new.clone()) {
                eprintln!("the goggles view is not taken over yet: {e}");
                store.now = new;
            }
        }
        let shares = |key: &str| {
            let mut all = plugins.iter().filter(|p| p.id == before_share::ID);
            all.any(|p| p.info.settings.iter().any(|s| s.key == key))
        };
        let was_read = store.found == Found::Whole;
        let noted = before_share::noted(&store.now, was_read).filter(|_| shares(before_share::KEY));
        let feed = before_share::feed_noted(noted.as_ref().unwrap_or(&store.now))
            .filter(|_| shares(before_share::FEED));
        if let Some(new) = feed.or(noted) {
            if !was_read {
                // written with the first that is kept
                store.now = new;
            } else if let Err(e) = store.keep(new) {
                eprintln!("who may see the screen is not noted yet: {e}");
            }
        }
    }

    /// Whether the file can be read now. Those that run hear what was chosen.
    pub(super) fn read_again(&mut self) -> bool {
        if !self.is_unreadable() || self.tried.elapsed() < AGAIN {
            return false;
        }
        self.tried = Instant::now();
        let was: Vec<Settings> = (0..self.plugins.len()).map(|i| self.given(i)).collect();
        if !self.store.look_again() {
            return false;
        }
        eprintln!("the settings can be read again");
        self.settle();
        for (i, was) in was.iter().enumerate() {
            for (key, value) in self.given(i) {
                if was.get(&key) != Some(&value) {
                    self.plugins[i].send(&ToPlugin::Setting { key, value });
                }
            }
        }
        true
    }

    /// A new password of the device always works, or nobody could get in any more. For it a file that cannot be read is given up.
    pub(super) fn give_up_for(&mut self, key: &str, value: &str) {
        if self.is_unreadable() && key == login::PASSWORD && !value.is_empty() {
            self.store.give_up();
            self.close_for_good();
        }
    }

    /// The network does not start with settings that nobody knows.
    pub(super) fn holds(&self, i: usize) -> bool {
        self.is_unreadable() && self.giver() == Some(i)
    }

    /// Not at power-on nor after another start of the core: only when somebody switches it on.
    pub(super) fn without_lost(&self, ids: &BTreeSet<String>) -> BTreeSet<String> {
        let gone = self.giver().filter(|_| self.store.now.lost);
        let gone = gone.map(|g| &self.plugins[g].id);
        ids.iter().filter(|id| gone != Some(id)).cloned().collect()
    }

    /// Instead of its own status, for the user.
    pub(super) fn says(&self, p: &Entry) -> Option<&Status> {
        let gives = self.giver().is_some_and(|g| self.plugins[g].id == p.id);
        let rests = matches!(p.phase, Phase::Off | Phase::Waiting);
        if !gives || !rests {
            return None;
        }
        if self.is_unreadable() {
            return Some(&self.unsure.unreadable);
        }
        let is_lost = self.store.now.lost && p.phase == Phase::Off;
        is_lost.then_some(&self.unsure.lost)
    }
}
