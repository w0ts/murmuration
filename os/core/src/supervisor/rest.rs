//! A plugin that only waits to be pressed has no process: it said [`tg_plugin::Core::rest`]. It stays on, with the status and the
//! page it had, and its next press starts it.

use std::time::Instant;

use tg_plugin::wire::ToPlugin;
use tg_plugin::{Page, Status};

use super::{Entry, Phase, Supervisor};

/// Presses that wait for its start.
const WAITING: usize = 16;

#[derive(Default)]
pub(super) struct Rest {
    /// Its process ends, is gone, or starts for a press.
    rests: bool,
    waiting: Vec<String>,
    /// To the process that runs now.
    sent: u32,
}

impl Supervisor {
    /// It has nothing to do, and has heard of so many presses. One more is on its way otherwise, and it says it again after that.
    pub(super) fn rest(&mut self, i: usize, heard: u32) {
        let by = Instant::now() + self.time_to_end(i);
        let p = &mut self.plugins[i];
        // others need what these do
        let alone = p.info.gives.is_empty() && !p.info.before_network && !p.info.guards_network;
        if p.phase != Phase::On || p.rest.rests || !alone || p.rest.sent != heard {
            return;
        }
        if let Some(running) = p.running.as_mut().filter(|r| r.stop_by.is_none()) {
            running.stop_by = Some(by);
            running.send(&ToPlugin::Stop);
            p.rest.rests = true;
        }
    }

    /// To one that is on.
    pub(super) fn press_one(&mut self, i: usize, row: &str) -> bool {
        let p = &mut self.plugins[i];
        if !p.rest.rests {
            p.rest.sent += 1;
            p.send(&ToPlugin::Pressed(row.into()));
            return true;
        }
        if p.rest.waiting.len() >= WAITING {
            return false;
        }
        p.rest.waiting.push(row.into());
        if p.running.is_none() {
            self.wake(i);
        }
        self.plugins[i].phase == Phase::On
    }

    /// Its process is gone. True: it was only to rest.
    pub(super) fn rested(&mut self, i: usize) -> bool {
        let p = &mut self.plugins[i];
        if !p.rest.rests || p.phase != Phase::On {
            p.rest = Rest::default();
            return false;
        }
        if !p.rest.waiting.is_empty() {
            self.wake(i);
        }
        true
    }

    /// For the user it is on all the time: too little memory for a new service does not end it.
    fn wake(&mut self, i: usize) {
        self.launch_now(i);
        let p = &mut self.plugins[i];
        if p.phase == Phase::Starting {
            p.phase = Phase::On;
        } else {
            p.rest = Rest::default();
            p.page = Page::default();
            p.status = Status::default();
        }
    }
}

impl Entry {
    /// Its process has started for a press.
    pub(super) fn is_awake(&mut self) {
        let rest = std::mem::take(&mut self.rest);
        for row in rest.waiting {
            self.rest.sent += 1;
            self.send(&ToPlugin::Pressed(row));
        }
    }
}
