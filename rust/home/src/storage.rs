//! What is wrong with the room for recordings, or for the goggles' own files: a sign beside the battery, and the words on the first
//! page's last tile. Two places: the card, and the goggles' own storage, which only holds settings, notes and small pictures.

use std::path::Path;

use home_ui::tg;

use crate::home::{Place, Wish};
use crate::kit::{BAD, WARN};
use crate::readings::size;
use crate::slot::{self, Is};

/// Of the goggles' own: requests, notes and reports are a few KB; the other programs write, too
pub const OWN_BYTES: f64 = 4e6;
/// Home has given up its small pictures by then
pub const OWN_HELP: &str = "Goggles storage full: some data not saved. Power the goggles off and on";
/// Of the card. Less is gone within a minute or two
pub const FULL_BYTES: i64 = 100_000_000;
/// About ten minutes
const LOW_BYTES: i64 = 3_000_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    /// Bytes free; `None`: no card
    pub card: Option<i64>,
    pub own_full: bool,
}

pub fn own_is_full(root: &Path) -> bool {
    tg::room(root).is_some_and(|room| room.left < OWN_BYTES)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub of: &'static str,
    /// Of the sign
    pub word: String,
    /// On the tile
    pub said: String,
    pub color: u32,
    /// Of the goggles' own storage
    own: bool,
}

impl Trouble {
    /// Where something can be done about it: the recordings, to delete some. That frees nothing in the goggles' own storage
    pub fn wish(&self) -> Wish {
        if self.own {
            Wish::Settings
        } else {
            Wish::Go(Place::Clips, 0)
        }
    }
}

/// The worst of them
pub fn trouble(slot: &slot::State, room: &Room) -> Option<Trouble> {
    let of_card = |word: &str, said: String, color| Some(Trouble { of: "SD card", word: word.into(), said, color, own: false });
    if room.own_full {
        return Some(Trouble { of: "Goggles' storage", word: "Full".into(), said: "Goggles' storage full".into(), color: BAD, own: true });
    }
    if let Some(said) = slot.cannot_write() {
        return of_card(if slot.writes == slot::Writes::Protected { "Write-protected" } else { "Write error" }, said.into(), BAD);
    }
    if slot.other_format().is_some() {
        return of_card("exFAT needed, no recording", "SD card: exFAT needed, no recording".into(), WARN);
    }
    match room.card.filter(|_| slot.is == Is::Ready)? {
        ..FULL_BYTES => of_card("Full", "SD card full".into(), BAD),
        left @ ..LOW_BYTES => of_card(&format!("{} left", size(left as f64)), format!("Only {} free", size(left as f64)), WARN),
        _ => None,
    }
}

/// The tile's last line when nothing is wrong: the room, or how the card comes back
pub fn below(slot: &slot::State, room: &Room) -> Option<String> {
    match slot.is {
        Is::Ready => room.card.map(|left| format!("{} free", size(left as f64))),
        Is::AtTheComputer => Some(slot::EJECT.into()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slot::{State, Writes};

    #[test]
    fn the_worst_is_told() {
        let mut slot = State::default();
        slot.is = Is::Ready;
        let said = |slot: &State, card: Option<i64>, own_full| trouble(slot, &Room { card, own_full }).map(|t| (t.said.clone(), t.color, t.wish()));
        let clips = Wish::Go(Place::Clips, 0);
        assert_eq!(said(&slot, Some(LOW_BYTES), false), None);
        assert_eq!(said(&slot, Some(LOW_BYTES - 1), false), Some(("Only 2.8 GB free".into(), WARN, clips.clone())));
        assert_eq!(said(&slot, Some(FULL_BYTES - 1), false), Some(("SD card full".into(), BAD, clips.clone())));
        // deleting recordings does not help there
        assert_eq!(said(&slot, Some(0), true), Some(("Goggles' storage full".into(), BAD, Wish::Settings)));
        assert_eq!(said(&State::shut("FAT32"), None, false), Some(("SD card: exFAT needed, no recording".into(), WARN, clips.clone())));
        assert_eq!(said(&State::shut(""), None, false), None, "nobody knows what is wrong with it");
        slot.writes = Writes::Protected;
        assert_eq!(said(&slot, Some(0), false), Some(("SD card write-protected".into(), BAD, clips)));
        assert_eq!((said(&State::default(), None, false), said(&State::default(), Some(0), false)), (None, None));
    }
}
