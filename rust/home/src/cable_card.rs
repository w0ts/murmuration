//! Who gets the card when a computer comes at the cable: rows of Recordings in Settings. tgd does it (`tgd usb card`).

use home_ui::contract::{FILE_USB_CARD, PATH_STATE};
use home_ui::tg;

use crate::home::Wish;
use crate::rows::Row;
use crate::slot;

pub const WHO: i32 = 10;
pub const GIVE: i32 = 11;
const COMPUTER: &str = "computer";

/// The words of `tgd usb card`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    Goggles,
    Computer,
    /// Until it is ejected there or the cable goes
    Once,
}

impl To {
    pub fn word(self) -> &'static str {
        match self {
            To::Goggles => "goggles",
            To::Computer => COMPUTER,
            To::Once => "once",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub lends: bool,
    /// A computer is there, and the goggles have the card
    pub can_give: bool,
    /// The computer has it now
    pub away: bool,
}

/// As tgd reads it: without a choice the card stays in the goggles
pub fn lends() -> bool {
    std::fs::read(tg::path(&format!("{PATH_STATE}/{FILE_USB_CARD}"))).is_ok_and(|b| b.starts_with(COMPUTER.as_bytes()))
}

/// Both rows are always there: one that went away would put the next one, "Auto-delete oldest", below a second press
pub fn rows<'a>(s: &Shown) -> Vec<Row<'a>> {
    let help = match () {
        () if s.away => slot::EJECT,
        () if s.lends => "Drive on the computer, not usable in goggles",
        () => "Recording and playback with the cable in",
    };
    let who = Row::new(WHO, "SD card on USB plugged").help(help).value(if s.lends { "Hand to computer" } else { "Keep on Goggles" }).turns(true);
    let give = Row::new(GIVE, "Hand SD card to computer now").help("Drive on the computer until ejected or unplugged");
    vec![who, if s.can_give { give } else { give.value("–") }]
}

pub fn press(s: &Shown, id: i32) -> Vec<Wish> {
    match id {
        WHO => vec![Wish::CardOverUsb(if s.lends { To::Goggles } else { To::Computer })],
        GIVE if s.can_give => vec![Wish::CardOverUsb(To::Once)],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_only_given_when_it_can_be() {
        let ids = |s: &Shown| rows(s).iter().map(|r| r.id).collect::<Vec<_>>();
        let mut s = Shown::default();
        assert_eq!((ids(&s), press(&s, GIVE)), (vec![WHO, GIVE], vec![]), "the rows below stay where they are");
        assert_eq!(press(&s, WHO), [Wish::CardOverUsb(To::Computer)]);
        s.away = true;
        assert_eq!(rows(&s)[0].help, "Eject on computer");
        s.away = false;
        s.can_give = true;
        assert_eq!((ids(&s), press(&s, GIVE)), (vec![WHO, GIVE], vec![Wish::CardOverUsb(To::Once)]));
        s.lends = true;
        assert_eq!(press(&s, WHO), [Wish::CardOverUsb(To::Goggles)]);
    }

    #[test]
    fn name_and_choice_say_what_happens() {
        let said = |lends| rows(&Shown { lends, ..Shown::default() }).swap_remove(0);
        for (lends, value, help) in
            [(false, "Keep on Goggles", "Recording and playback with the cable in"), (true, "Hand to computer", "Drive on the computer, not usable in goggles")]
        {
            let row = said(lends);
            assert_eq!((row.label.as_deref(), &*row.value, &*row.help), (Some("SD card on USB plugged"), value, help));
        }
        // what is stored, and what tgd is told, keep their words
        assert_eq!([To::Goggles, To::Computer, To::Once].map(To::word), ["goggles", "computer", "once"]);
    }
}
