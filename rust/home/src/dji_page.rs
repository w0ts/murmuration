//! DJI as a receiver like the others: its start page, how an aircraft is paired, and its settings. Only while Home's own setting
//! `dji_receiver` is on; else there is one tile, and it goes to DJI's screen at once, as before.
//!
//! Beside it is the tile "DJI legacy": DJI's own screen, with nothing of ours over the picture. It works whatever this page does.
//!
//! The link itself stays DJI's. Which model it looks for and the pairing are done on DJI's own screen: this side shows how it stands,
//! says what comes, and opens that screen. It is also where DJI's updates, activation and flight zones are, one press from here.

use home_ui::{Canvas, Font, Key, WIDTH};

use crate::channels::Source;
use crate::field::{Field, Kind};
use crate::first::draw_craft;
use crate::fleet::Craft;
use crate::home::{Home, Place, Wish};
use crate::kit::{self, area, Area, ACCENT, DIM, GOOD, LIT, TEXT, WARN};
use crate::osd_page;
use crate::osd_set::RECEIVERS;
use crate::parts::HOME;
use crate::rows::{Page, Row};
use crate::settings;

/// The panels over DJI's picture: the display part's
const PANELS: (&str, &str) = ("core.display", "dji_panels");
pub const SWITCH: &str = "dji_receiver";
/// Of Home's own settings, those about DJI's picture
const FIELDS: [&str; 5] = [SWITCH, "dji_strip", "dji_settings", "dji_camera", "dji_link"];
const LIST_PART: &str = "aircraft_list";

const LEFT: i32 = 90;
const WIDE: i32 = 1740;
const GAP: i32 = 30;
const SHOWN: usize = 4;
const TILE: (i32, i32) = ((WIDE - 3 * GAP) / 4, 286);
const TILES_Y: i32 = 330;
const BUTTONS: [(&str, &str); 2] = [("DJI screen", "Menus, updates, no OSD"), ("Settings", "OSD, panels, model list")];
const BUTTONS_Y: i32 = 700;

pub fn is_on(h: &Home) -> bool {
    h.parts.find(HOME).and_then(|p| p.field(SWITCH)).is_some_and(Field::is_on)
}

/// Whether this setting of Home's has its row here
pub fn has(key: &str) -> bool {
    FIELDS.contains(&key)
}

/// Whether a press on DJI's tile opens the page. One that was lost may still fly: its picture comes first
pub fn opens(h: &Home) -> bool {
    is_on(h) && h.link.linked != Some(true) && !h.link.lost
}

/// What a press on DJI's tile does. A linked aircraft: its picture, and its page is in the tile's menu (tile.rs)
pub fn open(h: &Home) -> Wish {
    if opens(h) {
        Wish::Enter(Place::Dji, 0)
    } else {
        screen(Craft::default())
    }
}

/// DJI's own screen, with the picture of what is linked
fn screen(craft: Craft) -> Wish {
    Wish::Start(Craft { source: Source::Dji, ..craft })
}

/// Those in the list that DJI's link receives
fn crafts<'a>(h: &'a Home) -> impl Iterator<Item = &'a Craft> {
    h.fleet.crafts.iter().filter(|c| c.source == Source::Dji)
}

/// The photos that the page needs
pub fn shown(crafts: &[Craft], sel: usize) -> impl Iterator<Item = &Craft> {
    crafts.iter().filter(|c| c.source == Source::Dji).skip(first(sel)).take(SHOWN)
}

fn first(sel: usize) -> usize {
    (sel + 1).saturating_sub(SHOWN)
}

/// The aircraft, and one to add
fn tiles(h: &Home) -> usize {
    crafts(h).count() + 1
}

/// How DJI's link stands
fn state(h: &Home) -> (String, u32) {
    let model = if h.dji.is_empty() { "drone" } else { &h.dji };
    match h.link.linked {
        _ if h.receives().is_some() => ("Radio in use by another receiver. Opening a DJI drone stops that receiver".into(), WARN),
        Some(true) => (format!("{model} connected"), GOOD),
        Some(false) if h.dji.is_empty() => ("No drone connected".into(), DIM),
        Some(false) => (format!("Not connected. Searching for {model}"), TEXT),
        None => ("DJI link status unknown".into(), DIM),
    }
}

fn tile(i: usize, first: usize) -> Area {
    area(LEFT + (i - first) as i32 * (TILE.0 + GAP), TILES_Y, TILE.0, TILE.1)
}

fn button(i: usize) -> Area {
    let w = (WIDE - GAP) / 2;
    area(LEFT + i as i32 * (w + GAP), BUTTONS_Y, w, 140)
}

