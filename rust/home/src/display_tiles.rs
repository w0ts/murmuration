//! The goggles' own tiles, the same in every Up panel of ours: brightness, enhanced display and defog. Not of a receiver: they count for whatever is
//! on the screen. What they are set to, and how it is changed: dji_set.rs.

use crate::dji_set::{DjiSet, KINDS, NOT_THERE};
use crate::home::Wish;
use crate::kit::{DIM, WARN};
use crate::panel::Tile;

/// The number of the first tile, above all of the recorder's
const FIRST: i32 = 11;
const OFF: &str = "Off";

/// All three, always at the same place. One that DJI does not say now has no value
pub fn tiles(set: &DjiSet) -> Vec<Tile> {
    let of = |kind: usize| {
        let tile = Tile { id: FIRST + kind as i32, label: KINDS[kind].label.into(), ..Tile::default() };
        let Some(c) = set.find(kind) else { return Tile { value: NOT_THERE.into(), locked: true, ..tile } };
        let (value, waits) = set.shown(c);
        let color = if waits { Some(WARN) } else { (value == OFF).then_some(DIM) };
        Tile { value, color, part: set.part(c), steps: true, ..tile }
    };
    (0..KINDS.len()).map(of).collect()
}

fn kind(t: &Tile) -> Option<usize> {
    usize::try_from(t.id - FIRST).ok().filter(|kind| *kind < KINDS.len())
}

/// Up and Down on one of them. `None`: it is another panel's tile, or not there now
pub fn step(t: &Tile, up: bool) -> Option<Wish> {
    kind(t).filter(|_| t.steps).map(|kind| Wish::Display(kind, up))
}

/// OK: the other one of two. An amount has no other one
pub fn ok(t: &Tile) -> Option<Wish> {
    step(t, true).filter(|_| t.part.is_none())
}

/// An amount goes on while it is held
pub fn goes_on(t: &Tile) -> bool {
    kind(t).is_some() && t.part.is_some()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing::Folder;

    /// As DJI's part says them
    pub fn set(d: &Folder, values: &str) -> DjiSet {
        d.put("run/radio/dji_has", &format!("boot=b\nseq=0\n{values}"), 1);
        let mut set = DjiSet::new(&d.path(""), "b");
        set.look(true, 0);
        set
    }

    #[test]
    fn what_they_show() {
        let d = Folder::new("display-tiles");
        let mut s = set(&d, "brightness=4\nenhanced=1\ndefog=0\n");
        let of = |s: &DjiSet| tiles(s).into_iter().map(|t| (t.label, t.value, t.color, t.part, t.steps)).collect::<Vec<_>>();
        let tile = |label: &str, value: &str, color, part, steps| (label.to_owned(), value.to_owned(), color, part, steps);
        let all =
            [tile("Brightness", "5", None, Some(66), true), tile("Enhanced display", "On", None, None, true), tile("Defog", "Off", Some(DIM), None, true)];
        assert_eq!(of(&s), all);
        s.step(2, true, 0).unwrap();
        assert_eq!(of(&s)[2], tile("Defog", "On", Some(WARN), None, true));
        let none = tile("Enhanced display", "Not available", None, None, false);
        assert_eq!(of(&set(&d, "brightness=4\nenhanced=-1\ndefog=0\n"))[1], none);
        assert!(tiles(&DjiSet::default()).iter().all(|t| t.locked && t.value == "Not available" && step(t, true).is_none()));
    }

    #[test]
    fn what_a_button_does() {
        let t = tiles(&set(&Folder::new("display-tiles-keys"), "brightness=4\nenhanced=1\ndefog=0\n"));
        assert_eq!([&t[0], &t[1]].map(|t| step(t, false)), [Some(Wish::Display(0, false)), Some(Wish::Display(1, false))]);
        assert_eq!((ok(&t[0]), ok(&t[2])), (None, Some(Wish::Display(2, true))));
        assert_eq!(t.iter().map(goes_on).collect::<Vec<_>>(), [true, false, false]);
        assert_eq!(step(&Tile { id: 1, steps: true, ..Tile::default() }, true), None);
    }
}
