//! General: Display, Sound, Controls, Device, Logs and About, a row each. A setting that no page knows is here, too (places.rs).

use home_ui::Key;

use crate::home::{Home, Place, Wish};
use crate::logs::Level;
use crate::places;
use crate::rows::{Page, Row};

const ROWS: [(&str, &str); 6] =
    [("Display", ""), ("Sound", ""), ("Controls", "Joystick, Back"), ("Device", "Name, user name, password"), ("Logs", ""), ("About", "Licences")];

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("General", "");
    page.rows = (1..).zip(ROWS).map(|(id, (label, help))| Row::new(id, label).help(help).value("›")).collect();
    page.rows.extend(places::rows(h));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        1..=6 if key == Key::Left => vec![],
        1 => vec![Wish::Enter(Place::Group, 0)],
        2 => vec![Wish::Enter(Place::Group, 1)],
        3 => vec![Wish::Enter(Place::Controls, 0)],
        4 => vec![Wish::Enter(Place::System, 0)],
        5 => vec![Wish::OpenLog { part: String::new(), level: Level::default() }],
        6 => vec![Wish::Enter(Place::About, 0)],
        _ => places::press(h, id, key),
    }
}