/// `sel`: the tiles, then the buttons
pub fn draw(c: &mut impl Canvas, h: &Home, sel: usize, notice: &str) {
    let n = tiles(h);
    let on_tiles = sel < n;
    let first = if on_tiles { first(sel) } else { 0 };
    c.text(Font::Title, LEFT, 76, "DJI", TEXT);
    let (said, color) = state(h);
    c.text(Font::Body, LEFT, 176, &said, color);
    if h.link.linked == Some(true) {
        kit::bars(c, LEFT + WIDE - 60, 190, h.link.signal.unwrap_or(0));
    }
    c.text(Font::Small, LEFT, TILES_Y - 50, "My DJI drones", ACCENT);
    for i in first..n.min(first + SHOWN) {
        let b = tile(i, first);
        match crafts(h).nth(i) {
            Some(craft) => draw_craft(c, h, craft, b, sel == i),
            None => {
                kit::tile(c, b, 24, sel == i);
                kit::center(c, Font::Strong, b, "Pair a drone", TEXT);
            }
        }
    }
    kit::scroll(c, area(LEFT, TILES_Y + TILE.1 + 18, WIDE, 10), first as i32, SHOWN as i32, n as i32);
    for (i, (name, help)) in BUTTONS.into_iter().enumerate() {
        let b = button(i);
        kit::tile(c, b, 20, sel == n + i);
        kit::text(c, Font::Strong, b.x + 27, b.y + 24, b.w - 54, name, TEXT);
        kit::text(c, Font::Small, b.x + 27, b.y + 80, b.w - 54, help, DIM);
    }
    let hint = if on_tiles && sel + 1 < n { "Press: open DJI video. Back: return." } else { "Joystick: choose. Press: open. Back: return." };
    c.text(Font::Small, LEFT, 1000, if notice.is_empty() { hint } else { notice }, if notice.is_empty() { DIM } else { TEXT });
}

pub fn key(h: &Home, sel: &mut usize, key: Key) -> Vec<Wish> {
    let n = tiles(h);
    let last = n + BUTTONS.len() - 1;
    *sel = (*sel).min(last);
    let on_tiles = *sel < n;
    match key {
        Key::Back => return vec![Wish::Leave],
        Key::Left if *sel != n => *sel = sel.saturating_sub(1),
        Key::Right if *sel + 1 != n => *sel = (*sel + 1).min(last),
        Key::Down if on_tiles => {
            let x = tile(*sel, first(*sel)).x + TILE.0 / 2;
            *sel = n + (0..BUTTONS.len()).rfind(|i| button(*i).x <= x).unwrap_or(0);
        }
        Key::Up if !on_tiles => {
            let x = button(*sel - n).x + button(0).w / 2;
            *sel = (0..n.min(SHOWN)).rfind(|i| tile(*i, 0).x <= x).unwrap_or(0);
        }
        Key::Ok if on_tiles => return vec![crafts(h).nth(*sel).map_or(Wish::Enter(Place::DjiPair, 0), |c| screen(c.clone()))],
        Key::Ok => {
            return vec![match *sel - n {
                0 => Wish::DjiLegacy,
                _ => Wish::Enter(Place::DjiSettings, 0),
            }]
        }
        _ => {}
    }
    vec![]
}

// ---- how an aircraft is paired ----

