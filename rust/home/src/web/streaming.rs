//! For the page "Streaming": the rows of Sharing, of the TVs, of the PC program and of the web page itself, found by their service and changed with one press. What the user has set
//! stays in one place: these are the same rows, with the same rules, as in Settings.

use super::*;
use crate::services::TV;
use crate::streaming_page::PAGES;

/// Of a TV's rows, those that are for pressing
const TVS: &str = "tv:";
const STOP: &str = "stop";

/// The page of one of them. `None`: it is not in this package
pub fn page_of(h: &Home, id: &str) -> Option<(Place, usize)> {
    let at = h.services.list.iter().position(|s| s.id == id && PAGES.contains(&id))?;
    Some((Place::Service, at))
}

/// Which TV shows the picture is chosen by who has logged in, or is on the cable. A guest of a trusted network types the password each time
pub(super) fn is_closed(h: &Home, place: Place, at: usize) -> bool {
    h.is_guest && service(h, place, at).is_some_and(|s| s.id == TV)
}

/// Whether a browser may press this row of the TVs
pub(super) fn is_tv(s: &Service, row: &str) -> bool {
    s.id == TV && (row == STOP || row.starts_with(TVS)) && !crate::service_page::press_word(Some(s), row).is_empty()
}

/// What its button says
pub(super) fn tv_word(row: &str) -> Option<&'static str> {
    match row {
        STOP => Some("Stop"),
        _ => row.starts_with(TVS).then_some("Select"),
    }
}

/// One of the values at once, not the next one. What a press on the row would do decides, as for all others
pub fn chosen(h: &Home, may: May, place: Place, at: usize, seen: Seen, to: &str) -> Result<Vec<Wish>, &'static str> {
    let page = page(h, place, at);
    let row = page.rows.iter().find(|r| r.id == seen.id).ok_or(CHANGED)?;
    let (_, to) = pages::choices(h, place, at, row).into_iter().find(|(said, _)| said == to).ok_or("No such choice")?;
    let mut all = wishes(h, may, place, at, seen, Key::Right).or_else(|_| wishes(h, may, place, at, seen, Key::Left))?;
    match &mut all[..] {
        [Wish::Ask { what: "set", b, .. }] => *b = to,
        [Wish::Set(_, set)] if set.len() == 1 => set[0].1 = to,
        _ => return Err(CHANGED),
    }
    Ok(all)
}

#[cfg(test)]
#[path = "streaming_tests.rs"]
mod tests;
