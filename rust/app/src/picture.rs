//! What is on the screen.

use std::mem::take;

use home_pages::clearing::Shown;
use home_pages::dji_page;
use home_pages::first;
use home_pages::home::{Dji, Home, Nav, Place, Receiver, Scan, Search};
use home_pages::panel::Over;
use home_pages::recordings::{Card, Making};
use home_pages::sections;
use home_pages::slot::Is;
use home_pages::spots::Spot;
use home_pages::{back, grid, kit, list, run_page, status};
use home_ui::{redraw, tg, Canvas};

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
            root: self.root,
        }
    }

    pub(crate) fn set_nav(&mut self, nav: &Nav) {
        (self.sel, self.held, self.rail, self.fresh) = (nav.sel as i32, nav.held, nav.rail, nav.fresh);
        self.trail.truncate(row(nav.depth));
    }

    /// These files are read when their page is seen
    pub(crate) fn read_ahead(&mut self) {
        if matches!(self.place, Place::Drone | Place::Sharing | Place::Service | Place::Part) {
            // what was in it has gone, or it is where Back went: an empty page is never shown
            let nav = self.nav();
            if let Some((place, at)) = self.with_home(|h| sections::moved(h, &nav)) {
                self.section(place, at);
            }
        }
        match self.place {
            Place::Status => self.on_status = self.with_home(status::shown),
            Place::Picture => self.photos.only(self.craft.and_then(|i| self.fleet.crafts.get(i)).into_iter()),
            Place::Clip => drop(self.recordings.movie(&self.places.card, self.at)),
            Place::Group | Place::Osd | Place::General => self.given = self.given_now(),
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
        let uncovered = self.uncovered().map(str::to_string);
        let r = &self.recordings;
        let shows_card = self.web.lists || matches!(self.place, Place::Home | Place::Clips | Place::Clip | Place::ClipDelete);
        let clips = if shows_card { &*r.clips.list } else { &[] };
        let pictures = r.album.as_ref().map(|a| a.of(clips)).unwrap_or_default();
        let movies = r.movies.borrow();
        // an empty list says something only when it is known what is in the slot
        let is_listed = !r.clips.list.is_empty() || matches!(r.slot.is, Is::Ready | Is::Missing);
        // on a full card the oldest are not in the list, and nobody has looked at those
        let is_all = r.clips.total <= r.clips.list.len();
        let no_positions = is_listed && is_all && r.positions.none_in(&r.clips.list);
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
                no_positions,
            }
        } else {
            Card { no_positions, ..Card::default() }
        };
        let (runs, busy) = (self.is_running(), self.is_busy());
        let adds = matches!(self.place, Place::New | Place::Add | Place::Current);
        let armed = adds && !self.is_of_the_known() && (self.says_armed() || self.receive.dji.armed == Some(true));
        let osd = self.osd_now();
        let files = self.files_now();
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
                busy,
                quiet: x.is_quiet(),
                goes_on: x.goes_on(),
                picture: x.said.picture,
                signal: x.said.signal,
            },
            found: self.all_drones.found(&self.fleet, &self.parts),
            scan: Scan { receiver: self.receiver, back: x.back.is_some(), levels: take(&mut x.levels), note: take(&mut x.note) },
            dji: x.dji.aircraft.clone(),
            dji_id: s.dji_id().into(),
            link: Dji { linked: x.dji.linked, signal: x.dji.signal, lost: x.lost_armed() },
            parts: take(&mut self.parts),
            plugins: take(&mut self.plugins),
            services: take(&mut self.core.now),
            backpack: x.armed.backpack,
            fleet: take(&mut self.fleet),
            files,
            osd,
            common_osd: self.osd,
            on: self.drone.on.clone(),
            band: self.drone.band.clone(),
            tones: self.bar.tones,
            own_look: self.bar.own,
            health: take(&mut self.health),
            readings: take(&mut self.readings),
            battery_left: self.meter.battery.minutes(),
            charging: self.battery.charging,
            battery: self.battery.percent,
            errors: take(&mut self.errors),
            on_status: take(&mut self.on_status),
            logs: take(&mut self.logs),
            log: self.log.clone(),
            card,
            slot: r.slot,
            room: r.room,
            room_waits: self.room.waits(),
            room_why: self.room.says_why(),
            room_starts: self.room.starts,
            rings: self.ring.of.clone(),
            ring_at: self.ring.at,
            photos: take(&mut self.photos),
            logos: self.logos.clone(),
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
            uncovered: uncovered.unwrap_or_default(),
            is_guest: self.web.is_for_guest,
        };
        then(&home);
        (self.parts, self.core.now, self.fleet, self.health) = (home.parts, home.services, home.fleet, home.health);
        self.photos = home.photos;
        self.plugins = home.plugins;
        (self.readings, self.errors, self.logs, self.given) = (home.readings, home.errors, home.logs, home.given);
        self.on_status = home.on_status;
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
            sky = !self.room_comes(true) && !self.page_is_opaque() && self.draw_background(c);
            if !sky {
                kit::clear(c);
            }
        }
        let bare = room.is_some() && !over;
        // all of these lie over a picture, or a question over one
        let panel = matches!(self.place, Place::Bar | Place::Hold | Place::Play | Place::Stop | Place::DjiAsk | Place::VtxAsk);
        let soft = self.soft_background().filter(|_| sky);
        let c = &mut Over { tint: self.tint(), bare, sky, soft, ..Over::new(c, over || panel || room.is_some()) };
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
            Place::Stop => self.receive.stop_ask_draw(c, sel, self.receive.why_it_asks(self.says_armed(), self.now)),
            Place::DjiAsk => self.receive.dji_ask_draw(c, sel),
            Place::VtxAsk => self.vtx_ask_draw(c),
            Place::PlayAsk => self.playing(false, |play, a| play.draw_ask(c, a)),
            Place::Name => self.typing.draw(c),
            Place::Channel => self.with_home(|h| grid::draw(c, h, usize::try_from(sel).ok())),
            Place::Clips => self.draw_gallery(c),
            Place::Crop => self.draw_crop(c),
            Place::Shoot => self.draw_shoot(c),
            Place::Dji => {
                let (sel, notice) = (sel.max(0) as usize, self.notice.clone());
                self.photos.only(dji_page::shown(&self.fleet.crafts, sel));
                self.with_home(|h| dji_page::draw(c, h, sel, &notice));
            }
            Place::DjiPair => self.with_home(|h| dji_page::draw_pair(c, h, sel.max(0) as usize)),
            Place::Home => {
                let (was, notice) = (self.focus, self.notice.clone());
                self.focus = self.with_home(|h| was.fits(h));
                let (focus, held) = (self.focus, self.held_on_home());
                let seen = self.with_home(|h| h.drones());
                self.photos.only(seen.iter().skip(focus.first).take(first::CRAFT_SHOWN).filter_map(|i| self.fleet.crafts.get(*i)));
                self.with_home(|h| first::draw(c, h, focus, &notice, held));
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
            back::draw(c, self.receive.stoppable().receiver(), part, self.frame.is_some());
        }
    }

    fn draw_run(&mut self, c: &mut impl Canvas) {
        let sel = self.sel;
        self.turn(|r, _, t, _| run_page::draw(c, r, t, sel));
    }

    fn draw_question(&mut self, c: &mut impl Canvas) {
        self.turn(|r, s, t, _| s.draw(c, &t.fleet.crafts, &r.dji.aircraft));
    }

    /// The page, and the question over it
    pub(crate) fn draw_all(&mut self, c: &mut impl Canvas) -> Vec<Spot> {
        let mut spots = self.draw_page(c);
        if self.top.panel.is_some() {
            // the page below cannot be pressed
            let c = &mut Over::new(c, false);
            self.draw_top(c);
            spots = std::mem::take(&mut c.spots);
        }
        if self.search.is_open() {
            self.draw_question(c);
            // it lies over them
            self.buttons.clear();
        }
        spots
    }

    /// Where the canvas was drawn anew
    pub(crate) fn draw(&mut self) -> Vec<redraw::Box> {
        self.secret_step();
        self.times.draws();
        let Some(mut screen) = self.screen.take() else { return vec![] };
        let spots = self.draw_all(screen.page());
        let drawn = self.show_page(&mut screen);
        self.times.given(self.place);
        self.screen = Some(screen);
        // what is seen now, and not before
        self.spots_step(Some(spots));
        self.dirty = false;
        if !std::mem::replace(&mut self.drew, true) {
            tg::log('I', "first picture"); // to measure the start with
        }
        self.look_at_settings_due();
        drawn
    }
}
