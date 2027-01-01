//! The mouse on the goggles' picture in a browser (home_pages::spots): the joystick goes to what it points at, and is pressed there. A
//! press is dropped when that is no longer the page which the browser had in its picture.
//!
//! `run/home/shown` has that page's number. The web server (os/plugins/airdrop) sends it along with the picture.

use std::fs;

use home_pages::home::{Place, Wish};
use home_pages::remote::Point;
use home_pages::spots::{Seen, Spot, SECTIONS, SETTING};
use home_pages::{bar, first, gallery, list, sections};
use home_ui::tg;

use crate::App;

impl App {
    /// After each picture, and every round. `drawn`: what is on it
    pub(crate) fn spots_step(&mut self, drawn: Option<Vec<Spot>>) {
        let is_open = self.screen.is_some() && !self.is_covered_page();
        let asks = list::service_asks(&self.core.now, self.place, self.at);
        self.spots.say(Seen { place: self.place, at: self.at, is_open, asks }, drawn, self.now);
        let page = self.spots.page();
        self.remote_goes_on(page);
        if page == self.page_said {
            return;
        }
        let path = self.places.root.join("run/home/shown");
        let half = path.with_extension("new");
        // when it cannot be written, the browser has the old number, and nothing is pressed
        if let Err(why) = fs::write(&half, page.to_string()).and_then(|()| fs::rename(&half, &path)) {
            if self.page_said >= 0 {
                tg::log('W', &format!("run/home/shown: {why}"));
            }
            self.page_said = -1;
            return;
        }
        self.page_said = page;
    }

    /// Whether the joystick may be pressed now: it is on what the mouse points at, or nobody knows what lies there
    pub(crate) fn point_at(&mut self, p: Point) -> bool {
        if p.page != self.spots.page() {
            return false;
        }
        if self.screen.is_none() || self.place == Place::Play {
            // a receiver's picture, or a recording: it is one button
            return true;
        }
        self.spots.under(p.x, p.y).is_some_and(|spot| self.focus_on(spot))
    }

    fn focus_on(&mut self, spot: Spot) -> bool {
        self.dirty = true;
        if let Some(panel) = &mut self.top.panel {
            panel.point(spot.at);
            return true;
        }
        match self.place {
            Place::Home => {
                let mut focus = self.focus;
                let is_there = self.with_home(|h| first::point(h, &mut focus, spot.line, spot.at));
                self.focus = focus;
                return is_there;
            }
            Place::Bar => bar::point(&mut self.bar, spot.at),
            Place::Name => self.typing.at = spot.at,
            _ if spot.line == SECTIONS => {
                let Some((place, at)) = self.with_home(|h| sections::nth(h, spot.at)) else { return false };
                if (place, at) != (self.place, self.at) {
                    self.grant(Wish::Section(place, at));
                }
                // a press goes from the list into its page
                self.rail = true;
            }
            _ if spot.line == SETTING => self.sel = gallery::SETTING,
            _ => (self.sel, self.held, self.rail) = (i32::try_from(spot.at).unwrap_or(0), None, false),
        }
        true
    }
}
