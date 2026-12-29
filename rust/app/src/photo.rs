//! A photo of an aircraft: taken, cut out, kept.

use std::time::{SystemTime, UNIX_EPOCH};

use home_pages::fleet::Craft;
use home_pages::home::{Ground, Place};
use home_pages::photo::{self, Crop};
use home_ui::{tg, Canvas, Key};

use crate::card::HELD_MS;
use crate::{App, NOT_SAVED};

impl App {
    /// The cameras need the screen and DJI's own program: nothing else may be on
    pub(crate) fn take_photo(&mut self) {
        let Some(file) = self.places.photo.clone() else { return self.say("No photo: camera not available") };
        if self.receive.receives() {
            return self.say("Stop the receiver first");
        }
        match self.ground_now() {
            Ground::Free => {}
            Ground::Unknown => return self.say("DJI drone status unknown"),
            Ground::Linked | Ground::Lost => return self.say("Not available: DJI drone on"),
        }
        match photo::taken(&file) {
            Some(taken) => {
                self.go(Place::Crop, 0);
                self.crop = Some(Crop::new(taken));
            }
            None => self.say("No photo. Try again"),
        }
    }

    fn edited(&self) -> Option<(usize, &Craft)> {
        self.craft.and_then(|i| Some((i, self.fleet.crafts.get(i)?)))
    }

    pub(crate) fn draw_crop(&self, c: &mut impl Canvas) {
        if let (Some(crop), Some((_, craft))) = (&self.crop, self.edited()) {
            crop.draw(c, craft, self.lets_go[1].is_told());
        }
    }

    pub(crate) fn crop_key(&mut self, key: Key) {
        let (now, told) = (self.now, self.lets_go[1].is_told());
        let Some(crop) = self.crop.as_mut().filter(|_| key != Key::Back) else { return self.go(Place::Picture, 0) };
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
        let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_nanos() as u64);
        self.go(Place::Picture, 0);
        match self.photos.store(&cut, seed) {
            Ok(picture) => self.keep(self.fleet.with(i, Craft { picture, ..craft })),
            Err(why) => {
                tg::log('E', &format!("cannot keep the photo of an aircraft: {why}"));
                self.say(NOT_SAVED);
            }
        }
    }
}
