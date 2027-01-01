//! Display and Sound, and the fonts of Receivers, OSD: the settings of several parts in one short list, each under a name of ours.

use std::borrow::Cow;

use home_ui::contract::PATH_DATA;
use home_ui::{tg, Key};

use crate::behind::{BLUR, DARKNESS, ROOM, THROUGH};
use crate::field::Field;
use crate::home::{Home, Place, Wish};
use crate::kit::WARN;
use crate::parts::{said, Own, Part, BEHIND, FONTS, HOME, OWN, SOUNDS, SOUNDS_ALL};
use crate::rows::{Page, Row};
use crate::settings::{later, turn, Group, DISPLAY_PART, DISPLAY_TITLE};
use crate::{clearing, receiver_pages};

struct Short {
    group: Group,
    part: &'static str,
    key: &'static str,
    label: &'static str,
}

const fn short(group: Group, part: &'static str, key: &'static str, label: &'static str) -> Short {
    Short { group, part, key, label }
}

/// The goggles' position in the subtitles
pub const GPS: &str = "recording_gps";
/// The rows on a page that has others, too: of Recordings, and the fonts
pub const BESIDE: i32 = 100;

const SHORT: [Short; 17] = [
    short(Group::Osd, FONTS, "bf_font", "OSD font, Betaflight"),
    short(Group::Osd, FONTS, "inav_font", "OSD font, INAV"),
    short(Group::Osd, FONTS, "goggles_font", "DJI OSD font"),
    short(Group::Display, BEHIND, "picture", "Background"),
    short(Group::Display, "core.display", "double_tap", "Double tap: front camera"),
    short(Group::Display, "core.display", "status_icons", "Status icons"),
    short(Group::Sound, SOUNDS, "sound", "Button sounds"),
    short(Group::Sound, SOUNDS, "volume", "Button volume"),
    short(Group::Sound, SOUNDS, SOUNDS_ALL, "Warning and DVR sounds"),
    short(Group::Sound, HOME, "start_sound", "Power-on sound"),
    short(Group::Sound, HOME, "record_beep", "DVR beep"),
    short(Group::Display, HOME, ROOM, "Front camera"),
    short(Group::Display, HOME, BLUR, "Blur"),
    short(Group::Display, HOME, DARKNESS, "Panel darkness"),
    short(Group::Display, HOME, THROUGH, "Panel transparency"),
    short(Group::Recordings, HOME, GPS, "GPS in recordings"),
    short(Group::Display, "core.display", "console_key", "Joystick Left shortcut"),
];

const DJI_ROW: i32 = 53;
/// Of Recordings: Auto-record of all receivers
pub const RECORD: i32 = 20;

fn own_of(s: &Short) -> Option<&'static Own> {
    OWN.iter().find(|o| o.part == s.part && o.key == s.key)
}

/// Whether it has a row in one of them
pub fn has(p: &Part, f: &Field) -> bool {
    SHORT.iter().any(|s| (s.part == p.id && s.key == f.key) || (p.id == HOME && own_of(s).is_some_and(|o| o.own == f.key)))
}

/// Where its setting is: with the part itself, or with Home. `None`: nowhere
fn place<'a>(h: &'a Home, s: &Short) -> Option<(usize, &'a Field)> {
    // where the sounds are a part's, its player is not Home's
    let silent = s.group == Group::Sound && s.part != SOUNDS && h.parts.has(SOUNDS);
    let (at, key) = match h.parts.place(s.part).filter(|_| !silent) {
        Some(at) => (at, s.key),
        None => (h.parts.place(HOME)?, own_of(s)?.own),
    };
    Some((at, h.parts.list[at].field(key)?))
}

/// A choice that means a file of the user's, and there is none
fn lacks_file(s: &Short, f: &Field) -> bool {
    let Some(own) = own_of(s).filter(|o| !o.file.is_empty()) else { return false };
    let there = |folder: &str| std::fs::File::open(tg::path(&format!("{PATH_DATA}/{folder}/{}", own.file))).is_ok();
    matches!(&*f.value, "uploaded" | "My picture") && !there(HOME) && !there(own.part)
}

