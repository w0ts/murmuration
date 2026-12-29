//! What is on the screen.

use std::mem::take;

use home_pages::clearing::Shown;
use home_pages::dji_page;
use home_pages::first::{self, CRAFT_SHOWN};
use home_pages::home::{Dji, Home, Nav, Place, Receiver, Scan, Search};
use home_pages::panel::Over;
use home_pages::recordings::{Card, Making};
use home_pages::settings::has_drone;
use home_pages::spots::Spot;
use home_pages::{back, grid, kit, list, run_page};
use home_ui::{tg, Canvas};

use crate::receiver::wall;
use crate::App;

/// A row as the pages count them
pub(crate) fn row(sel: i32) -> usize {
    usize::try_from(sel).unwrap_or(0)
}

impl App {
    pub(crate) fn nav(&self) -> Nav {
        Nav {
            place: self.place,
            at: self.at,
            sel: row(self.sel),
            held: self.held,
            rail: self.rail,
            fresh: self.fresh,
            over: self.is_over_picture(),
            depth: self.trail.len() as i32,
            base: self.base as i32,
        }
    }

    pub(crate) fn set_nav(&mut self, nav: &Nav) {
        (self.sel, self.held, self.rail, self.fresh) = (nav.sel as i32, nav.held, nav.rail, nav.fresh);
        self.trail.truncate(row(nav.depth));
    }

    /// These files are read when their page is seen
    pub(crate) fn read_ahead(&mut self) {
        match self.place {
            // what was in it has gone, or it is where Back went: an empty page is never shown
            Place::Drone if !has_drone(&self.parts, &self.core.now) => self.section(Place::Receivers, 0),
            Place::Clip => drop(self.recordings.movie(&self.places.card, self.at)),
            Place::Group | Place::Osd => self.given = self.given_now(),
            Place::Picture => self.photos.only(self.craft.and_then(|i| self.fleet.crafts.get(i)).into_iter()),
            _ => {}
        }
    }

    /// Lends a page all that it may know. What is large goes there and comes back, and is not copied
    pub(crate) fn with_home<T>(&mut self, then: impl FnOnce(&Home) -> T) -> T {
        let (mut then, mut said) = (Some(then), None);
        self.lend_home(&mut |h| said = then.take().map(|then| then(h)));
        said.expect("lend_home calls it once")
    }

    /// Once for all of the callers: it is large, and would be in the program for each of them
    fn lend_home(&mut self, then: &mut dyn FnMut(&Home)) {
        let cable_card = self.cable_card();
        let r = &self.recordings;
        let shows_card = self.web.lists || matches!(self.place, Place::Home | Place::Clips | Place::Clip | Place::ClipDelete);
        let clips = if shows_card { &*r.clips.list } else { &[] };
        let pictures = r.album.as_ref().map(|a| a.of(clips)).unwrap_or_default();
        let movies = r.movies.borrow();
        let making = r.making.goes_on().then(|| Making {
            of: &r.making.of,
            percent: r.making.percent,
            left: r.making.left,
            waits: r.making.waits(),
            ends: r.making.ends(),
        });
        let card = if shows_card {
            Card {
                folder: &self.places.card,
                clips,
                total: r.clips.total,
                movies: &movies,
                by: Some(&r.by),
                favourites: Some(&r.favourites),
                making,
                no_maker: !self.parts.installed(home_pages::making::PART),
                pictures: &pictures,
                waits: r.album.as_ref().and_then(|a| a.waits()),
                previews: r.album.as_ref().map_or(std::path::Path::new(""), |a| a.folder()),
            }
        } else {
            Card::default()
        };
        let runs = self.is_running();
        let adds = matches!(self.place, Place::New | Place::Add | Place::Current);
        let armed = adds && (self.says_armed() || self.receive.dji.armed == Some(true));
        let (calls, is_toured) = (self.calls.lend(), self.here.is_wanted());
        let (s, x) = (&self.search, &mut self.receive);
        let home = Home {
            search: Search {
                able: s.is_able(),
                possible: s.is_possible(&self.fleet.crafts),
                looking: x.doing == home_pages::receive::Doing::Looking,
                heard: s.heard,
            },
            receiver: Receiver {
                running: runs.then(|| x.running.clone()),
                scanning: x.doing == home_pages::receive::Doing::Scanning,
                stopping: x.still_ends(),
                quiet: x.is_quiet(),
                picture: x.said.picture,
                signal: x.said.signal,
            },
            scan: Scan { receiver: self.receiver, back: x.back.is_some(), levels: take(&mut x.levels), note: take(&mut x.note) },
            dji: x.dji.aircraft.clone(),
            dji_id: s.dji_id().into(),
            link: Dji { linked: x.dji.linked, signal: x.dji.signal, lost: x.lost_one() },
            parts: take(&mut self.parts),
            services: take(&mut self.core.now),
            fleet: take(&mut self.fleet),
            osd: self.osd,
            tones: self.bar.tones,
            own_look: self.bar.own,
            health: take(&mut self.health),
            readings: take(&mut self.readings),
            battery_left: self.meter.battery.minutes(),
            charging: self.battery.charging,
            battery: self.battery.percent,
            errors: take(&mut self.errors),
            logs: take(&mut self.logs),
            log: self.log.clone(),
            card,
            slot: r.slot,
            room: r.room,
            room_waits: self.room.waits(),
            room_why: self.room.why.short(),
            photos: take(&mut self.photos),
            camera: self.places.photo.is_some(),
            clearing: Shown::of(&r.favourites, r.not_cleared),
            cable_card,
            craft: self.craft,
            draft: self.draft.clone(),
            armed,
            ground: self.asked.why,
            given: take(&mut self.given),
            wall: wall(),
            calls: calls.shown,
            radios: calls.radios,
            new_key: calls.new_key,
            is_toured,
        };
        then(&home);
        (self.parts, self.core.now, self.fleet, self.health) = (home.parts, home.services, home.fleet, home.health);
        self.photos = home.photos;
        (self.readings, self.errors, self.logs, self.given) = (home.readings, home.errors, home.logs, home.given);
        (x.levels, x.note) = (home.scan.levels, home.scan.note);
    }

