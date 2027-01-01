//! Settings: at the left a list of sections, right of it the page of the one that is chosen, live.
//!
//! - on the list: Up, Down: another section, shown at once; from the last one Down goes to the first. Right, OK: into it. Back: where Settings was opened
//! - in a section: Up, Down: the rows. Left, Right: change the row that has ‹ › around its value; from every other row Left
//!   goes to the list. Back: to the list, always. Left as the first key in a section goes to the list from any row

use std::borrow::Cow;

use home_ui::{Canvas, Font, Key};

use crate::home::{Home, Nav, Place, Wish};
use crate::kit::{self, area, ACCENT, BAD, DIM, ON, TEXT, WARN};
use crate::rows::{Page, Row};
use crate::services::Phase;
use crate::settings::{has_drone, page_of};
use crate::spots;
use crate::{list, status, streaming_page, theme};

const X: i32 = 110;
const W: i32 = theme::SECTIONS;
const TOP: i32 = 160;
/// From one to the next, with `GAP` between them
const STEP: i32 = theme::ROW + GAP;
const GAP: i32 = theme::GAP;
const IN_X: i32 = 510;
const IN_W: i32 = 1260;
/// Of the rows of Status, below the board
const BELOW: i32 = 512;

/// A page: which, and which of its kind
pub(crate) type Spot = (Place, usize);
type Section = (Cow<'static, str>, Place, usize);

const SECTIONS: [(&str, Place, usize); 7] = [
    ("Status", Place::Status, 0),
    ("Receivers", Place::Receivers, 0),
    ("Network", Place::Sharing, 0),
    ("Recordings", Place::Group, 2),
    ("Drone Setup", Place::Drone, 0),
    ("General", Place::General, 0),
    ("Power", Place::Power, 0),
];

/// Without what the goggles have
pub(crate) const PLACES: [Spot; 7] = {
    let mut all = [(Place::Status, 0); 7];
    let mut i = 0;
    while i < all.len() {
        all[i] = (SECTIONS[i].1, SECTIONS[i].2);
        i += 1;
    }
    all
};

/// Those of these goggles. One that would hold only the row to another page is that page, under its name
pub fn of(h: &Home) -> Vec<Section> {
    let there = SECTIONS.into_iter().filter(|(_, p, _)| *p != Place::Drone || has_drone(&h.parts, &h.services));
    let streaming = streaming_page::place(&h.services).map(|at| (streaming_page::TITLE, Place::Service, at));
    let all = there.flat_map(|section| [Some(section), streaming.filter(|_| section.1 == Place::Sharing)]).flatten();
    all.map(|(name, place, at)| list::only_page(h, (place, at)).map_or((name.into(), place, at), |(name, (place, at))| (name.into(), place, at))).collect()
}

/// These may take the place of a section
pub fn can_be(place: Place) -> bool {
    matches!(place, Place::Service | Place::Part)
}

/// Where Settings has to go because this section is not there now, or is another page. `None`: it may stay
pub fn moved(h: &Home, nav: &Nav) -> Option<(Place, usize)> {
    let all = of(h);
    let here = (nav.place, nav.at);
    let is_there = |spot: Spot| all.iter().any(|(_, place, at)| (*place, *at) == spot);
    match nav.place {
        Place::Drone | Place::Sharing if is_there(here) => None,
        Place::Drone if !has_drone(&h.parts, &h.services) => Some((Place::Receivers, 0)),
        Place::Drone | Place::Sharing => list::only_page(h, here).map(|(_, to)| to),
        place if can_be(place) && is_one(nav) && !is_there(here) => Some((Place::Sharing, 0)),
        _ => None,
    }
}

/// Of these only one is a section, the others are pages below a row
fn is_one_of_many(place: Place) -> bool {
    matches!(place, Place::Group | Place::Service | Place::Part)
}

fn place_in(all: &[Section], nav: &Nav) -> Option<usize> {
    all.iter().position(|(_, p, a)| *p == nav.place && (!is_one_of_many(nav.place) || *a == nav.at))
}

/// Whether the page is one of them. A service's or a part's is only where Settings itself went to it as one: from a panel or a row it
/// is a page of its own
pub fn is_one(nav: &Nav) -> bool {
    let is_root = nav.root == Some((nav.place, nav.at)) && nav.depth <= nav.base;
    PLACES.iter().any(|(p, a)| *p == nav.place && (!is_one_of_many(nav.place) || *a == nav.at)) || (can_be(nav.place) && is_root)
}

/// Its rows right of the list, and what the buttons do. `press`: what a press on the row in focus does (press_word.rs)
pub(crate) fn put(page: &mut Page, nav: &Nav, press: &str) {
    let turns = page.rows.get(nav.sel).is_some_and(|r| r.turns);
    let press = if press.is_empty() { String::new() } else { format!("Press: {press}. ") };
    if !is_one(nav) {
        if turns {
            page.hint = format!("Left, Right: change. {press}Back: return.").into();
        } else if !press.is_empty() && page.hint == Page::HINT {
            page.hint = format!("{press}{}", Page::HINT).into();
        }
        return;
    }
    (page.x, page.w) = (IN_X, IN_W);
    if nav.place == Place::Status {
        page.top = BELOW;
    }
    page.hint = if nav.rail {
        "Up, Down: choose. Right: open. Back: return.".into()
    } else if turns && nav.fresh {
        format!("Right: change. {press}Left or Back: sections.").into()
    } else if turns {
        format!("Left, Right: change. {press}Back: sections.").into()
    } else {
        format!("{press}Left or Back: sections.").into()
    };
}

/// A dot where something runs or needs a look
pub(crate) fn dot(h: &Home, place: Place, at: usize) -> Option<u32> {
    match place {
        Place::Service if streaming_page::is_it(h.services.list.get(at)) => runs(h, place),
        Place::Service => h.services.list.get(at).filter(|s| !s.is_off()).map(|s| Some(s.color()).filter(|c| [BAD, WARN].contains(c)).unwrap_or(ON)),
        Place::Status => Some(status::color(h)),
        Place::Receivers | Place::Sharing | Place::Drone => runs(h, place),
        _ => None,
    }
}

/// Of the services that have their row there
fn runs(h: &Home, place: Place) -> Option<u32> {
    let on = || h.services.list.iter().filter(|s| !s.is_off() && page_of(&h.services, s) == place);
    if on().any(|s| s.phase == Phase::Failed) {
        Some(BAD)
    } else if on().any(|s| s.color() == WARN) {
        Some(WARN)
    } else {
        // the Backpack is no receiver: only what gives a picture counts
        let runs = if place == Place::Receivers { h.receives().is_some() } else { on().next().is_some() };
        runs.then_some(ON)
    }
}

/// What such a dot means, for who cannot tell the colours apart: these two have a shape of their own, too
pub(crate) fn sign(color: u32) -> Option<&'static str> {
    match color {
        WARN => Some("Warning"),
        BAD => Some("Fault"),
        _ => None,
    }
}

