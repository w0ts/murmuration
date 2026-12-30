//! The values from before this service changed them, so that they can be put back. One file for each flight controller and
//! firmware: what belongs to another one is never offered.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tg_sys::spare;

use crate::fc::Identity;
use crate::profiles::Profiles;
use crate::record;
use crate::values::Values;

/// A change that was begun. It is written down before the first command, and goes when all of it was read back.
#[derive(Clone, Debug, PartialEq)]
pub struct Begun {
    pub to: Values,
    /// `to` is what the flight controller had itself before.
    pub back: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    /// The pilot's own, from before the first change. Written down once: gone only when they are proven to be back and saved, or
    /// when the pilot changes something else after a save.
    pub old: Values,
    /// As this service left it. A profile that is missing here: nobody knows.
    pub now: Values,
    /// The flight controller keeps `now` without power.
    pub saved: bool,
    /// What it has kept since the last save: comes back without power. None: the old values.
    pub stored: Option<Values>,
    /// A save without an answer: the flight controller may have stored this one instead.
    pub tried: Option<Values>,
    pub begun: Option<Begun>,
    /// Which profiles the pilot had when it was begun.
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
    folder.join(text.chars().map(safe).collect::<String>() + ".txt")
}

/// In the goggles' own storage. Whole or not at all, also when the power goes.
pub fn store(folder: &Path, whole: &Path, text: &str) -> io::Result<()> {
    let mut part = whole.as_os_str().to_owned();
    part.push(".part");
    spare::save(whole, text.len(), || {
        let mut out = fs::File::create(&part)?;
        out.write_all(text.as_bytes())?;
        out.sync_all()?;
        fs::rename(&part, whole)?;
        fs::File::open(folder)?.sync_all()
    })
}

impl Kept {
    /// A copy that cannot be read is none.
    pub fn load(folder: &Path, craft: &Identity) -> Option<Self> {
        let path = file(folder, craft);
        let text = fs::read_to_string(&path).ok()?;
        let kept = record::read(&text);
        if kept.is_none() {
            // not overwritten by the next change: somebody may still read it
            let bad = path.with_extension("bad");
            eprintln!(
                "{} cannot be read: {:?}",
                path.display(),
                fs::rename(&path, bad)
            );
        }
        kept
    }

    pub fn is_there(folder: &Path, craft: &Identity) -> bool {
        file(folder, craft).exists()
    }

    pub fn store(&self, folder: &Path, craft: &Identity) -> io::Result<()> {
        store(folder, &file(folder, craft), &record::write(self))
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
        // another profile alone is no new tune: the first values stay the way back
        let is_choice = begun.to.is_choice();
        let goes_on = |k: &Kept| !k.saved || begun.back || is_choice;
        let open = kept.filter(goes_on).unwrap_or_default();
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
            tried: open.tried,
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
            self.tried.as_ref(),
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

    /// Before the command to save: when no answer comes, the flight controller may have stored it or not.
    pub fn perhaps_saved(self) -> Kept {
        let base = self.stored.as_ref().unwrap_or(&self.old);
        // an earlier one that says more than this stays
        let is_news = !base.parts(&self.now).is_empty() || self.tried.is_none();
        let tried = if is_news {
            Some(self.now.clone())
        } else {
            self.tried
        };
        Kept { tried, ..self }
    }

    /// `seen` was read again: what is in a profile that was changed and is active now.
    pub fn seen_again(self, seen: &Values) -> Kept {
        let news = Values {
            rates: seen.rates.only(|p, _| self.old.rates.get(p).is_some()),
            pids: seen.pids.only(|p, _| self.old.pids.get(p).is_some()),
            ..Values::default()
        };
        Kept {
            now: self.now.with(&news),
            ..self
        }
    }

    /// The flight controller has saved what it has now. None: that is the old values.
    pub fn after_save(self) -> Option<Kept> {
        let kept = Kept {
            saved: true,
            stored: Some(self.now.clone()),
            tried: None,
            ..self
        };
        kept.is_changed().then_some(kept)
    }

    /// Something else than the old values is there, or would come back without power.
    pub fn is_changed(&self) -> bool {
        let other = |v: &Values| !v.parts(&self.old).is_empty();
        let maybe = [&self.stored, &self.tried];
        self.differs_now() || maybe.into_iter().flatten().any(other)
    }

    pub fn differs_now(&self) -> bool {
        !self.now.parts(&self.old).is_empty()
    }
}

/// Of the profiles that cannot be seen now: those that are the same wherever they are named.
fn sure<T: Clone + PartialEq>(
    all: &[&Values],
    of: impl Fn(&Values) -> &Profiles<T>,
) -> Profiles<T> {
    let same = |p: u8, one: &T| all.iter().all(|v| of(v).get(p).is_none_or(|o| o == one));
    all.first().map(|v| of(v).only(same)).unwrap_or_default()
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
