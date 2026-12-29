//! Home's setting "Up and Down": the User's joystick may be the other way round.

use home_ui::Key;

pub const KEY: &str = "up_down";

/// Where a key was pressed
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Menus,
    OverPicture,
}

/// What it means there. `setting`: empty when there is none
pub fn meant(setting: &str, place: Where, key: Key) -> Key {
    let swapped = match setting {
        "Swapped in menus" => place == Where::Menus,
        "Swapped over the picture" => place == Where::OverPicture,
        "Swapped everywhere" => true,
        _ => false,
    };
    match key {
        Key::Up if swapped => Key::Down,
        Key::Down if swapped => Key::Up,
        key => key,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_up_and_down_and_only_there() {
        let all = [
            ("", false, false),
            ("As drawn", false, false),
            ("swapped everywhere", false, false),
            ("Swapped in menus", true, false),
            ("Swapped over the picture", false, true),
            ("Swapped everywhere", true, true),
        ];
        for (setting, menus, picture) in all {
            for (place, swapped) in [(Where::Menus, menus), (Where::OverPicture, picture)] {
                let (up, down) = if swapped { (Key::Down, Key::Up) } else { (Key::Up, Key::Down) };
                assert_eq!((meant(setting, place, Key::Up), meant(setting, place, Key::Down)), (up, down), "{setting}");
                assert_eq!(meant(setting, place, Key::Left), Key::Left);
            }
        }
    }
}
