//! The values from before this service changed them, so that they can be put back. One file for each flight controller and
//! firmware: what belongs to another one is never offered.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tg_sys::spare;

use crate::fc::Identity;
use crate::values::Values;

/// A change that was begun. It is written down before the first command, and goes when all of it was read back.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Begun {
    pub to: Values,
    /// `to` is what the flight controller had itself before.
    pub back: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// The pilot's own, from before the first change. Written down once: gone only when they are proven to be back and saved, or
    /// when the pilot changes something else after a save.
    pub old: Values,
    /// As this service left it. A profile that is missing here: nobody knows.
    pub now: Values,
    /// The flight controller keeps `now` without power.
    pub saved: bool,
    /// What it has kept since the last save: comes back without power. None: the old values.
    #[serde(default)]
    pub stored: Option<Values>,
    pub begun: Option<Begun>,
    /// Which profiles the pilot had when it was begun.
    #[serde(default)]
    pub at: Values,
}

/// Its number is only hexadecimal digits, see `fc::uid`; the rest is made so.
fn file(folder: &Path, craft: &Identity) -> PathBuf {
    let (major, minor) = craft.api;
    let text = format!(
        "old-{}-{}-{}-{}-{major}.{minor}",
        craft.uid, craft.board, craft.variant, craft.version
    );
    let safe = |c: char| {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '.') {
            c
        } else {
            '_'
        }
    };
    folder.join(text.chars().map(safe).collect::<String>() + ".json")
}

impl Kept {
    /// A copy that cannot be read is none.
    pub fn load(folder: &Path, craft: &Identity) -> Option<Self> {
        let path = file(folder, craft);
        let text = fs::read_to_string(&path).ok()?;
        let kept: Option<Kept> = serde_json::from_str(&text).ok();
        let whole = kept.filter(|k| {
            let begun = k.begun.as_ref().is_none_or(|b| b.to.is_whole());
            let stored = k.stored.as_ref().is_none_or(Values::is_whole);
            k.old.is_whole() && k.now.is_whole() && stored && begun
        });
        if whole.is_none() {
            eprintln!("{} cannot be read", path.display());
        }
        whole
    }

    /// Whole or not at all, also when the power goes.
    pub fn store(&self, folder: &Path, craft: &Identity) -> io::Result<()> {
        let whole = file(folder, craft);
        let mut part = whole.clone().into_os_string();
        part.push(".part");
        let text = serde_json::to_string(self)?;
        spare::save(&whole, text.len(), || {
            let mut out = fs::File::create(&part)?;
            out.write_all(text.as_bytes())?;
            out.sync_all()?;
            fs::rename(&part, &whole)?;
            fs::File::open(folder)?.sync_all()
        })
    }

    pub fn forget(folder: &Path, craft: &Identity) -> io::Result<()> {
        match fs::remove_file(file(folder, craft)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    /// Before something is written: what was not changed yet joins the old values. A change after a save begins a new copy;
    /// the way back never does.
    pub fn before(kept: Option<Kept>, now: &Values, begun: Begun) -> Kept {
        let open = kept.filter(|k| !k.saved || begun.back).unwrap_or_default();
        let to = Values {
            // where the pilot is, when the change says nothing about it
            rate_profile: begun.to.rate_profile.or(now.rate_profile),
            pid_profile: begun.to.pid_profile.or(now.pid_profile),
            ..begun.to
        };
        Kept {
            old: now.with(&open.old),
            now: now.with(&open.now).with(now),
            saved: false,
            stored: open.stored,
            begun: Some(Begun { to, ..begun }),
            at: Values {
                rate_profile: now.rate_profile,
                pid_profile: now.pid_profile,
                ..Values::default()
            },
        }
    }

    /// The change is on the flight controller, and was read back as `seen`.
    pub fn ended(self, seen: &Values) -> Kept {
        let to = self.begun.map(|b| b.to).unwrap_or_default();
        Kept {
            now: self.now.with(&to).with(seen),
            begun: None,
            ..self
        }
    }

    /// `seen` was read from the flight controller, and something may have happened since. None: it is proven that nothing is
    /// left to put back. In doubt it stays.
    pub fn met(self, seen: &Values) -> Option<Kept> {
        if self.begun.is_none() && (self.saved || self.now.parts(seen).is_empty()) {
            return Some(self);
        }
        let to = self.begun.as_ref().map(|b| b.to.clone());
        let all = [
            Some(&self.now),
            Some(&self.old),
            self.stored.as_ref(),
            to.as_ref(),
        ];
        let all: Vec<&Values> = all.into_iter().flatten().collect();
        let known = Values {
            name: sure_one(&all, |v| &v.name),
            vtx: sure_one(&all, |v| &v.vtx),
            battery: sure_one(&all, |v| &v.battery),
            rates: sure(&all, |v| &v.rates),
            pids: sure(&all, |v| &v.pids),
            ..self.now.clone()
        };
        let now = known.with(seen);
        let begun = self.begun.filter(|b| !now.parts(&b.to).is_empty());
        let kept = Kept { now, begun, ..self };
        let matters = kept.is_changed() || kept.begun.as_ref().is_some_and(|b| b.back);
        matters.then_some(kept)
    }

    /// The flight controller has saved what it has now. None: that is the old values.
    pub fn after_save(self) -> Option<Kept> {
        let kept = Kept {
            saved: true,
            stored: Some(self.now.clone()),
            ..self
        };
        kept.is_changed().then_some(kept)
    }

    /// Something else than the old values is there, or would come back without power.
    pub fn is_changed(&self) -> bool {
        let other = |v: &Values| !v.parts(&self.old).is_empty();
        self.differs_now() || self.stored.as_ref().is_some_and(other)
    }

    pub fn differs_now(&self) -> bool {
        !self.now.parts(&self.old).is_empty()
    }
}

/// Of the profiles that cannot be seen now: those that are the same wherever they are named.
fn sure<T: Clone + PartialEq>(
    all: &[&Values],
    of: impl Fn(&Values) -> &BTreeMap<u8, T>,
) -> BTreeMap<u8, T> {
    let same = |p: &u8, one: &T| all.iter().all(|v| of(v).get(p).is_none_or(|o| o == one));
    let first = all.first().map(|v| of(v).clone()).unwrap_or_default();
    first.into_iter().filter(|(p, one)| same(p, one)).collect()
}

/// The same for one value.
fn sure_one<T: Clone + PartialEq>(
    all: &[&Values],
    of: impl Fn(&Values) -> &Option<T>,
) -> Option<T> {
    let one = of(all.first()?).as_ref()?;
    let same = all.iter().all(|v| of(v).as_ref().is_none_or(|o| o == one));
    same.then(|| one.clone())
}

#[cfg(test)]
#[path = "keep_tests.rs"]
mod tests;
