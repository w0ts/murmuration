//! When Home may delete the oldest recordings by itself: only while nobody presses anything, and never while something records,
//! plays, is shared or is made into a video, a receiver has the radio, or a DJI aircraft is on or not known. Silent.

use std::path::Path;

use home_pages::clearing::{self, Why};
use home_pages::clips;
use home_pages::home::Place;
use home_pages::previews::{self, Quiet};
use home_pages::recorder::card_free;
use home_pages::slot::Is;
use home_ui::tg::{self, Room};

use crate::receiver::wall;
use crate::App;

const GOGGLES: bool = cfg!(target_os = "android");
/// After the start and after it was switched on: time to switch it off again
const SETTLE_MS: i64 = if GOGGLES { 60_000 } else { 2_000 };
const LOOK_MS: i64 = if GOGGLES { 10_000 } else { 1_000 };
/// Between two that go
const NEXT_MS: i64 = 1_000;
/// After something that will not be better soon
const LATER_MS: i64 = 600_000;
const CALM_MS: i64 = if GOGGLES { 10_000 } else { 1_000 };
/// Deleting a file of many gigabytes
const DELETE_MS: u32 = 20_000;

impl App {
    /// The simulator's card is a folder: a file says how full it is, and each recording that is gone gives a tenth.
    /// With a file `no-gain` none does
    pub(crate) fn card_room(&self) -> Option<Room> {
        if !GOGGLES {
            let text = std::fs::read_to_string(self.places.root.join("room")).ok()?;
            let (left, all) = text.trim().split_once(' ')?;
            let (left, all): (f64, f64) = (left.parse().ok()?, all.parse().ok()?);
            let gives = !self.places.root.join("no-gain").exists();
            let gone = if gives { f64::from(self.recordings.favourites.deleted().0) } else { 0.0 };
            return Some(Room { left: left + gone * all / 10.0, used: 0.0, all });
        }
        card_free(&self.places.card)?;
        tg::room(self.places.card.parent().unwrap_or(Path::new("/")))
    }

    fn may_clear(&mut self) -> bool {
        // these pages are about one of the recordings, by its place in the list
        let on_one = matches!(self.place, Place::Clips | Place::Clip | Place::ClipDelete | Place::Play | Place::PlayAsk);
        if on_one || self.now - self.key_at < CALM_MS {
            return false;
        }
        // Web page shows all of them to others
        let shares = self.core.now.is_gone() || self.core.find("airdrop").is_some_and(|s| s.is_on());
        let Quiet { receiver, aircraft, playing, sharing, .. } = self.quiet();
        !(shares || receiver || aircraft || playing || sharing || self.bar.recorder.somebody_records())
    }

    pub(crate) fn set_clears(&mut self, on: bool) {
        if let Err(why) = self.recordings.favourites.set_clears(on) {
            self.say(why);
        }
        (self.recordings.clear_at, self.recordings.not_cleared) = (self.now + SETTLE_MS, None);
        self.dirty = true;
    }

    /// Each round. One recording at a time, and each time everything is asked again
    pub(crate) fn clearing_tick(&mut self) {
        if self.recordings.clear_at == 0 {
            self.recordings.clear_at = self.now + SETTLE_MS;
        }
        // no room came from it: the next one would go for nothing, too
        let stopped = self.recordings.not_cleared == Some(Why::NoGain);
        if stopped || !self.recordings.favourites.clears() || self.now < self.recordings.clear_at {
            return;
        }
        self.recordings.clear_at = self.now + LOOK_MS;
        // not when a computer has the card, and not when nobody can tell
        if !self.may_clear() || self.slot_now().is != Is::Ready || self.recordings.slot.cannot_write().is_some() {
            return;
        }
        let Some(room) = self.card_room() else { return };
        let done = self.clear_one(&room);
        match done {
            Ok(true) => self.recordings.clear_at = self.now + NEXT_MS,
            // off for the next Home as well
            Err(Why::NoGain) => {
                if let Err(why) = self.recordings.favourites.set_clears(false) {
                    tg::log('W', &format!("deleting the oldest is not switched off for good: {why}"));
                }
            }
            Err(Why::Card | Why::List) => self.recordings.clear_at = self.now + LATER_MS,
            _ => {}
        }
        let why = done.err();
        if why != self.recordings.not_cleared {
            if let Some(why) = why {
                tg::log('W', &format!("the oldest recordings are not deleted: {why:?}"));
            }
            (self.recordings.not_cleared, self.dirty) = (why, true);
        }
    }

    /// Whether one went
    fn clear_one(&mut self, before: &Room) -> Result<bool, Why> {
        let (card, now) = (self.places.card.clone(), wall());
        if self.recordings.favourites.begun().is_empty() {
            if !clearing::is_nearly_full(before.left, before.all) {
                return Ok(false);
            }
            let all = clips::all(&card);
            // no reason to wait: Home knows it all the same, until it ends
            if let Err(e) = self.recordings.by.all_there(&all) {
                tg::log('W', &format!("the order of the recordings is not noted: {e}"));
            }
            let clip = clearing::oldest(&all, &self.recordings.favourites, &self.recordings.by, now)?;
            clearing::begin(&card, clip, &mut self.recordings.favourites)?;
            tg::log('I', "the card is nearly full: the oldest recording is deleted");
            if let Err(e) = previews::forget(&self.places.previews(), clip) {
                tg::log('W', &format!("its small picture stays: {e}"));
            }
        }
        self.takes(DELETE_MS);
        let went = clearing::finish(&card, &mut self.recordings.favourites, now);
        self.takes(0);
        self.look_at_card();
        self.dirty = true;
        if went? && self.card_room().is_none_or(|after| after.left <= before.left) {
            return Err(Why::NoGain);
        }
        went
    }
}