/// A line of what Home's part inside DJI's UI says
fn given<'a>(h: &'a Home, key: &str) -> Option<&'a str> {
    h.given.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).filter(|v| !v.is_empty())
}

/// Of a font or the background: that it is not used and why, or what an earlier one still takes
fn used(h: &Home, s: &Short) -> Cow<'static, str> {
    let Some(own) = own_of(s) else { return "".into() };
    if let Some(why) = given(h, own.own).filter(|v| !matches!(*v, "ok" | "other")) {
        return format!("Not used: {why}").into();
    }
    let short = own.own.split('_').next().unwrap_or_default();
    match given(h, &format!("{short}_kept")).filter(|kb| kb.parse().is_ok_and(|n: i64| n > 0)) {
        Some(kb) => format!("{kb} KB freed after restart").into(),
        None => "".into(),
    }
}

fn file_state(h: &Home, s: &Short, f: &Field) -> Cow<'static, str> {
    if lacks_file(s, f) {
        return "No custom file, DJI default used".into();
    }
    used(h, s)
}

fn row_of<'a>(id: i32, s: &Short, f: &'a Field) -> Row<'a> {
    Row::new(id, s.label).help(later(f, &f.help)).value(said(f)).of(f)
}

/// Why Home cannot see to it that a low battery is heard (preload/sound_who.h)
fn no_battery_warning(h: &Home) -> Option<&'static str> {
    if h.parts.has(SOUNDS) {
        return Some("Low battery may be silent: old Sounds plugin installed");
    }
    (given(h, "buzzer") != Some("ok")).then_some("Low battery may be silent: no access to DJI's buzzer")
}

/// What is chosen for the button sounds counts for the warnings, too; and it is Off
fn follows(p: &Part) -> (bool, bool) {
    let is = |key: &str, value: &str| p.field(key).is_some_and(|f| f.value == value);
    (is(SOUNDS_ALL, "on"), is("sound", "Off"))
}

/// What the warnings do
fn warned<'a>(h: &Home, p: &Part, row: Row<'a>) -> Row<'a> {
    let (value, help) = match follows(p) {
        (false, _) => ("DJI default", "Low battery always audible"),
        (true, true) => ("Silent", "Battery warnings only"),
        (true, false) => ("Button volume", "Battery warnings: DJI volume or louder"),
    };
    match no_battery_warning(h) {
        Some(why) => row.value(value).help("").state(why).color(WARN),
        None => row.value(value).help(help),
    }
}

pub fn page<'a>(h: &'a Home, group: Group) -> Page<'a> {
    if group == Group::Recordings {
        let mut page = clearing::page(h);
        page.rows.insert(0, receiver_pages::record_with_card(h, RECORD));
        page.rows.extend(rows(h, group).map(|(id, s, f)| row_of(BESIDE + id, s, f)));
        return page;
    }
    let title = if group == Group::Display { "Display" } else { "Sound" };
    let mut page = Page::new(title, "");
    for (id, s) in (1..).zip(&SHORT).filter(|(_, s)| s.group == group) {
        let Some((at, f)) = place(h, s) else { continue };
        let part = &h.parts.list[at];
        if !f.is_shown(&part.fields) {
            page.waits = true;
            continue;
        }
        let row = row_of(id, s, f);
        page.rows.push(match s.key {
            SOUNDS_ALL => warned(h, part, row),
            "record_beep" if follows(part) == (true, true) => row.state("Silent: warning and DVR sounds off"),
            _ => row.state(file_state(h, s, f)),
        });
    }
    if group == Group::Display && h.parts.has(DISPLAY_PART) {
        page.rows.push(Row::new(DJI_ROW, DISPLAY_TITLE).value("›"));
    }
    page
}

/// Those of DJI's picture, for the page of the OSD
pub fn fonts<'a>(h: &'a Home) -> impl Iterator<Item = Row<'a>> {
    rows(h, Group::Osd).map(|(id, s, f)| row_of(BESIDE + id, s, f).state(file_state(h, s, f)))
}

