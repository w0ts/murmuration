//! What is alone on its page stands on the page above. A page of Settings that can hold
//! one row only is not there: its row stands where the page's own row was, under the id of that row. One that holds nothing has no row.
//!
//! It counts what a page can hold on these goggles, not what it shows now: with a row that only waits for another setting or for the core
//! (`Page::waits`) a page stays a page, so that nothing moves below the joystick.

use home_ui::Key;

use super::{plain_page, plain_press};
use crate::afresh::is_told;
use crate::home::{Home, Nav, Place, Wish};
use crate::rows::{Page, Row};
use crate::sections::{self, Spot};

/// Pages below pages, at most
const DEEP: usize = 4;
/// Of a row that has the name of its plugin before its own
const LETTERS: usize = 40;

/// More than a list of settings, so they stay whatever they hold: a state with live rows, a picture behind the page, a text, a log,
/// a list of what the user has made, an action list, and each question
fn is_more(place: Place) -> bool {
    use Place::{
        About, Add, Afresh, Background, Clip, ClipDelete, Craft, Current, Delete, Log, Logs, New, Picture, Power, Radio, RadioDelete, RadioKey, RegionAsk,
        Service, Status, Sure, Tile,
    };
    // the last: no page of rows at all, as the keyboard
    let is_list = Place::list(place as i32).is_some();
    !is_list
        || matches!(
            place,
            Service
                | Background
                | Status
                | About
                | Logs
                | Log
                | Power
                | Sure
                | Clip
                | ClipDelete
                | Add
                | New
                | Current
                | Craft
                | Delete
                | Picture
                | Tile
                | Radio
                | RadioDelete
                | RadioKey
                | RegionAsk
                | Afresh
        )
}

fn nav((place, at): Spot) -> Nav {
    Nav { place, at, ..Nav::default() }
}

/// The page that OK on this row opens
fn door(h: &Home, spot: Spot, id: i32) -> Option<Spot> {
    match plain_press(h, &nav(spot), id, Key::Ok)[..] {
        [Wish::Enter(place, at)] => Some((place, at)),
        [Wish::OpenPart(i)] => Some((Place::Part, i)),
        _ => None,
    }
}

/// A row, and where it is made
struct Found<'a> {
    row: Row<'a>,
    from: Spot,
    id: i32,
}

enum Holds<'a> {
    Nothing,
    One(Box<Found<'a>>),
    More,
}

/// The first `most` rows of a page, with the only ones of the pages below it
fn rows<'a>(h: &'a Home, spot: Spot, plain: Vec<Row<'a>>, deep: usize, most: usize) -> Vec<Found<'a>> {
    let found = plain.into_iter().filter_map(|row| {
        let id = row.id;
        match door(h, spot, id).map(|below| holds(h, below, deep)) {
            Some(Holds::Nothing) => None,
            Some(Holds::One(one)) => Some(Found { row: Row { id, ..one.row }, ..*one }),
            Some(Holds::More) | None => Some(Found { row, from: spot, id }),
        }
    });
    found.take(most).collect()
}

fn holds<'a>(h: &'a Home, spot: Spot, deep: usize) -> Holds<'a> {
    // what a page has to say of its file is on the page itself
    if is_more(spot.0) || deep == 0 || is_told(h, &nav(spot)) {
        return Holds::More;
    }
    let page = plain_page(h, &nav(spot));
    if page.waits {
        return Holds::More;
    }
    let mut all = rows(h, spot, page.rows, deep - 1, 2);
    match (all.pop(), all.is_empty()) {
        (None, _) => Holds::Nothing,
        (Some(one), true) => Holds::One(Box::new(Found { row: alone(spot.0, &page.title, &page.note, one.row), ..one })),
        _ => Holds::More,
    }
}

/// The row without its page's title above it. The rows of our own pages say what they are; a plugin's need its name
fn alone<'a>(place: Place, title: &str, note: &str, row: Row<'a>) -> Row<'a> {
    let label = row.label.as_deref().unwrap_or_default();
    let named = format!("{title}: {label}");
    let says_it = label.to_lowercase().contains(&title.to_lowercase());
    let row = if place != Place::Part || says_it || named.chars().count() > LETTERS { row } else { Row { label: Some(named.into()), ..row } };
    if row.state.is_empty() {
        row.state(note.to_owned())
    } else {
        row
    }
}

pub(crate) fn page<'a>(h: &'a Home, nav: &Nav) -> Page<'a> {
    let mut page = plain_page(h, nav);
    if !is_more(nav.place) {
        let plain = std::mem::take(&mut page.rows);
        page.rows = rows(h, (nav.place, nav.at), plain, DEEP, usize::MAX).into_iter().map(|f| f.row).collect();
    }
    page
}

pub(crate) fn press(h: &Home, nav: &Nav, id: i32, key: Key) -> Vec<Wish> {
    let below = if is_more(nav.place) { None } else { door(h, (nav.place, nav.at), id) };
    match below.map(|below| holds(h, below, DEEP)) {
        Some(Holds::One(one)) => plain_press(h, &Nav { place: one.from.0, at: one.from.1, ..nav.clone() }, one.id, key),
        _ => plain_press(h, nav, id, key),
    }
}

/// The page that is all that a section has, and its name: it is the section then
pub(crate) fn only_page(h: &Home, section: Spot) -> Option<(String, Spot)> {
    let Holds::One(one) = holds(h, section, DEEP) else { return None };
    let to = door(h, one.from, one.id).filter(|to| sections::can_be(to.0))?;
    Some((one.row.label.unwrap_or_default().into_owned(), to))
}

/// For a link to a page that is not there: the page that has its row, and which one. `None`: it is there
pub fn stands(h: &Home, to: Spot) -> Option<(Spot, Option<i32>)> {
    if is_more(to.0) || !matches!(holds(h, to, DEEP), Holds::One(_) | Holds::Nothing) {
        return None;
    }
    sections::PLACES.into_iter().find_map(|section| find(h, section, to, DEEP))
}

fn find(h: &Home, spot: Spot, to: Spot, deep: usize) -> Option<(Spot, Option<i32>)> {
    if is_more(spot.0) || deep == 0 {
        return None;
    }
    plain_page(h, &nav(spot)).rows.iter().find_map(|row| {
        let below = door(h, spot, row.id)?;
        let is_there = matches!(holds(h, below, DEEP), Holds::More);
        if below == to {
            return Some((spot, (!matches!(holds(h, below, DEEP), Holds::Nothing)).then_some(row.id)));
        }
        find(h, below, to, deep - 1).map(|found| if is_there { found } else { (spot, Some(row.id)) })
    })
}