struct Guide {
    title: &'static str,
    lines: [&'static str; 2],
}

/// The step where DJI's screen may be needed at once
const MODEL: usize = 1;

/// As DJI's manuals say it
const GUIDE: [Guide; 4] = [
    Guide { title: "Power on", lines: ["Drone and goggles, close together. Propellers off.", "Pair the remote afterwards."] },
    Guide { title: "Drone model", lines: ["Only the selected model is searched.", "Press: change model (DJI menu: Status, Switch)."] },
    Guide { title: "Link button on the goggles", lines: ["Press once. The goggles beep", "while searching for the drone."] },
    Guide { title: "Power button on the drone", lines: ["Hold until the battery LEDs run in sequence, then release.", "Paired: beeping stops, LEDs stay on."] },
];

/// The model comes with the text: what DJI looks for now
pub fn draw_pair(c: &mut impl Canvas, h: &Home, at: usize) {
    let at = at.min(GUIDE.len() - 1);
    let g = &GUIDE[at];
    c.text(Font::Title, LEFT, 76, "Pair a DJI drone", TEXT);
    let w = (WIDE - 3 * 16) / 4;
    for i in 0..GUIDE.len() {
        c.rect(LEFT + i as i32 * (w + 16), 170, w, 10, 5, if i <= at { ACCENT } else { LIT });
    }
    c.text(Font::Small, LEFT, 204, &format!("Step {} of {}", at + 1, GUIDE.len()), DIM);
    let y = 270;
    kit::tile(c, area(LEFT, y, WIDE, 400), 24, false);
    draw_step(c, area(LEFT, y, WIDE, 400), at);
    kit::center(c, Font::Title, area(0, 700, WIDTH, 80), g.title, TEXT);
    for (i, line) in (0..).zip(g.lines) {
        kit::center(c, Font::Body, area(0, 790 + i * 54, WIDTH, 54), line, TEXT);
    }
    if at == MODEL && !h.dji.is_empty() {
        kit::center(c, Font::Small, area(0, 905, WIDTH, 50), &format!("Searching for: {}", h.dji), ACCENT);
    }
    let hint = match at {
        MODEL => "Right: next. Press: DJI screen. Back: return.",
        _ if at + 1 < GUIDE.len() => "Right: next. Left: previous. Back: return.",
        _ => "Press: DJI screen. Left: previous. Back: return.",
    };
    c.text(Font::Small, LEFT, 1000, hint, DIM);
}

/// Simple drawings: DJI's own pictures are not ours to show
fn draw_step(c: &mut impl Canvas, b: Area, at: usize) {
    let (left, right, y) = (b.x + b.w / 2 - 330, b.x + b.w / 2 + 330, b.y + 200);
    let rotor = Source::Dji.about().rotor;
    match at {
        0 => {
            goggles(c, left, y, false);
            kit::drone(c, right, y, rotor);
            for i in 0..3 {
                c.rect(b.x + b.w / 2 - 60 + i * 52, y - 6, 16, 16, 8, ACCENT);
            }
        }
        1 => {
            let menu = area(b.x + b.w / 2 - 420, b.y + 60, 840, 280);
            c.rect(menu.x, menu.y, menu.w, menu.h, 18, LIT);
            kit::left(c, Font::Strong, area(menu.x, menu.y + 20, 500, 70), 36, "Status", TEXT);
            kit::right(c, Font::Strong, area(menu.x, menu.y + 20, menu.w, 70), 36, "Switch", ACCENT);
            kit::drone(c, menu.x + menu.w / 2, menu.y + 180, rotor);
        }
        2 => {
            goggles(c, b.x + b.w / 2, y, true);
        }
        _ => {
            kit::drone(c, left, y, rotor);
            for i in 0..4 {
                c.rect(right - 150 + i * 80, y - 20, 44, 44, 22, if i < 3 { GOOD } else { LIT });
            }
        }
    }
}

fn goggles(c: &mut impl Canvas, x: i32, y: i32, button: bool) {
    c.rect(x - 190, y - 34, 380, 34, 14, DIM);
    c.rect(x - 150, y - 80, 300, 160, 44, TEXT);
    c.rect(x - 122, y - 52, 244, 96, 28, LIT);
    if button {
        c.rect(x + 98, y - 106, 60, 26, 10, ACCENT);
        for i in 0..3 {
            c.rect(x + 190 + i * 34, y - 118 - i * 12, 10, 40 + i * 24, 5, ACCENT);
        }
    }
}

pub fn key_pair(at: &mut usize, key: Key) -> Vec<Wish> {
    let last = GUIDE.len() - 1;
    match key {
        Key::Back => return vec![Wish::Leave],
        Key::Left => *at = at.saturating_sub(1),
        Key::Ok if *at >= last || *at == MODEL => return vec![screen(Craft::default())],
        Key::Right | Key::Ok => *at = (*at + 1).min(last),
        _ => {}
    }
    vec![]
}

// ---- its settings ----

const OSD: i32 = 1;
const LIST: i32 = 2;
const OVER: i32 = 3;
const FIELD: i32 = 10;

pub fn is_panels(part: &str, key: &str) -> bool {
    (part, key) == PANELS
}

fn panels<'a>(h: &'a Home) -> Option<(usize, &'a Field)> {
    let at = h.parts.place(PANELS.0)?;
    Some((at, h.parts.list[at].field(PANELS.1)?))
}

pub fn settings<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("DJI", "");
    if let Some(list) = h.parts.find(LIST_PART) {
        let models = list.fields.iter().filter(|f| f.kind == Kind::Switch);
        let shown = models.clone().filter(|f| f.is_on()).count();
        page.rows.push(Row::new(LIST, "Aircraft list filter").help("Models in DJI's Select Aircraft").value(format!("{shown} of {} ›", models.count())));
    }
    let Some(home) = h.parts.find(HOME) else { return page };
    let row = |id: i32, f: &'a Field| Row::new(id, &f.label).help(settings::later(f, &f.help)).value(f.say()).of(f);
    for (id, key) in (FIELD..).zip(FIELDS) {
        page.rows.extend(home.field(key).map(|f| row(id, f)));
        if id == FIELD + 1 {
            page.rows.extend(panels(h).map(|(_, f)| row(OVER, f)));
        }
    }
    if home.field(FIELDS[1]).is_some_and(Field::is_on) {
        page.rows.push(osd_page::row(OSD));
    }
    page
}

