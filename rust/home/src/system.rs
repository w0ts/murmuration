//! The page "Device", what Status says about the goggles below its tiles, and About.

use home_ui::Key;

use crate::health::State;
use crate::home::{Home, Wish};
use crate::kit::{BAD, DIM, GOOD, WARN};
use crate::parts::CAMERA_VIEW;
use crate::readings::{Tone, What};
use crate::rows::{Page, Row};
use crate::services::{password, rename, user_name};

const HEALTH: i32 = 200;
const READING: i32 = 220;
const NAMED: i32 = 302;
pub(crate) const USER: i32 = 303;
const PASSWORD: i32 = 304;

/// In a word, and its colour
pub fn state(s: State) -> (&'static str, u32) {
    match s {
        State::Unknown => ("Unknown", DIM),
        State::Starting => ("Starting", WARN),
        State::Good => ("OK", GOOD),
        State::Bad => ("Incomplete", BAD),
    }
}

pub fn tone_color(t: Tone) -> Option<u32> {
    match t {
        Tone::Fine => None,
        Tone::Warning => Some(WARN),
        Tone::Bad => Some(BAD),
    }
}

/// Of the goggles' battery
pub fn is_nearly_empty(percent: Option<i32>) -> bool {
    percent.is_some_and(|p| (0..=15).contains(&p))
}

/// Said only while it does not run
fn stopped(id: i32, label: &'static str, state: &'static str, on: Option<bool>) -> Option<Row<'static>> {
    (on == Some(false)).then(|| Row::new(id, label).state(state).value("Stopped").color(BAD))
}

/// For Status, below its tiles: what they do not say
pub fn rows<'a>(h: &'a Home) -> Vec<Row<'a>> {
    let s = &h.health;
    let mut rows = Vec::new();
    if s.state != State::Unknown {
        if h.parts.has("core.hub") {
            rows.extend(stopped(HEALTH + 1, "Motion sensor", "Head tracking", s.hub));
        }
        if h.parts.has("core.link") {
            rows.extend(stopped(HEALTH + 2, "Computer link", "Installer, over USB", s.link));
        }
    }
    let detail = |what: What| h.readings.get(what as usize).map(|r| &*r.detail).filter(|d| !d.is_empty());
    rows.extend(detail(What::Battery).map(|d| Row::new(READING, "Battery temperature").value(d)));
    rows.extend(detail(What::Processor).map(|d| Row::new(READING + 1, "CPU load").value(d)));
    rows.extend(h.readings.get(What::Vendor as usize).map(|r| {
        let color = tone_color(r.tone());
        Row { color, ..Row::new(READING + 2, What::Vendor.label()).state(&r.detail).value(&r.value) }
    }));
    if !s.boot.is_empty() {
        rows.push(Row::new(HEALTH + 4, "Last boot").value(if s.boot == "ok" { "OK" } else { &s.boot }));
    }
    rows
}

/// The name and the login: page "Device"
pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Device", "");
    if let Some(f) = h.services.goggles_name() {
        page.rows.push(Row::new(NAMED, &f.label).help("AirPlay, share, hotspot and .local name").value(f.say()));
    }
    if let Some(login) = &h.services.login {
        let (word, color) = if login.has_password { ("Set", None) } else { ("Not set", Some(WARN)) };
        page.rows.push(Row::new(USER, "User name").help("SMB share, web page").value(&login.user));
        page.rows.push(Row { color, ..Row::new(PASSWORD, "Password").help("SMB share, web page, hotspot").value(word) });
    }
    if page.rows.is_empty() {
        page.note = "Not available".into();
    }
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match (id, key) {
        (NAMED, Key::Ok) => h.services.goggles_name().map(rename).into_iter().collect(),
        (USER, Key::Ok) => h.services.login.as_ref().map(user_name).into_iter().collect(),
        (PASSWORD, Key::Ok) => vec![password()],
        _ => vec![],
    }
}

/// The whole goggles system's name, as the user sees it
pub const PRODUCT: &str = "Murmuration";

fn author(id: &str) -> &'static str {
    match id {
        "home" => "w0ts",
        "analog" => "MacieGx, yi5, LAP87 and others",
        "twotoz_analog" => "Twotoz",
        "fpvos" => "Benedikt Kleiner",
        "open_ofdm" => "fpvdangy, yi5, earlynerd, Spacebug",
        "background" => "grom-labs, Zuim",
        "sounds" | "pcdisplay" | CAMERA_VIEW => "Zuim",
        "qol" => "0x796935",
        "backpack" => "FLORIANSV35, LeoArs06",
        "bfconfig" => "kalabayevaltair",
        "aircraft_list" => "Zuim",
        _ if id.starts_with("core.") => "tinkerglass",
        _ => "",
    }
}

pub fn about<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("About", "Free software, AGPL-3.0. Not affiliated with DJI.");
    page.rows = vec![
        Row::new(1, PRODUCT).state("Copyright 2026 w0ts"),
        Row::new(2, "tinkerglass").state("Copyright 2026 Zuim"),
        Row::new(3, "Based on").state("toolya (https://toolya.dev), natartos by grom-labs"),
        Row::new(4, "Sounds, fonts, background").state("Zuim, grom-labs"),
        Row::new(5, "OSD fonts").state("Betaflight, INAV: GPL-3.0. Atkinson, Braille Institute: OFL"),
    ];
    page.rows.extend((10..).zip(&h.parts.list).map(|(id, p)| Row::new(id, &p.name).state(author(&p.id))));
    page
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::home::Typed;
    use crate::services::Login;

    #[test]
    fn our_name_is_above_the_authors_who_all_stay() {
        let h = Home::default();
        let page = about(&h);
        let rows: Vec<String> = page.rows.iter().map(|r| format!("{}: {}", r.label.as_deref().unwrap_or_default(), r.state)).collect();
        assert_eq!(rows[0], "Murmuration: Copyright 2026 w0ts");
        for theirs in ["tinkerglass: Copyright 2026 Zuim", "toolya (https://toolya.dev)", "natartos by grom-labs", "Betaflight, INAV: GPL-3.0"] {
            assert!(rows[1..].iter().any(|r| r.contains(theirs)), "{theirs}: {rows:#?}");
        }
    }

    #[test]
    fn the_login() {
        let mut h = Home::default();
        let has = |h: &Home, id| page(h).rows.iter().find(|r| r.id == id).map(|r| r.value.to_string());
        assert_eq!((has(&h, USER), has(&h, PASSWORD)), (None, None), "a core from before");
        h.services.login = Some(Login { user: "mia".into(), has_password: false });
        assert_eq!((has(&h, USER), has(&h, PASSWORD)), (Some("mia".into()), Some("Not set".into())));
        h.services.login = Some(Login { user: "mia".into(), has_password: true });
        assert_eq!(has(&h, PASSWORD), Some("Set".into()));
        assert!(matches!(&press(&h, USER, Key::Ok)[..], [Wish::Type { most: 20, typed: Typed::User, text, .. }] if text == "mia"));
        assert!(matches!(&press(&h, PASSWORD, Key::Ok)[..], [Wish::Type { most: 63, typed: Typed::Password, text, .. }] if text.is_empty()));
    }
}
