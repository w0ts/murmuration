//! Who gets the card when a computer comes at the cable, see `home_pages::cable_card`.

use home_pages::cable_card::{self, Shown, To};
use home_pages::previews::Quiet;
use home_pages::slot::Is;

use crate::power::ask_tgd;
use crate::App;

/// tgd waits so long for the card's owner
const LENDS_MS: u32 = 12_000;

impl App {
    pub(crate) fn cable_card(&self) -> Shown {
        let can_give = self.slot.has_computer() && self.recordings.slot.is == Is::Ready;
        Shown { lends: self.recordings.lends, can_give, away: self.recordings.slot.is == Is::AtTheComputer }
    }

    /// The card's owner takes it away from everybody here
    fn card_is_used(&mut self) -> Option<&'static str> {
        let Quiet { receiver, aircraft, playing, .. } = self.quiet();
        match () {
            () if self.bar.recorder.somebody_records() => Some("Stop recording first"),
            () if receiver => Some("Stop the receiver first"),
            () if aircraft => Some("Not available: DJI drone on"),
            () if playing => Some("Stop playback or export first"),
            () => None,
        }
    }

    pub(crate) fn card_over_usb(&mut self, to: To) {
        if let Some(why) = self.card_is_used().filter(|_| to == To::Once) {
            return self.say(why);
        }
        self.takes(if to == To::Once { LENDS_MS } else { 0 });
        let asked = ask_tgd(&["usb", "card", to.word()], "Not changed");
        self.takes(0);
        self.recordings.lends = cable_card::lends();
        match (asked, to) {
            (Err(why), _) => self.say(why),
            (Ok(()), To::Once) => self.say("SD card in use by computer. Eject or unplug"),
            // it is not taken away from the computer
            (Ok(()), To::Goggles) if self.recordings.slot.is == Is::AtTheComputer => self.say("Eject SD card on computer first"),
            (Ok(()), To::Goggles | To::Computer) => {}
        }
        self.look_at_card();
        self.dirty = true;
    }
}
