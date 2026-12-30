//! Talks to the flight controller, apart from the plugin's own functions: those may not wait.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tg_air::Question;

use crate::backup::About;
use crate::change::Change;
use crate::craft::Craft;
use crate::find::{find, Found};
use crate::inbox::{Inbox, Next};
use crate::journal::Journal;
use crate::keep::{Begun, Kept};
use crate::line::{Fault, Line};
use crate::list::Item;
use crate::shelf::Entry;
use crate::state::{is_all_known, is_left, may_write, needs_backup, stopped};
use crate::values::Values;

mod full;

const LOOK: Duration = Duration::from_millis(700);
/// So many times without an answer: it is gone.
const SILENT: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    /// What the user saw.
    pub from: Values,
    pub to: Values,
    /// `to` is what the flight controller had itself before.
    pub back: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Task {
    Write(Box<Edit>),
    /// With what the user saw: the flight controller keeps everything that it has.
    Save(Box<Values>),
    Calibrate(Box<Values>),
    Restart,
    UpdateMode,
    Full(Full),
}

/// With all settings, through Betaflight's command line.
#[derive(Clone, Debug, PartialEq)]
pub enum Full {
    /// Everything to the SD card.
    Backup,
    /// Which backups are there.
    List,
    /// With the one in this file.
    Compare(String),
    Restore(Box<Plan>),
    /// Whether a restore that was interrupted is there.
    Verify,
    /// What is there stays, whatever it is.
    EndRestore,
}

/// A backup next to what the flight controller has: what the user says yes to.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub file: String,
    pub about: About,
    pub items: Vec<Item>,
    /// Without comments: still the same when it begins?
    now: String,
    to: String,
}

pub struct Order {
    pub task: Task,
    pub answered: Option<Question>,
    /// The flight controller that the user saw.
    pub session: u32,
}

/// What the plugin shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub craft: Option<Craft>,
    pub kept: Option<Kept>,
    /// Why there is none.
    pub missing: String,
    /// Another number for each time one comes.
    pub session: u32,
    /// How the last order ended, and how many there were.
    pub said: Option<Result<String, String>>,
    pub done: u32,
    /// What an order does now. Empty: nothing long.
    pub doing: String,
    /// A full backup was made since it was connected.
    pub backed: bool,
    pub backups: Vec<Entry>,
    /// Compared, and waits for a yes.
    pub plan: Option<Plan>,
    /// A restore that stopped while the flight controller saved it.
    pub restore: Option<Journal>,
}

pub struct Work {
    seen: Arc<Mutex<Seen>>,
    inbox: Arc<Inbox<Order>>,
    thread: Option<JoinHandle<()>>,
}