pub fn press_settings(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let dji = RECEIVERS.iter().position(|r| r.0 == Source::Dji).map_or(0, |i| i + 1);
    match id {
        OSD if key == Key::Ok => vec![Wish::Enter(Place::Osd, dji)],
        LIST if key != Key::Left => h.parts.place(LIST_PART).map(Wish::OpenPart).into_iter().collect(),
        OVER => panels(h).map_or(vec![], |(part, f)| settings::turn(part, f, key)),
        FIELD.. => {
            let field = || Some((h.parts.place(HOME)?, h.parts.find(HOME)?.field(FIELDS.get((id - FIELD) as usize)?)?));
            field().map_or(vec![], |(part, f)| settings::turn(part, f, key))
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::home::Dji;
    use crate::parts::{Part, Parts};

    fn with(on: bool, linked: bool) -> Home<'static> {
        let field = |key: &str, on: bool| Field {
            kind: Kind::Switch,
            live: true,
            key: key.into(),
            label: key.into(),
            value: if on { "on" } else { "off" }.into(),
            ..Field::default()
        };
        let home = Part { id: HOME.into(), fields: vec![field(SWITCH, on), field("dji_strip", true), field("dji_link", false)], ..Part::default() };
        Home {
            parts: Parts { list: vec![home], known: true, ..Parts::default() },
            fleet: parse("craft=analog|R1|robin\ncraft=none||Mini\ncraft=none||Avata\n"),
            link: Dji { linked: Some(linked), signal: Some(3), lost: false },
            ..Home::default()
        }
    }

    #[test]
    fn its_tile() {
        let bare = screen(Craft::default());
        assert_eq!((open(&with(false, false)), open(&with(true, true)), open(&with(true, false))), (bare.clone(), bare, Wish::Enter(Place::Dji, 0)));
    }

    #[test]
    fn djis_screen_is_always_one_press_away() {
        let h = with(true, false);
        let mut sel = 0;
        assert_eq!(key(&h, &mut sel, Key::Ok), [screen(crafts(&h).next().unwrap().clone())]);
        assert_eq!((key(&h, &mut sel, Key::Down), sel), (vec![], 3));
        assert_eq!(key(&h, &mut sel, Key::Ok), [Wish::DjiLegacy]);
        // the ends of both lines
        key(&h, &mut sel, Key::Left);
        assert_eq!(sel, 3);
        for _ in 0..9 {
            key(&h, &mut sel, Key::Right);
        }
        assert_eq!((sel, key(&h, &mut sel, Key::Ok)), (4, vec![Wish::Enter(Place::DjiSettings, 0)]));
        sel = 0;
        for _ in 0..9 {
            key(&h, &mut sel, Key::Right);
        }
        assert_eq!((sel, key(&h, &mut sel, Key::Ok)), (2, vec![Wish::Enter(Place::DjiPair, 0)]));
        // fewer aircraft than before
        sel = 40;
        assert_eq!(key(&h, &mut sel, Key::Back), [Wish::Leave]);
    }

    #[test]
    fn the_guide_ends_on_djis_screen() {
        let mut at = 0;
        for _ in 1..GUIDE.len() {
            assert_eq!(key_pair(&mut at, Key::Right), []);
        }
        assert_eq!(key_pair(&mut at, Key::Right), []);
        assert_eq!(key_pair(&mut at, Key::Ok), [screen(Craft::default())]);
        at = MODEL;
        assert_eq!(key_pair(&mut at, Key::Ok), [screen(Craft::default())]);
    }

    #[test]
    fn its_settings() {
        let h = with(true, false);
        let ids: Vec<i32> = settings(&h).rows.iter().map(|r| r.id).collect();
        assert_eq!(ids, [FIELD, FIELD + 1, FIELD + 4, OSD]);
        assert_eq!(press_settings(&h, FIELD + 4, Key::Right), [Wish::Set(0, vec![("dji_link".into(), "on".into())])]);
        assert_eq!(press_settings(&h, OSD, Key::Ok), [Wish::Enter(Place::Osd, 4)]);
        assert_eq!(press_settings(&h, FIELD + 9, Key::Ok), []);
        let mut h = h;
        let panels = Field { kind: Kind::Switch, key: PANELS.1.into(), value: "on".into(), ..Field::default() };
        h.parts.list.push(Part { id: PANELS.0.into(), fields: vec![panels], ..Part::default() });
        assert_eq!(settings(&h).rows.iter().map(|r| r.id).collect::<Vec<_>>(), [FIELD, FIELD + 1, OVER, FIELD + 4, OSD]);
        assert_eq!(press_settings(&h, OVER, Key::Ok), [Wish::Set(1, vec![(PANELS.1.into(), "off".into())])]);
        assert!(crate::places::rows(&h).is_empty(), "one row, not a second one in General");
    }
}