pub fn press_font(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    turned(h, id - BESIDE, key)
}

pub fn press(h: &Home, group: Group, id: i32, key: Key) -> Vec<Wish> {
    if group == Group::Recordings {
        return match id {
            RECORD => receiver_pages::press_record_all(h, key),
            _ if id > BESIDE => turned(h, id - BESIDE, key),
            _ => clearing::press(h, id, key),
        };
    }
    if id == DJI_ROW {
        return h.parts.place(DISPLAY_PART).filter(|_| key != Key::Left).map(Wish::OpenPart).into_iter().collect();
    }
    let is_background = usize::try_from(id - 1).ok().and_then(|i| SHORT.get(i)).is_some_and(|s| s.part == BEHIND);
    if is_background && key == Key::Ok {
        return vec![Wish::Enter(Place::Background, 0)];
    }
    turned(h, id, key)
}

fn rows<'h>(h: &'h Home, group: Group) -> impl Iterator<Item = (i32, &'static Short, &'h Field)> {
    (1..).zip(&SHORT).filter(move |(_, s)| s.group == group).filter_map(|(id, s)| Some((id, s, place(h, s)?.1)))
}

fn turned(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let row = usize::try_from(id - 1).ok().and_then(|i| SHORT.get(i));
    row.and_then(|s| place(h, s)).filter(|(_, f)| f.turns()).map_or(vec![], |(at, f)| turn(at, f, key))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::{tests::choice, Kind};
    use crate::parts::tests::{part, parts};
    use crate::parts::CAMERA_VIEW;

    fn switch(key: &str, value: &str) -> Field {
        Field { kind: Kind::Switch, key: key.into(), value: value.into(), live: true, ..Field::default() }
    }

    fn row<'a>(p: &'a Page, label: &str) -> Option<&'a Row<'a>> {
        p.rows.iter().find(|r| r.label.as_deref() == Some(label))
    }

    #[test]
    fn home_has_what_no_part_has() {
        let own = part(HOME, vec![choice("sound", "Off", &["Off", "Click"]), switch("all", "on"), switch("record_beep", "on"), switch("start_sound", "on")]);
        let h = Home { parts: parts(vec![own.clone()]), ..Home::default() };
        let p = page(&h, Group::Sound);
        assert_eq!((&*row(&p, "Button sounds").unwrap().value, &*row(&p, "Warning and DVR sounds").unwrap().value), ("Off", "Silent"));
        assert_eq!(row(&p, "DVR beep").unwrap().state, "Silent: warning and DVR sounds off");
        assert_eq!(press(&h, Group::Sound, 7, Key::Ok), [Wish::Set(0, vec![("sound".into(), "Click".into())])]);

        let theirs = part(SOUNDS, vec![choice("sound", "Click", &["Off", "Click"])]);
        let h = Home { parts: parts(vec![own, theirs]), ..Home::default() };
        let p = page(&h, Group::Sound);
        assert_eq!((&*row(&p, "Button sounds").unwrap().value, row(&p, "Power-on sound").is_none()), ("Click", true));
        assert_eq!(press(&h, Group::Sound, 7, Key::Ok), [Wish::Set(1, vec![("sound".into(), "Off".into())])]);
    }

    #[test]
    fn a_recording_can_do_without_the_place() {
        let gps = Field { help: "Copies too".into(), ..switch(GPS, "on") };
        let h = Home { parts: parts(vec![part(HOME, vec![gps])]), ..Home::default() };
        let page = page(&h, Group::Recordings);
        let row = row(&page, "GPS in recordings").unwrap();
        assert_eq!((&*row.value, &*row.help), ("On", "Copies too"));
        assert!(!press(&h, Group::Recordings, row.id, Key::Ok).is_empty(), "one press switches it off");
    }

    #[test]
    fn what_could_not_be_done_is_said() {
        let own = part(HOME, vec![switch("all", "on"), choice("bf_font", "Uploaded", &["Uploaded"]), choice("background", "Night", &["Night"])]);
        let h = |given: &str| Home { parts: parts(vec![own.clone()]), given: given.into(), ..Home::default() };
        let state = |given: &str, group, label| row(&page(&h(given), group), label).unwrap().state.to_string();
        assert_eq!(state("buzzer=ok\n", Group::Sound, "Warning and DVR sounds"), "");
        assert_eq!(row(&page(&h("buzzer=ok\n"), Group::Sound), "Warning and DVR sounds").unwrap().help, "Battery warnings: DJI volume or louder");
        assert_eq!(row(&page(&h(""), Group::Sound), "Warning and DVR sounds").unwrap().help, "", "no promise that it cannot keep");
        for silent in ["", "buzzer=none\n"] {
            assert_eq!(state(silent, Group::Sound, "Warning and DVR sounds"), "Low battery may be silent: no access to DJI's buzzer");
        }
        assert_eq!(state("background=it is damaged\n", Group::Display, "Background"), "Not used: it is damaged");
        let font = |given: &str| {
            let h = h(given);
            assert!(row(&page(&h, Group::Display), "OSD font, Betaflight").is_none(), "one place only");
            let row = fonts(&h).next().unwrap();
            assert_eq!(row.label.as_deref(), Some("OSD font, Betaflight"));
            row.state.to_string()
        };
        assert!(font("bf_font=ok\nbf_kept=700\n").ends_with("700 KB freed after restart"));
        assert!(!font("bf_font=other\nbf_kept=0\n").contains("KB"));
        assert_eq!(font("bf_font=it is damaged\n"), "Not used: it is damaged");
    }

    /// "Wide" is gone. The part itself stays, for the blur
    #[test]
    fn the_front_camera_has_no_angle_to_choose() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/realview_wide/mod.json");
        assert!(!std::fs::read_to_string(manifest).unwrap().contains("\"config\""));
        assert!(SHORT.iter().all(|s| s.part != CAMERA_VIEW));
        let h = Home { parts: parts(vec![part(CAMERA_VIEW, vec![])]), ..Home::default() };
        assert!(page(&h, Group::Display).rows.is_empty() && crate::places::rows(&h).is_empty());
    }

    #[test]
    fn what_djis_screen_leaves_out_has_a_page() {
        let h = Home { parts: parts(vec![part(DISPLAY_PART, vec![switch("hide_cal_error", "on")])]), ..Home::default() };
        assert!(row(&page(&h, Group::Display), DISPLAY_TITLE).is_some());
        assert_eq!(press(&h, Group::Display, DJI_ROW, Key::Ok), [Wish::OpenPart(0)]);
    }

    /// One value for all receivers, where the recordings are, too; and it can be set without a card
    #[test]
    fn auto_record_is_in_recordings() {
        use crate::auto_record::When;
        use crate::channels::Source;
        let mut h = Home { parts: parts(vec![part("analog", vec![])]), ..Home::default() };
        h.slot.is = crate::slot::Is::Ready;
        let first = |h: &Home| {
            let p = page(h, Group::Recordings);
            (p.rows[0].label.clone().unwrap().into_owned(), p.rows[0].value.to_string(), p.rows[0].state.to_string(), p.rows[0].turns)
        };
        assert_eq!(first(&h), ("Auto-record, all receivers".into(), "Off".into(), String::new(), true));
        let [Wish::Keep(next)] = &press(&h, Group::Recordings, RECORD, Key::Right)[..] else { panic!() };
        assert_eq!(next.record, crate::auto_record::Choice { all: When::Video, ..Default::default() });
        h.fleet = (**next).clone();
        assert_eq!((first(&h).1, first(&h).2), ("With video".into(), String::new()));
        // a receiver with a value of its own is named; one that is not there is not
        h.fleet.record = h.fleet.record.with(Source::Analog, Some(When::Off)).with(Source::Hdzero, Some(When::Off));
        assert_eq!(first(&h).2, "Analog: Off");
        h.slot.is = crate::slot::Is::Missing;
        assert_eq!(first(&h).2, "No SD card");
        assert!(!press(&h, Group::Recordings, RECORD, Key::Left).is_empty());
    }
}
