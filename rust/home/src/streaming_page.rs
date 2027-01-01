//! "Streaming", in Settings and on the web page: all about what is shared, from one place. It is the page of the service "Sharing", with who
//! watches now, as the web page's program tells it, and a row to each other service that shows a picture of the goggles elsewhere. Those
//! have no row in Network then.

use crate::downloads;
use crate::home::{Home, Place, Wish};
use crate::rows::{Page, Row};
use crate::service_page;
use crate::services::{Service, ServiceRow, Services, BROWSER, PC, SHARE, TV};

/// Its name, here and on the web page
pub const TITLE: &str = "Streaming";
/// Of these it is made. The web page asks for each of them by its name
pub const PAGES: [&str; 4] = [SHARE, TV, PC, BROWSER];
/// Rows to the others, behind Sharing's own
const DOOR: i32 = 400;
/// Who watches
const WATCHES: i32 = 1000;

/// So the web page's program calls its rows for this page (os/plugins/airdrop/src/streams.rs)
const VIEWER: &str = "viewer.";
const STATE: &str = "state-";
const NO_PASSWORD: &str = "Wi-Fi: Password needed. Settings, General, Device";

/// Said here, not on the web page's own page
pub fn is_told(row: &ServiceRow) -> bool {
    row.id.starts_with(VIEWER) || row.id.starts_with(STATE)
}

/// Whether it has its place on this page, and not in Network
pub fn has(services: &Services, s: &Service) -> bool {
    PAGES.contains(&&*s.id) && place(services).is_some()
}

/// `None`: nothing is shared in this package
pub fn place(services: &Services) -> Option<usize> {
    services.list.iter().position(|s| s.id == SHARE)
}

/// Whether it is this one
pub fn is_it(s: Option<&Service>) -> bool {
    s.is_some_and(|s| s.id == SHARE)
}

fn told<'a>(h: &'a Home) -> impl Iterator<Item = &'a ServiceRow> {
    h.services.list.iter().filter(|s| s.id == BROWSER).flat_map(|s| &s.rows)
}

fn others<'a>(h: &'a Home) -> impl Iterator<Item = (usize, &'a Service)> {
    h.services.list.iter().enumerate().filter(|(_, s)| s.id != SHARE && PAGES.contains(&&*s.id))
}

fn viewers<'a>(h: &'a Home) -> impl Iterator<Item = (i32, &'a ServiceRow)> {
    told(h).filter_map(|r| Some((WATCHES + r.id.strip_prefix(VIEWER)?.parse::<i32>().ok()? % (i32::MAX - WATCHES), r)))
}

/// What Sharing's own page has not
pub fn complete<'a>(h: &'a Home, s: Option<&'a Service>, page: &mut Page<'a>) {
    page.title = TITLE.into();
    if h.services.login.as_ref().is_some_and(|l| !l.has_password) {
        page.note = NO_PASSWORD.into();
    }
    for r in told(h) {
        let Some(picture) = r.id.strip_prefix(STATE) else { continue };
        let row = s.and_then(|s| service_page::row_of(s, picture));
        if let Some(row) = page.rows.iter_mut().find(|own| Some(own.id) == row) {
            row.state = (&*r.state).into();
        }
    }
    page.rows.extend(viewers(h).map(|(id, r)| Row::new(id, &r.label).state(&r.state).value(&r.value)));
    page.rows.extend(others(h).map(|(i, s)| Row::new(DOOR + i as i32, &s.name).help(&s.help).state(s.about()).value(s.word()).color(s.color())));
    if let Some((i, _)) = others(h).find(|(_, s)| s.id == BROWSER) {
        downloads::warn(h, page, DOOR + i as i32);
    }
}

/// Whether this row is one who watches
pub(crate) fn is_viewer(id: i32) -> bool {
    id >= WATCHES
}

/// Where the joystick goes when the one it was on is gone: not onto the next one, whom a second press would end
pub(crate) fn behind_viewers(page: &Page) -> Option<usize> {
    page.rows.iter().position(|r| (DOOR..WATCHES).contains(&r.id))
}

/// `None`: the row is Sharing's own
pub fn press(h: &Home, id: i32, is_ok: bool) -> Option<Vec<Wish>> {
    if id < DOOR {
        return None;
    }
    let door = || others(h).find(|(i, _)| DOOR + *i as i32 == id).map(|(i, _)| Wish::Enter(Place::Service, i));
    let end = || viewers(h).find(|(row, _)| *row == id).map(|(_, r)| Wish::Unwatch(r.id.clone()));
    let wish = if id < WATCHES { door() } else { end() };
    Some(wish.filter(|_| is_ok).into_iter().collect())
}

#[cfg(test)]
#[path = "streaming_page_tests.rs"]
mod tests;