fn lock(seen: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Work {
    /// `folder`: for the old values.
    pub fn start(root: PathBuf, folder: PathBuf) -> std::io::Result<Self> {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let inbox = Arc::new(Inbox::new());
        let hand = Hand {
            root,
            folder,
            seen: seen.clone(),
            line: None,
            silent: 0,
            inbox: inbox.clone(),
            backed: None,
            restarted: None,
        };
        let thread = thread::Builder::new()
            .name("line".into())
            .spawn(move || hand.run())?;
        Ok(Work {
            seen,
            inbox,
            thread: Some(thread),
        })
    }

    pub fn seen(&self) -> Seen {
        lock(&self.seen).clone()
    }

    pub fn order(&self, order: Order) -> bool {
        let is_there = self.thread.as_ref().is_some_and(|t| !t.is_finished());
        is_there && self.inbox.put(order)
    }

    /// Waits for what is being written.
    pub fn stop(mut self) {
        self.inbox.end();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Hand {
    root: PathBuf,
    folder: PathBuf,
    seen: Arc<Mutex<Seen>>,
    line: Option<Line>,
    silent: u32,
    inbox: Arc<Inbox<Order>>,
    /// The number of the one that a full backup was made of since it was connected.
    backed: Option<String>,
    /// It was told to restart: what comes back soon is no new connection.
    restarted: Option<Instant>,
}

impl Hand {
    fn run(mut self) {
        loop {
            self.look();
            match self.inbox.next(LOOK) {
                Next::Order(order) => self.follow(&order),
                Next::Nothing => {}
                Next::End => return,
            }
        }
    }

    fn look(&mut self) {
        let Some(line) = &mut self.line else {
            return self.connect();
        };
        let Some(mut craft) = lock(&self.seen).craft.clone() else {
            return self.lose("");
        };
        if craft.only_shown().is_some() && craft.identity.only_shown().is_some() {
            // nothing of it is read again; whether it is still there is
            if find(&self.root) == Found::Nothing {
                self.lose("");
            }
            return;
        }
        match craft.look(line) {
            Ok(()) => {
                self.silent = 0;
                let mut seen = lock(&self.seen);
                seen.kept = seen.kept.take().map(|k| k.seen_again(&craft.values));
                seen.craft = Some(craft);
            }
            Err(Fault::Silent) if self.silent < SILENT => self.silent += 1,
            Err(fault) => self.lose(fault.text()),
        }
    }

    fn lose(&mut self, why: &str) {
        self.line = None;
        self.silent = 0;
        let mut seen = lock(&self.seen);
        (seen.craft, seen.kept, seen.restore, seen.plan) = (None, None, None, None);
        seen.missing = why.into();
    }

    fn connect(&mut self) {
        let path = match find(&self.root) {
            Found::Line(path) => path,
            Found::Nothing => return self.lose(""),
            Found::UpdateMode => {
                return self.lose("Update mode (DFU). To exit: disconnect USB and battery")
            }
            Found::NoLine => return self.lose("USB serial chip not supported"),
        };
        match self.greet(&path) {
            Ok(()) => {}
            Err(why) => self.lose(&why),
        }
    }

    fn greet(&mut self, path: &Path) -> Result<(), String> {
        let mut line = Line::open(path).map_err(|e| format!("USB connection failed: {e}"))?;
        let craft = Craft::read(&mut line).map_err(|fault| match fault {
            Fault::Silent => self.free(&mut line).unwrap_or(fault.text()),
            fault => fault.text(),
        })?;
        let had_copy = Kept::is_there(&self.folder, &craft.identity);
        let kept = Kept::load(&self.folder, &craft.identity);
        let is_damaged = had_copy && kept.is_none();
        let kept = kept.and_then(|k| self.met(k, &craft));
        self.line = Some(line);
        self.unmark(&craft.identity.uid);
        let is_soon = self
            .restarted
            .take()
            .is_some_and(|t| t.elapsed() < full::RETURNS);
        let is_same = is_soon && self.backed.as_ref() == Some(&craft.identity.uid);
        self.backed = self.backed.take().filter(|_| is_same);
        let mut seen = lock(&self.seen);
        if is_damaged {
            seen.said = Some(Err("Backup damaged. Previous values not available".into()));
            seen.done += 1;
        }
        seen.session += 1;
        seen.missing.clear();
        (seen.craft, seen.kept, seen.backed) = (Some(craft), kept, is_same);
        drop(seen);
        if let Some(said) = self.met_restore() {
            let mut seen = lock(&self.seen);
            seen.said = Some(Err(said));
            seen.done += 1;
        }
        Ok(())
    }

    fn met(&self, kept: Kept, craft: &Craft) -> Option<Kept> {
        let kept = kept.met(&craft.values);
        if kept.is_none() {
            self.forget(craft);
        }
        kept
    }

    fn forget(&self, craft: &Craft) {
        if let Err(e) = Kept::forget(&self.folder, &craft.identity) {
            eprintln!("the old values stay: {e}");
        }
    }

    fn follow(&mut self, order: &Order) {
        let (craft, session) = {
            let mut seen = lock(&self.seen);
            // a comparison counts until something else is asked for
            seen.plan = None;
            (seen.craft.clone(), seen.session)
        };
        let said = match craft {
            Some(craft) if session == order.session => self.change(&craft, order),
            _ => Err("Flight controller disconnected. Nothing changed".into()),
        };
        let mut seen = lock(&self.seen);
        seen.said = Some(said);
        seen.done += 1;
        seen.doing.clear();
    }

    fn full(
        &mut self,
        craft: &Craft,
        answered: Option<Question>,
        task: &Full,
    ) -> Result<String, String> {
        match task {
            Full::List => return self.list(),
            Full::EndRestore => return self.end_restore(craft),
            // the restart would lose them
            _ => is_left(lock(&self.seen).kept.as_ref(), true)?,
        }
        match task {
            Full::Compare(file) => self.compare(craft, answered, file),
            Full::Restore(plan) => self.restore(craft, answered, plan),
            Full::Verify => self.verify(craft, answered),
            _ => self.back_up(craft, answered),
        }
    }

    fn change(&mut self, craft: &Craft, order: &Order) -> Result<String, String> {
        if let Some(why) = craft.only_shown() {
            return Err(why.into());
        }
        let is_kept = matches!(
            order.task,
            Task::Write(_) | Task::Save(_) | Task::Calibrate(_)
        );
        if is_kept && lock(&self.seen).restore.is_some() {
            return Err("Check the interrupted restore first".into());
        }
        let is_first = matches!(order.task, Task::Write(_) | Task::Calibrate(_));
        let is_backed = self.backed.is_some();
        if let Task::Write(edit) = &order.task {
            may_write(
                lock(&self.seen).kept.as_ref(),
                is_backed,
                &edit.to,
                edit.back,
            )?;
        }
        if is_first && needs_backup(lock(&self.seen).kept.as_ref(), is_backed) {
            self.back_up(craft, order.answered)
                .map_err(|why| format!("{why}. Nothing changed"))?;
        }
        if let Task::Save(seen) | Task::Calibrate(seen) = &order.task {
            // both keep everything for good
            is_left(
                lock(&self.seen).kept.as_ref(),
                matches!(order.task, Task::Calibrate(_)),
            )?;
            is_all_known(lock(&self.seen).kept.as_ref(), seen)?;
        }
        let last = lock(&self.seen).kept.clone();
        if let (Task::Save(seen), Some(kept)) = (&order.task, last.clone()) {
            let now = kept.now.with(seen);
            let noted = self.keep(craft, Some(Kept { now, ..kept }.perhaps_saved()));
            if let Err(why) = noted {
                lock(&self.seen).kept = last;
                return Err(format!("{why}. Not saved"));
            }
        }
        let line = self.line.as_mut().ok_or(Fault::Gone.text())?;
        let mut change = Change {
            line,
            root: &self.root,
            answered: order.answered,
            touched: false,
        };
        match &order.task {
            Task::Write(edit) => self.write(craft, order.answered, edit),
            Task::Save(seen) => {
                let saved = change.save(seen);
                if let (Err(why), false) = (&saved, change.touched) {
                    self.keep(craft, last)?;
                    return Err(format!("{why}. Not saved"));
                }
                saved?;
                self.mark_saved(craft, seen)?;
                Ok("Saved to flight controller".into())
            }
            Task::Calibrate(seen) => {
                change.calibrate(seen)?;
                Ok("Accelerometer calibrated and saved".into())
            }
            Task::Full(task) => self.full(craft, order.answered, task),
            Task::Restart => {
                change.restart()?;
                self.restarted = Some(Instant::now());
                self.lose("Restarting");
                Ok("Restarting".into())
            }
            Task::UpdateMode => {
                change.update_mode()?;
                self.lose("Starting update mode");
                Ok("Starting update mode".into())
            }
        }
    }

    fn write(
        &mut self,
        craft: &Craft,
        answered: Option<Question>,
        edit: &Edit,
    ) -> Result<String, String> {
        let Edit { from, to, back } = edit;
        let limits = (!back).then_some(craft);
        let last = lock(&self.seen).kept.clone();
        let begun = Begun {
            to: to.clone(),
            back: *back,
        };
        let begun = Kept::before(last.clone(), from, begun);
        // no copy, no change
        let kept = begun.store(&self.folder, &craft.identity);
        kept.map_err(|e| format!("Backup failed: {e}"))?;
        let line = self.line.as_mut().ok_or(Fault::Gone.text())?;
        let mut change = Change {
            line,
            root: &self.root,
            answered,
            touched: false,
        };
        let written = change.write(limits, from, to);
        if let (Err(why), false) = (&written, change.touched) {
            self.keep(craft, last)?;
            return Err(format!("{why}. Nothing changed"));
        }
        let after = match crate::craft::values(line) {
            Ok(after) => after,
            Err(fault) => {
                // the file says what was begun; it is looked at when the flight controller is back
                self.lose(fault.text());
                return Err("Connection lost. Check the values after reconnecting".into());
            }
        };
        let kept = match &written {
            Ok(()) => Some(begun.ended(&after)),
            // nothing of it is there: what was saved before still counts
            Err(_) => begun.met(&after).or(last.filter(|k| k.saved)),
        };
        let said = written.map_err(|why| stopped(&why, from, to, &after));
        if let Some(craft) = &mut lock(&self.seen).craft {
            craft.values = after;
        }
        self.keep(craft, kept)?;
        said.map(|()| "Written and verified".into())
    }

    fn keep(&self, craft: &Craft, kept: Option<Kept>) -> Result<(), String> {
        let stored = match &kept {
            Some(kept) => kept.store(&self.folder, &craft.identity),
            None => Kept::forget(&self.folder, &craft.identity),
        };
        lock(&self.seen).kept = kept;
        stored.map_err(|e| format!("Change log not saved: {e}"))
    }

    fn mark_saved(&mut self, craft: &Craft, seen: &Values) -> Result<(), String> {
        let Some(kept) = lock(&self.seen).kept.clone() else {
            return Ok(());
        };
        let now = kept.now.with(seen);
        let stored = self.keep(craft, Kept { now, ..kept }.after_save());
        stored.map_err(|e| format!("Saved to flight controller. {e}"))
    }
}

#[cfg(test)]
impl Plan {
    pub fn made(file: &str, about: About, items: Vec<Item>) -> Self {
        Plan {
            file: file.into(),
            about,
            items,
            now: String::new(),
            to: String::new(),
        }
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
