//! Settings, General: what Back does over a picture. It has no page of its own.

use home_ui::Key;

use crate::back;
use crate::fleet::Fleet;
use crate::home::{Home, Wish};
use crate::rows::Row;

/// Among the rows of General (general.rs)
pub const HOLD: i32 = 7;

/// The next one, or with Left the one before. Around the ends
fn other_hold(now: u8, key: Key) -> u8 {
    let (all, i) = (back::TAKES, back::TAKES.iter().position(|s| *s == now).unwrap_or(1));
    all[(i + if key == Key::Left { all.len() - 1 } else { 1 }) % all.len()]
}

pub fn row<'a>(h: &Home) -> Row<'a> {
    Row::new(HOLD, "Hold Back: stop receiver").value(format!("{} s", h.fleet.hold)).turns(true)
}

pub fn press(h: &Home, key: Key) -> Vec<Wish> {
    vec![Wish::Keep(Box::new(Fleet { hold: other_hold(h.fleet.hold, key), ..h.fleet.clone() }))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_changes_with_left_and_right() {
        let h = Home::default();
        let seen = row(&h);
        assert_eq!((seen.label.as_deref(), &*seen.value, seen.turns), (Some("Hold Back: stop receiver"), &*format!("{} s", h.fleet.hold), true));
        let [Wish::Keep(longer)] = &press(&h, Key::Right)[..] else { panic!() };
        assert_ne!(longer.hold, h.fleet.hold);
        let h = Home { fleet: (**longer).clone(), ..h };
        assert_eq!(press(&h, Key::Left), [Wish::Keep(Box::default())]);
    }
}