/// Around (`x`, `y`): a triangle for a warning, a cross for a fault, else a dot
fn draw_dot(c: &mut impl Canvas, x: i32, y: i32, color: u32) {
    match color {
        WARN => (0..9).for_each(|i| c.rect(x - 1 - i, y - 10 + 2 * i, 2 + 2 * i, 2, 0, color)),
        BAD => (0..16).for_each(|i| [i, 15 - i].into_iter().for_each(|at| c.rect(x - 10 + at, y - 8 + i, 5, 1, 0, color))),
        _ => c.rect(x - 8, y - 8, 16, 16, 8, color),
    }
}

pub fn draw(c: &mut impl Canvas, h: &Home, nav: &Nav) {
    if !is_one(nav) {
        return;
    }
    let all = of(h);
    let now = place_in(&all, nav);
    kit::text(c, Font::Title, X, 76, W, "Settings", DIM);
    for (i, (name, place, at)) in all.iter().enumerate() {
        let (b, is_now) = (area(X, TOP + i as i32 * STEP, W, STEP - GAP), Some(i) == now);
        // over a picture each has a ground of its own
        if is_now || nav.over {
            kit::tile(c, b, theme::RADIUS, is_now && nav.rail);
        }
        if is_now && !nav.rail {
            c.rect(b.x, b.y + 14, 6, b.h - 28, 3, ACCENT);
        }
        let (font, color) = if is_now { (Font::Strong, TEXT) } else { (Font::Body, DIM) };
        kit::left(c, font, b, 28, name, color);
        kit::spot(c, b, spots::SECTIONS, i, name);
        if let Some(color) = dot(h, *place, *at) {
            draw_dot(c, b.x + b.w - 34, b.y + b.h / 2, color);
        }
    }
}

