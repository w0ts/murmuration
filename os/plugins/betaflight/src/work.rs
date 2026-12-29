//! Talks to the flight controller, apart from the plugin's own functions: those may not wait.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tg_air::Question;

use crate::change::Change;
use crate::craft::Craft;
use crate::find::{find, Found};
use crate::keep::{Begun, Kept};
use crate::line::{Fault, Line};
use crate::state::{is_left, stopped};
use crate::values::Values;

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
    Save,
    Calibrate,
    Restart,
    UpdateMode,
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
}

pub struct Work {
    seen: Arc<Mutex<Seen>>,
    orders: Option<Sender<Order>>,
    thread: Option<JoinHandle<()>>,
}

fn lock(seen: &Mutex<Seen>) -> MutexGuard<'_, Seen> {
    seen.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Work {
    /// `folder`: for the old values.
    pub fn start(root: PathBuf, folder: PathBuf) -> std::io::Result<Self> {
        let seen = Arc::new(Mutex::new(Seen::default()));
        let (orders, inbox) = channel();
        let hand = Hand {
            root,
            folder,
            seen: seen.clone(),
            line: None,
            silent: 0,
        };
        let thread = thread::Builder::new()
            .name("line".into())
            .spawn(move || hand.run(&inbox))?;
        Ok(Work {
            seen,
            orders: Some(orders),
            thread: Some(thread),
        })
    }

    pub fn seen(&self) -> Seen {
        lock(&self.seen).clone()
    }

    pub fn order(&self, order: Order) -> bool {
        self.orders.as_ref().is_some_and(|o| o.send(order).is_ok())
    }

    /// Waits for what is being written.
    pub fn stop(mut self) {
        self.orders = None;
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
}

impl Hand {
    fn run(mut self, inbox: &Receiver<Order>) {
        loop {
            self.look();
            match inbox.recv_timeout(LOOK) {
                Ok(order) => self.follow(&order),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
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
                lock(&self.seen).craft = Some(craft);
            }
            Err(Fault::Silent) if self.silent < SILENT => self.silent += 1,
            Err(fault) => self.lose(fault.text()),
        }
    }

    fn lose(&mut self, why: &str) {
        self.line = None;
        self.silent = 0;
        let mut seen = lock(&self.seen);
        (seen.craft, seen.kept) = (None, None);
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
        let craft = Craft::read(&mut line).map_err(|fault| fault.text())?;
        let kept = self.kept(&craft);
        self.line = Some(line);
        let mut seen = lock(&self.seen);
        seen.session += 1;
        seen.missing.clear();
        (seen.craft, seen.kept) = (Some(craft), kept);
        Ok(())
    }

    fn kept(&self, craft: &Craft) -> Option<Kept> {
        let kept = Kept::load(&self.folder, &craft.identity)?.met(&craft.values);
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
            let seen = lock(&self.seen);
            (seen.craft.clone(), seen.session)
        };
        let said = match craft {
            Some(craft) if session == order.session => self.change(&craft, order),
            _ => Err("Flight controller disconnected. Nothing changed".into()),
        };
        let mut seen = lock(&self.seen);
        seen.said = Some(said);
        seen.done += 1;
    }

    fn change(&mut self, craft: &Craft, order: &Order) -> Result<String, String> {
        if let Some(why) = craft.only_shown() {
            return Err(why.into());
        }
        let line = self.line.as_mut().ok_or(Fault::Gone.text())?;
        let mut change = Change {
            line,
            root: &self.root,
            answered: order.answered,
            touched: false,
        };
        if matches!(order.task, Task::Save | Task::Calibrate) {
            // both keep everything for good
            is_left(
                lock(&self.seen).kept.as_ref(),
                order.task == Task::Calibrate,
            )?;
        }
        match &order.task {
            Task::Write(edit) => self.write(craft, order.answered, edit),
            Task::Save => {
                change.save()?;
                self.mark_saved(craft)?;
                Ok("Saved to flight controller".into())
            }
            Task::Calibrate => {
                change.calibrate()?;
                Ok("Accelerometer calibrated and saved".into())
            }
            Task::Restart => {
                change.restart()?;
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
            Err(_) => begun.met(&after),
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

    fn mark_saved(&mut self, craft: &Craft) -> Result<(), String> {
        let Some(kept) = lock(&self.seen).kept.clone() else {
            return Ok(());
        };
        let stored = self.keep(craft, kept.after_save());
        stored.map_err(|e| format!("Saved to flight controller. {e}"))
    }
}

#[cfg(test)]
#[path = "work_tests.rs"]
mod tests;
