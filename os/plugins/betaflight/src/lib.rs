//! Betaflight setup: a flight controller on the goggles' USB-C port, without a computer. What it can do and its order are those
//! of "Betaflight Configurator" for tinkerglass by kalabayevaltair (AGPL-3.0-or-later), written anew.

mod backup;
mod backup_page;
mod change;
mod cli;
mod craft;
mod desk;
mod fc;
mod find;
mod inbox;
mod journal;
mod keep;
mod line;
mod list;
mod look;
mod msp;
mod profiles;
mod record;
mod rows;
mod settings;
mod shelf;
mod state;
#[cfg(test)]
mod testing;
mod values;
mod work;

use std::marker::PhantomData;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tg_air::Air;
use tg_plugin::{Core, Info, Page, Plugin, Result, Setting, Tone};

use desk::Desk;
use rows::in_lines;
use work::{Order, Seen, Work};

const NAME: &str = "craft_name";

/// Where it finds the goggles.
pub trait Place {
    /// `own`: the plugin's folder. The root folder of the system.
    fn root(own: &Path) -> PathBuf;
}

pub struct Goggles;

impl Place for Goggles {
    fn root(_: &Path) -> PathBuf {
        "/".into()
    }
}

/// Not below `run`: that goes into tinkerglass's report, and a craft's name can be a person's.
fn old_values(own: &Path) -> std::io::Result<PathBuf> {
    let home = own.ancestors().nth(2).unwrap_or(own);
    let folder = home.join("data/betaflight");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&folder)?;
    Ok(folder)
}

/// The active ones.
fn profiles(seen: &Seen) -> Option<(Option<u8>, Option<u8>)> {
    let values = &seen.craft.as_ref()?.values;
    Some((values.rate_profile, values.pid_profile))
}

pub struct Betaflight<P = Goggles> {
    work: Work,
    root: PathBuf,
    desk: Desk,
    seen: Seen,
    page: Option<Page>,
    place: PhantomData<P>,
}

impl<P: Place> Betaflight<P> {
    fn show(&mut self, core: &mut Core) {
        let seen = self.work.seen();
        let air = Air::look(&self.root);
        let is_lost = seen.craft.is_none() && self.seen.craft.is_some();
        if seen.session != self.seen.session || is_lost {
            self.desk.clear();
        }
        if profiles(&seen) != profiles(&self.seen) && seen.session == self.seen.session {
            self.desk.moved();
        }
        if seen.done != self.seen.done {
            if let Some(said) = &seen.said {
                let is_begun = seen.kept.as_ref().is_some_and(|k| k.begun.is_some());
                self.desk.done(said, is_begun);
                let said = said.as_ref().unwrap_or_else(|why| why);
                if !said.is_empty() {
                    core.log(said);
                }
            }
            self.desk.propose(&seen, air);
        }
        self.seen = seen;
        let page = in_lines(self.desk.page(&self.seen, air));
        if self.page.as_ref() != Some(&page) {
            core.page(page.clone());
            self.status(core);
            self.page = Some(page);
        }
    }

    fn status(&self, core: &mut Core) {
        match &self.seen.craft {
            Some(c) if c.status.armed => core.status(Tone::Warning, "Armed", &c.identity.name()),
            Some(c) => core.status(Tone::Good, "Connected", &c.identity.name()),
            None if self.seen.missing.is_empty() => core.status(Tone::Quiet, "Not connected", ""),
            None => core.status(Tone::Warning, "Not ready", &self.seen.missing),
        }
    }
}

impl<P: Place> Plugin for Betaflight<P> {
    fn info() -> Info {
        let help = "Bench only, over USB-C. Propellers and transmitter off";
        Info::new("Betaflight setup", help)
            .setting(
                Setting::text(NAME, "New craft name", "")
                    .help("Up to 16 characters. Applied by Craft name"),
            )
            .reads_card()
            .tick(Duration::from_millis(300))
    }

    fn start(core: &mut Core) -> Result<Self> {
        let root = P::root(core.folder());
        let work = Work::start(root.clone(), old_values(core.folder())?)?;
        let mut it = Betaflight {
            work,
            root,
            desk: Desk::default(),
            seen: Seen::default(),
            page: None,
            place: PhantomData,
        };
        it.show(core);
        Ok(it)
    }

    fn tick(&mut self, core: &mut Core) {
        self.show(core);
    }

    fn pressed(&mut self, core: &mut Core, row: &str) {
        let air = Air::look(&self.root);
        let yes = self.desk.pressed(&self.seen, air, core.setting(NAME), row);
        if let Some(yes) = yes {
            let order = Order {
                task: yes.task,
                answered: yes.answered,
                session: self.seen.session,
            };
            if !self.work.order(order) {
                core.fail("USB connection stopped");
            }
        }
        self.show(core);
    }

    /// Something that is being written is written and read back first.
    fn stop(self) {
        self.work.stop();
    }
}
