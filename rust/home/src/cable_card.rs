//! Who gets the card when a computer comes at the cable: rows of Recordings in Settings. tgd does it (`tgd usb card`).

use home_ui::contract::{FILE_USB_CARD, PATH_STATE};
use home_ui::tg;

use crate::home::Wish;
use crate::rows::Row;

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
}

/// As tgd reads it: without a choice the card stays in the goggles
pub fn lends() -> bool {
    std::fs::read(tg::path(&format!("{PATH_STATE}/{FILE_USB_CARD}"))).is_ok_and(|b| b.starts_with(COMPUTER.as_bytes()))
}

/// Both rows are always there: one that went away would put the next one, "Auto-delete oldest", below a second press
pub fn rows<'a>(s: &Shown) -> Vec<Row<'a>> {
    let help = if s.lends { "Computer access while USB connected" } else { "Recording and sharing unaffected by USB" };
    let who = Row::new(WHO, "SD card over USB").help(help).value(if s.lends { "Computer" } else { "Goggles" }).turns(true);
    let give = Row::new(GIVE, "Give card to computer").help("Until ejected or unplugged");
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
        s.can_give = true;
        assert_eq!((ids(&s), press(&s, GIVE)), (vec![WHO, GIVE], vec![Wish::CardOverUsb(To::Once)]));
        s.lends = true;
        assert_eq!(press(&s, WHO), [Wish::CardOverUsb(To::Goggles)]);
    }
}
