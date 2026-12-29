//! Back held stops the receiver (back.rs): from Home at once, from its picture or a panel over it with a question when its aircraft may be in the air.

use home_pages::back::Step;
use home_pages::home::Place;
use home_ui::{tg, Key};

use crate::App;

impl App {
    pub(crate) fn hold_takes(&self) -> i64 {
        i64::from(self.fleet.hold) * 1000
    }

    fn may_stop(&mut self) -> bool {
        let here = matches!(self.place, Place::Home | Place::Live | Place::Bar | Place::Hold) && !self.search.is_open();
        here && self.receive.receives() && self.act(|r, _, t, _| r.in_flight(t)) == Some(false)
    }

    /// Every round while Home is on the screen, and while a picture of ours hides it
    pub(crate) fn hold_tick(&mut self) {
        if !self.receive.receives() && !self.backs.hold.is_down() {
            return;
        }
        let down = self.back.is_down(self.now) == Some(true) || self.remote.down() == Some(Key::Back);
        let (may, takes) = (down && self.may_stop(), self.hold_takes());
        let mut hold = self.backs.hold;
        if let Some(gap) = hold.blind(self.now).filter(|_| down) {
            tg::log('W', &format!("Back held: not looked at for {gap} ms, so it does not count"));
        }
        if let Some((ms, seen)) = hold.too_short(self.now).filter(|_| !down) {
            tg::log('I', &format!("Back held for {ms} ms, {seen} of them seen, of {takes}: nothing is stopped"));
        }
        let step = hold.look(self.now, down, may, takes);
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
        let at_once = self.place == Place::Home || self.act(|r, _, t, _| r.is_safe_to_stop(t)) == Some(true);
        tg::log('I', &format!("Back held: {}", if at_once { "the receiver is stopped" } else { "it may be in the air, so it asks" }));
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
