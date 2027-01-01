//! General: Display, Sound, Device, Logs and About, a row each, and between them that of controls.rs. A setting that no page knows is here, too (places.rs).

use home_ui::Key;

use crate::home::{Home, Place, Wish};
use crate::logs::Level;
use crate::rows::{Page, Row};
use crate::{controls, places};

type Door = (i32, &'static str, &'static str);
const ABOVE: [Door; 2] = [(1, "Display", ""), (2, "Sound", "")];
const BELOW: [Door; 3] = [(4, "Device", "Name, user name, password"), (5, "Logs", ""), (6, "About", "Licences")];
/// Only where they have folders of their own
const PLUGINS: Door = (8, "Plugins", "On/Off");

fn door<'a>((id, label, help): Door) -> Row<'a> {
    Row::new(id, label).help(help).value("›")
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("General", "");
    page.rows = ABOVE.into_iter().map(door).chain([controls::row(h)]).collect();
    if !h.plugins.is_empty() {
        page.rows.push(door(PLUGINS));
    }
    page.rows.extend(BELOW.into_iter().map(door));
    page.rows.extend(places::rows(h));
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match id {
        controls::HOLD => controls::press(h, key),
        1..=6 | 8 if key == Key::Left => vec![],
        1 => vec![Wish::Enter(Place::Group, 0)],
        2 => vec![Wish::Enter(Place::Group, 1)],
        4 => vec![Wish::Enter(Place::System, 0)],
        5 => vec![Wish::OpenLog { part: String::new(), level: Level::default() }],
        6 => vec![Wish::Enter(Place::About, 0)],
        8 if !h.plugins.is_empty() => vec![Wish::Enter(Place::Plugins, 0)],
        _ => places::press(h, id, key),
    }
}
