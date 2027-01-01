//! A photo of an aircraft: taken with the front cameras, or sent by a browser; cut out, kept.

use std::time::{SystemTime, UNIX_EPOCH};

use home_pages::fleet::Craft;
use home_pages::home::{Ground, Place};
use home_pages::kit;
use home_pages::link::{LOST_ARMED, NO_ANSWER};
use home_pages::photo::{self, Crop};
use home_pages::previews::Picture;
use home_ui::{tg, Canvas, Key};

use crate::card::HELD_MS;
use crate::eye::{shot, Camera, Eye};
use crate::remote::LOGIN;
use crate::room::STARTS;
use crate::{App, NOT_SAVED};

/// The cameras need this long at most, also when that part of them has to come in first (room.rs)
const STARTS_MS: i64 = 12_000;
const NO_PICTURE: &str = "No camera picture";

/// The page with the front camera
#[derive(Default)]
pub(crate) struct Shoot {
    since: i64,
    eye: Eye,
    /// Why it cannot be taken yet. Empty: it can
    pub(crate) waits: String,
}

impl App {
    /// The cameras need the screen and DJI's own program: nothing else may be on
    fn why_no_photo(&mut self) -> Option<&'static str> {
        if self.places.camera.is_none() {
            return Some("Front camera not available");
        }
        if self.receive.receives() || self.has_radio() {
            return Some("Stop the receiver first");
        }
        match self.ground_now() {
            Ground::Free => None,
            Ground::Unknown => Some(NO_ANSWER),
            Ground::Linked => Some("Not available: DJI drone on"),
            Ground::Lost => Some(LOST_ARMED),
        }
    }

    pub(crate) fn take_photo(&mut self) {
        if self.is_of_a_guest() {
            return self.say(LOGIN);
        }
        if self.asks_for_camera() {
            return;
        }
        if let Some(why) = self.why_no_photo() {
            return self.say(why);
        }
        self.shoot = Shoot { since: self.now, waits: STARTS.into(), ..Shoot::default() };
        self.go(Place::Shoot, 0);
    }

    /// Every round, after the room's own
    pub(crate) fn shoot_step(&mut self) {
        if !matches!(self.place, Place::Shoot | Place::Crop) {
            return;
        }
        if let Some(why) = self.why_no_photo() {
            self.go(Place::Picture, 0);
            return self.say(why);
        }
        if self.place == Place::Crop {
            return;
        }
        let waits = self.shoot_waits();
        if waits != self.shoot.waits {
            (self.shoot.waits, self.dirty) = (waits, true);
        }
    }

    fn shoot_waits(&mut self) -> String {
        let Some(from) = &self.places.camera else { return NO_PICTURE.into() };
        let is_open = match from {
            Camera::Panel(_) => self.room.is_shown() && self.places.root.join("run/display/cameras").exists(),
            Camera::File(_) => true,
        };
        let goes_on = self.shoot.eye.look(from, self.now);
        let why = self.room.why.photo();
        if !why.is_empty() {
            // the cameras begin only when that is over
            self.shoot.since = self.now;
        }
        match why {
            "" if is_open && goes_on => String::new(),
            "" if self.now - self.shoot.since < STARTS_MS => STARTS.into(),
            "" => NO_PICTURE.into(),
            why => why.into(),
        }
    }

    pub(crate) fn draw_shoot(&self, c: &mut impl Canvas) {
        if self.room_ground().is_some() {
            // nothing of ours over what the photo is of
            kit::see_through(c, 0);
        }
        if let Some(Camera::File(file)) = &self.places.camera {
            if let Ok(Some(room)) = shot(file) {
                photo::draw_room(c, &room);
            }
        }
        photo::draw_view(c, &self.shoot.waits);
    }

    pub(crate) fn shoot_key(&mut self, key: Key) {
        match key {
            Key::Back => {
                self.go(Place::Picture, 0);
                self.notice.clear();
            }
            Key::Ok if self.is_of_a_guest() => {}
            Key::Ok if self.shoot.waits.is_empty() => self.shoot_now(),
            _ => {}
        }
    }

    fn shoot_now(&mut self) {
        let Some(from) = &self.places.camera else { return };
        match Eye::take(from) {
            Ok(Some(taken)) => {
                self.go(Place::Crop, 0);
                self.crop = Some(Crop::new(taken));
                return;
            }
            Ok(None) => tg::log('W', "photo of a drone: nothing on the camera's picture"),
            Err(why) => tg::log('W', &format!("photo of a drone: {why}")),
        }
        // until the next look
        self.shoot.waits = NO_PICTURE.into();
    }

    fn edited(&self) -> Option<(usize, &Craft)> {
        self.craft.and_then(|i| Some((i, self.fleet.crafts.get(i)?)))
    }

    pub(crate) fn draw_crop(&self, c: &mut impl Canvas) {
        if let (Some(crop), Some((_, craft))) = (&self.crop, self.edited()) {
            crop.draw(c, craft, self.lets_go[1].is_told());
        }
    }

    /// Back: another one is taken
    pub(crate) fn crop_key(&mut self, key: Key) {
        let is_guest = self.is_of_a_guest();
        let (now, told) = (self.now, self.lets_go[1].is_told());
        let Some(crop) = self.crop.as_mut().filter(|_| key != Key::Back) else {
            // where it stays when that is refused now
            self.go(Place::Picture, 0);
            return self.take_photo();
        };
        if is_guest {
            return;
        }
        let before = crop.pressed_at.take();
        match key {
            // where it is not told that it is let go: a second press in place of a long one
            Key::Ok if before.is_some() && !told => crop.resize(),
            Key::Ok => crop.pressed_at = Some(now),
            _ => crop.step(key),
        }
    }

    /// Let go the photo is used; held the frame gets another size. `held`: the joystick is still pressed
    pub(crate) fn crop_tick(&mut self, held: bool) {
        let (now, told) = (self.now, self.lets_go[1].is_told());
        let Some(crop) = &mut self.crop else { return };
        let Some(at) = crop.pressed_at else { return };
        if (held || !told) && now - at < HELD_MS {
            return;
        }
        crop.pressed_at = None;
        if held && told {
            crop.resize();
            self.dirty = true;
        } else {
            self.use_photo();
        }
    }

    /// The photo before it goes only when the list names the new one
    fn use_photo(&mut self) {
        let Some((i, craft)) = self.edited().map(|(i, c)| (i, c.clone())) else { return self.go(Place::Home, 0) };
        let Some(cut) = self.crop.as_ref().map(Crop::cut) else { return };
        self.go(Place::Picture, 0);
        self.notice.clear();
        self.keep_photo(i, craft, &cut);
    }

    /// Whether it was kept
    pub(crate) fn keep_photo(&mut self, i: usize, craft: Craft, cut: &Picture) -> bool {
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u64);
        match self.photos.store(cut, seed) {
            Ok(picture) => {
                self.keep(self.fleet.with(i, Craft { picture, ..craft }));
                // also a browser's: whether it is kept is said now
                self.web_rests();
                self.notice.is_empty()
            }
            Err(why) => {
                tg::log('E', &format!("cannot keep the photo of an aircraft: {why}"));
                self.say(NOT_SAVED);
                false
            }
        }
    }
}
