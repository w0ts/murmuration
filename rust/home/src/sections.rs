//! Settings: at the left a list of sections, right of it the page of the one that is chosen, live.
//!
//! - on the list: Up, Down: another section, shown at once. Right, OK: into it. Back: where Settings was opened
//! - in a section: Up, Down: the rows. Left, Right: change the row that has ‹ › around its value; from every other row Left
//!   goes to the list. Back: to the list, always. Left as the first key in a section goes to the list from any row

use home_ui::{Canvas, Font, Key};

use crate::home::{Home, Nav, Place, Wish};
use crate::kit::{self, area, ACCENT, BAD, DIM, ON, TEXT, WARN};
use crate::rows::{Page, Row};
use crate::services::Phase;
use crate::settings::{has_drone, page_of};
use crate::spots;
use crate::{status, theme};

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

type Section = (&'static str, Place, usize);

const SECTIONS: [Section; 7] = [
    ("Status", Place::Status, 0),
    ("Receivers", Place::Receivers, 0),
    ("Network", Place::Sharing, 0),
    ("Recordings", Place::Group, 2),
    ("Drone Setup", Place::Drone, 0),
    ("General", Place::General, 0),
    ("Power", Place::Power, 0),
];

/// `drone`: there is something for that page (settings::has_drone)
pub(crate) fn all(drone: bool) -> Vec<Section> {
    SECTIONS.into_iter().filter(|(_, p, _)| drone || *p != Place::Drone).collect()
}

pub(crate) fn of(h: &Home) -> Vec<Section> {
    all(has_drone(&h.parts, &h.services))
}

/// Of these only one is a section, the others are pages below a row
fn is_one_of_many(place: Place) -> bool {
    place == Place::Group
}

fn place_in(all: &[Section], nav: &Nav) -> Option<usize> {
    all.iter().position(|(_, p, a)| *p == nav.place && (!is_one_of_many(nav.place) || *a == nav.at))
}

/// `None`: the page is not one of them
pub fn now(place: Place, at: usize) -> Option<usize> {
    SECTIONS.iter().position(|(_, p, a)| *p == place && (!is_one_of_many(place) || *a == at))
}

/// Its rows right of the list, and what the buttons do. `press`: what a press on the row in focus does (press_word.rs)
pub(crate) fn put(page: &mut Page, nav: &Nav, press: &str) {
    let turns = page.rows.get(nav.sel).is_some_and(|r| r.turns);
    let press = if press.is_empty() { String::new() } else { format!("Press: {press}. ") };
    if now(nav.place, nav.at).is_none() {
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
pub(crate) fn dot(h: &Home, place: Place) -> Option<u32> {
    match place {
        Place::Status => Some(status::color(h)),
        Place::Receivers | Place::Sharing | Place::Drone => {
            let on = || h.services.list.iter().filter(|s| s.phase != Phase::Off && page_of(s) == place);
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
        _ => None,
    }
}

pub fn draw(c: &mut impl Canvas, h: &Home, nav: &Nav) {
    if now(nav.place, nav.at).is_none() {
        return;
    }
    let all = of(h);
    let now = place_in(&all, nav);
    kit::text(c, Font::Title, X, 76, W, "Settings", DIM);
    for (i, (name, place, _)) in all.iter().enumerate() {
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
        if let Some(color) = dot(h, *place) {
            c.rect(b.x + b.w - 42, b.y + b.h / 2 - 8, 16, 16, 8, color);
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
    now(nav.place, nav.at)?;
    if nav.rail {
        let all = of(h);
        let (n, now) = (all.len(), place_in(&all, nav).unwrap_or(0));
        let to = |i: usize| vec![Wish::Section(all[i % n].1, all[i % n].2)];
        return Some(match key {
            Key::Up => to(now + n - 1),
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