/// The nth of the list, as it is shown
pub fn nth(h: &Home, i: usize) -> Option<(Place, usize)> {
    of(h).get(i).map(|(_, place, at)| (*place, *at))
}

/// On the list of sections: to its ends, not around them
pub fn goes_on(h: &Home, nav: &Nav, key: Key) -> bool {
    let all = of(h);
    match (place_in(&all, nav), key) {
        (Some(now), Key::Up) => now > 0,
        (Some(now), Key::Down) => now + 1 < all.len(),
        _ => false,
    }
}

/// `None`: the key is the page's own. `fresh`: the first one since the list
pub fn key(h: &Home, nav: &mut Nav, row: Option<&Row>, fresh: bool, key: Key) -> Option<Vec<Wish>> {
    if !is_one(nav) {
        return None;
    }
    if nav.rail {
        let all = of(h);
        let (n, now) = (all.len(), place_in(&all, nav).unwrap_or(0));
        let to = |i: usize| vec![Wish::Section(all[i % n].1, all[i % n].2)];
        return Some(match key {
            // at the upper edge: from there Up opens the panel (top_panel.rs)
            Key::Up if now == 0 => vec![],
            Key::Up => to(now - 1),
            Key::Down => to(now + 1),
            Key::Right | Key::Ok => {
                (nav.rail, nav.fresh) = (false, true);
                vec![]
            }
            Key::Back => {
                (nav.depth, nav.rail) = (nav.base, false);
                vec![Wish::Leave]
            }
            _ => vec![],
        });
    }
    let to_list = match key {
        // opened from a row: back to it
        Key::Back => nav.depth <= nav.base,
        Key::Left => fresh || !row.is_some_and(|r| r.turns),
        _ => false,
    };
    to_list.then(|| {
        (nav.rail, nav.sel) = (true, 0);
        vec![]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::Area;
    use crate::services::{Service, Services};
    use crate::testing::Shapes;

    /// Also for who cannot tell the colours apart
    #[test]
    fn a_warning_and_a_fault_have_a_shape_of_their_own() {
        // of Network
        let top = TOP + 2 * STEP;
        let [good, warning, fault] = [(Phase::On, ON), (Phase::Waiting, WARN), (Phase::Failed, BAD)].map(|(phase, color)| {
            let list = vec![Service { id: "network".into(), phase, ..Service::default() }];
            let h = Home { services: Services { list, seen: true, there: true, login: None }, ..Home::default() };
            let mut c = Shapes::default();
            draw(&mut c, &h, &Nav { place: Place::Status, rail: true, ..Nav::default() });
            let beside = |b: &Area| (top..top + STEP).contains(&b.y) && b.x > X + W / 2;
            c.grounds.into_iter().filter(|(b, is)| *is == color && beside(b)).map(|(b, _)| b).collect::<Vec<_>>()
        });
        assert_eq!(good, [area(X + W - 42, top + (STEP - GAP) / 2 - 8, 16, 16)]);
        assert!(!warning.is_empty() && !fault.is_empty() && warning != fault && warning != good && fault != good, "{warning:?} {fault:?}");
        // each around the middle of the dot, and hardly larger
        let middle = (X + W - 34, top + (STEP - GAP) / 2);
        for b in warning.iter().chain(&fault) {
            assert!(b.x >= middle.0 - 11 && b.x + b.w <= middle.0 + 11 && b.y >= middle.1 - 11 && b.y + b.h <= middle.1 + 11, "{b:?}");
        }
    }
}
