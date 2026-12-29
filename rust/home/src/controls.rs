//! Settings, General, Controls: what the joystick and Back do, in the menus and over a picture.

use std::borrow::Cow;

use home_ui::Key;

use crate::back;
use crate::field::Field;
use crate::fleet::Fleet;
use crate::home::{Home, Wish};
use crate::parts::said;
use crate::rows::{Page, Row};
use crate::settings::turn;
use crate::status::own;
use crate::up_down;

const SWAP: i32 = 1;
const HOLD: i32 = 2;

/// Whether this setting of Home's has its row here
pub fn has(key: &str) -> bool {
    key == up_down::KEY
}

/// The values under a name that fits the row's
fn value_of(f: &Field) -> Cow<'_, str> {
    let name = match &*f.value {
        "Normal" => "Off",
        "Swapped in menus" => "Menus",
        "Swapped over the picture" => "Video",
        "Swapped everywhere" => "Menus and video",
        _ => return said(f),
    };
    name.into()
}

/// The next one, or with Left the one before. Around the ends
fn other_hold(now: u8, key: Key) -> u8 {
    let (all, i) = (back::TAKES, back::TAKES.iter().position(|s| *s == now).unwrap_or(1));
    all[(i + if key == Key::Left { all.len() - 1 } else { 1 }) % all.len()]
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Controls", "");
    page.rows.extend(own(h, up_down::KEY).map(|(_, f)| Row::new(SWAP, "Swap joystick Up/Down").value(value_of(f)).of(f)));
    page.rows.push(Row::new(HOLD, "Hold Back: stop receiver").value(format!("{} s", h.fleet.hold)).turns(true));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        SWAP => own(h, up_down::KEY).map_or(vec![], |(at, f)| turn(at, f, key)),
        HOLD => vec![Wish::Keep(Box::new(Fleet { hold: other_hold(h.fleet.hold, key), ..h.fleet.clone() }))],
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::choice;
    use crate::parts::tests::{part, parts};

    #[test]
    fn both_change_with_left_and_right() {
        let swap = choice(up_down::KEY, "Normal", &["Normal", "Swapped in menus", "Swapped everywhere"]);
        let h = Home { parts: parts(vec![part("home", vec![swap])]), ..Home::default() };
        let seen: Vec<_> = page(&h).rows.iter().map(|r| (r.label.clone().unwrap().into_owned(), r.value.to_string(), r.turns)).collect();
        assert_eq!(seen, [("Swap joystick Up/Down".into(), "Off".into(), true), ("Hold Back: stop receiver".into(), format!("{} s", h.fleet.hold), true)]);
        let set = |v: &str| vec![Wish::Set(0, vec![(up_down::KEY.into(), v.into())])];
        assert_eq!((press(&h, SWAP, Key::Right), press(&h, SWAP, Key::Left)), (set("Swapped in menus"), set("Swapped everywhere")));
        let [Wish::Keep(longer)] = &press(&h, HOLD, Key::Right)[..] else { panic!() };
        assert_ne!(longer.hold, h.fleet.hold);
        let h = Home { fleet: (**longer).clone(), ..h };
        assert_eq!(press(&h, HOLD, Key::Left), [Wish::Keep(Box::default())]);
        // without Home's settings one is left
        assert_eq!(page(&Home::default()).rows.len(), 1);
    }
}
