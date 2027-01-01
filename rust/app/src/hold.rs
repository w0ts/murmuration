//! Back held stops the receiver (back.rs): from Home at once, from its picture or a panel over it with a question when its aircraft is armed.

use home_pages::back::Step;
use home_pages::channels::Source;
use home_pages::home::Place;
use home_ui::button::Press;
use home_ui::{tg, Key};

use crate::App;

/// Behind the receivers' pictures: Raven's has -16, and those that decode it come before all of these
const HURRIES: i32 = -10;
/// The question has it for so long, from the last key on: it may wait for hours
const ASKS_MS: i64 = 5000;

impl App {
    pub(crate) fn hold_takes(&self) -> i64 {
        i64::from(self.fleet.hold) * 1000
    }

    fn stops_here(&self) -> bool {
        matches!(self.place, Place::Home | Place::Live | Place::Bar | Place::Hold) && !self.search.is_open()
    }

    fn may_stop(&mut self) -> bool {
        self.stops_here() && self.receive.receives() && (self.flies() == Some(false) || self.receive.page_asks)
    }

    /// Something is armed. `None`: nobody knows
    fn flies(&mut self) -> Option<bool> {
        self.act(|r, _, t, _| r.in_flight(t))
    }

    /// What Back held stops now
    fn stoppable(&self) -> Option<(Source, String)> {
        self.receive.receives().then(|| (self.receive.running.source, self.engine.clone()))
    }

    /// Every round while Home is on the screen, and while a picture of ours hides it
    pub(crate) fn hold_tick(&mut self) {
        self.backs.looked = true;
        self.hold_look();
        self.backs.of = self.stoppable();
        self.backs.was_here = self.backs.of.is_some() && self.stops_here();
        let asks = self.place == Place::Stop && self.now - self.receive.stop_asked_at < ASKS_MS;
        self.hurry(self.backs.hold.counts() || asks);
    }

    /// At the end of every round. In one that was DJI's panel's or another program's nobody has looked: what Back did there was for them, and is
    /// not kept for a receiver that starts later
    pub(crate) fn hold_rest(&mut self) {
        if std::mem::take(&mut self.backs.looked) {
            return;
        }
        let press = self.back.look(self.now).fresh(self.now);
        let takes = self.hold_takes();
        self.backs.hold.look(self.now, press, false, takes);
        (self.backs.of, self.backs.was_here) = (None, false);
        self.hurry(false);
    }

    /// Raven leaves Home a look a second: before all that is less than the picture while a hold counts, and when the question comes
    fn hurry(&mut self, hurries: bool) {
        if self.backs.hurries != hurries {
            self.backs.hurries = hurries;
            if let Err(why) = tg::nice(if hurries { HURRIES } else { 0 }) {
                tg::log('W', &format!("Back held: no more of the processor: {why}"));
            }
        }
    }

    fn hold_look(&mut self) {
        let (of, awaited) = (self.stoppable(), self.backs.hold.is_awaited());
        // also when none runs: a press is for what was there then
        let mut press = self.back.look(self.now).fresh(self.now);
        if press.down != Some(true) && self.remote.down() == Some(Key::Back) {
            press = Press::from(true);
        }
        let down = press.down == Some(true);
        // who is logged in is asked, and not refused, also with a drone armed
        self.receive.page_asks |= (of.is_some() || awaited) && self.remote.down() == Some(Key::Back) && self.is_of_the_known();
        // pressed since the last look, on a page that is gone now: that press was for it. And before this receiver ran: for something else
        let is_of_here = of == self.backs.of && (press.since.is_none() && press.ended.is_none() || self.backs.was_here);
        let may = is_of_here && (down || press.ended.is_some()) && self.may_stop();
        let takes = self.hold_takes();
        let mut hold = self.backs.hold;
        if let Some(gap) = hold.blind(self.now, press).filter(|_| down) {
            tg::log('W', &format!("Back held: not looked at for {gap} ms, so it does not count"));
        }
        let too_short = hold.too_short(self.now, press).filter(|_| !down);
        let step = hold.look(self.now, press, may, takes);
        if let Some((ms, seen)) = too_short.filter(|_| step != Step::Stops) {
            tg::log('I', &format!("Back held for {ms} ms, {seen} of them count, of {takes}: nothing is stopped"));
        }
        self.backs.hold = hold;
        match step {
            Step::Nothing | Step::LetGo => {}
            Step::Fills => {
                if matches!(self.place, Place::Live | Place::Bar) {
                    self.go(Place::Hold, 0);
                }
                self.dirty = true;
            }
            Step::Stops => self.held_long_enough(),
        }
        // let go, or it does not count any more
        if !self.backs.hold.counts() {
            if self.place == Place::Hold {
                self.go(Place::Live, 0);
            }
            self.dirty |= step == Step::LetGo;
        }
    }

    fn held_long_enough(&mut self) {
        let is_calm = !self.receive.page_asks || self.flies() == Some(false);
        let at_once = is_calm && (self.place == Place::Home || self.act(|r, _, t, _| r.is_armed(t)) == Some(false));
        tg::log('I', &format!("Back held: {}", if at_once { "the receiver is stopped" } else { "it asks" }));
        self.receive.stop_asked_at = self.now;
        self.go(if at_once { Place::Home } else { Place::Stop }, 0);
        if at_once {
            self.stop();
        }
    }

    /// Home is hidden. `asked`: a press of Back has just come from core.display. Whether Home opens now: only when Back is let go
    pub(crate) fn back_opens(&mut self, asked: bool) -> bool {
        self.backs.asks += u32::from(asked);
        // whether that press has come or not: a receiver that waits, for DJI's camera view for one, keeps Back to itself
        self.hold_tick();
        if self.place != Place::Live {
            self.backs.asks = 0;
            return false;
        }
        if self.backs.hold.counts() {
            self.next.screen = 0; // the bar comes in time, even right after Home has closed
            return false;
        }
        // two presses on their way: there and back
        std::mem::take(&mut self.backs.asks) % 2 == 1
    }
}