    fn draw_page(&mut self, c: &mut impl Canvas) -> Vec<Spot> {
        let mut sky = false;
        self.sky.under_page = false;
        let (over, room) = (self.is_over_picture(), self.room_ground());
        if over {
            self.draw_over(c);
        } else if let Some(ground) = room {
            kit::see_through(c, ground);
        } else if self.frame.is_none() && !matches!(self.place, Place::Stop | Place::DjiAsk | Place::VtxAsk) {
            sky = !self.page_is_opaque() && self.draw_background(c);
            if !sky {
                kit::clear(c);
            }
        }
        let bare = room.is_some() && !over;
        let c = &mut Over { tint: self.tint(), bare, sky, ..Over::new(c, over || room.is_some()) };
        let sel = self.sel;
        match self.place {
            Place::Bar => {
                if self.frame.is_none() {
                    self.draw_run(c);
                }
                self.draw_bar(c);
            }
            Place::Starting | Place::Live | Place::Failed | Place::Ground => self.draw_run(c),
            Place::Play => {
                if self.frame.is_none() {
                    run_page::picture(c);
                }
                let alone = self.frame.is_some();
                self.playing(false, |play, a| play.draw(c, a, alone));
            }
            Place::Hold => {
                if self.frame.is_none() {
                    self.draw_run(c);
                }
                self.draw_hold(c);
            }
            Place::Stop => self.receive.stop_ask_draw(c, sel),
            Place::DjiAsk => self.receive.dji_ask_draw(c, sel),
            Place::VtxAsk => self.vtx_ask_draw(c),
            Place::PlayAsk => self.playing(false, |play, a| play.draw_ask(c, a)),
            Place::Name => self.typing.draw(c),
            Place::Channel => self.with_home(|h| grid::draw(c, h, usize::try_from(sel).ok())),
            Place::Clips => self.draw_gallery(c),
            Place::Crop => self.draw_crop(c),
            Place::Dji => {
                let (sel, notice) = (sel.max(0) as usize, self.notice.clone());
                self.photos.only(dji_page::shown(&self.fleet.crafts, sel));
                self.with_home(|h| dji_page::draw(c, h, sel, &notice));
            }
            Place::DjiPair => self.with_home(|h| dji_page::draw_pair(c, h, sel.max(0) as usize)),
            Place::Home => {
                let (was, fills, notice) = (self.focus, self.tile_fills(), self.notice.clone());
                self.focus = self.with_home(|h| was.fits(h));
                let focus = self.focus;
                self.photos.only(self.fleet.crafts.iter().skip(focus.first).take(CRAFT_SHOWN));
                self.with_home(|h| first::draw(c, h, focus, &notice, fills));
                self.draw_hold(c);
            }
            _ => {
                self.read_ahead();
                let (mut nav, notice) = (self.nav(), self.notice.clone());
                self.with_home(|h| list::draw(c, h, &mut nav, &notice));
                self.set_nav(&nav);
            }
        }
        self.buttons = std::mem::take(&mut c.buttons);
        std::mem::take(&mut c.spots)
    }

    fn draw_hold(&self, c: &mut impl Canvas) {
        if let Some(part) = self.backs.hold.part(self.now, self.hold_takes()) {
            back::draw(c, self.receive.stoppable().source.about().name, part, self.frame.is_some());
        }
    }

    fn draw_run(&mut self, c: &mut impl Canvas) {
        let sel = self.sel;
        self.turn(|r, _, t, _| run_page::draw(c, r, t, sel));
    }

    fn draw_question(&mut self, c: &mut impl Canvas) {
        self.turn(|r, s, t, _| s.draw(c, &t.fleet.crafts, &r.dji.aircraft));
    }

    pub(crate) fn draw(&mut self) {
        self.secret_step();
        let Some(mut screen) = self.screen.take() else { return };
        let spots = self.draw_page(screen.canvas());
        if self.search.is_open() {
            self.draw_question(screen.canvas());
            // it lies over them
            self.buttons.clear();
        }
        self.draw_birds(screen.canvas());
        screen.present();
        self.screen = Some(screen);
        // what is seen now, and not before
        self.spots_step(Some(spots));
        // not only after the wait for a key: what is soft belongs to this page
        self.blur_step();
        self.dirty = false;
        if !std::mem::replace(&mut self.drew, true) {
            tg::log('I', "first picture"); // to measure the start with
        }
    }
}
