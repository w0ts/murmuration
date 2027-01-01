//! The chosen background behind the pages. It stands still.

use std::rc::Rc;
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::thread;

use home_pages::backdrop::{self, Backdrop};
use home_pages::blur::Soft;
use home_pages::home::Place;
use home_pages::sky::{HEIGHT, WIDTH};
use home_ui::{redraw, tg, Canvas, Key, Screen};

use crate::bar::page_number;
use crate::picture::row;
use crate::App;

/// Something that takes long, in a thread of its own
struct Coming<T>(Receiver<T>);

impl<T: Send + 'static> Coming<T> {
    fn begin(make: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        let (to, from) = channel();
        let begun = thread::Builder::new().name("background".into()).spawn(move || {
            // nobody waits any more: Home has closed
            let _ = to.send(make());
        });
        begun.inspect_err(|why| tg::log('W', &format!("background: {why}"))).ok().map(|_| Self(from))
    }
}

#[derive(Default)]
pub(crate) struct Behind {
    name: String,
    is: Backdrop,
    /// How many there were until this one: a file of the same name may be another picture
    nth: u64,
    /// Blurred, for the tiles: the `nth` with this radius
    soft: Option<(u64, i32, Rc<Soft>)>,
    coming: Option<(String, Coming<Backdrop>)>,
    /// The page on the screen was drawn on it
    pub(crate) under_page: bool,
}

impl Behind {
    /// The background blurred so far, computed when it or the radius is another one
    fn softened(&mut self, radius: Option<i32>) {
        let Some(px) = radius else {
            self.soft = None;
            return;
        };
        if self.soft.as_ref().is_none_or(|(nth, was, _)| (*nth, *was) != (self.nth, px)) {
            self.soft = self.is.soft(px).map(|soft| (self.nth, px, Rc::new(soft)));
        }
    }

    /// All that is large. The picture comes anew when it is seen again
    fn let_go(&mut self) {
        *self = Self { nth: self.nth, ..Self::default() };
    }
}

impl App {
    /// The one that the joystick is on, else the one that is kept
    fn background(&self) -> &str {
        let Some((_, f)) = backdrop::setting(&self.parts) else { return "" };
        backdrop::chosen(f, (self.place == Place::Background).then(|| row(self.sel)))
    }

    /// The row of the one that is kept
    pub(crate) fn background_row(&self) -> i32 {
        backdrop::setting(&self.parts).map_or(0, |(_, f)| backdrop::row_of(f) as i32)
    }

    /// Home is hidden, or it is over a receiver's picture
    fn is_background_seen(&self, is_open: bool) -> bool {
        is_open && !(self.is_running() && (self.page_is_opaque() || self.is_over_picture()))
    }

    /// Every round. The first picture is drawn without any
    pub(crate) fn background_step(&mut self) {
        self.background_round(self.screen.is_some());
    }

    fn background_round(&mut self, is_open: bool) {
        if !self.is_background_seen(is_open) {
            self.sky.let_go();
            return;
        }
        if !self.drew {
            return;
        }
        let name = self.background().to_owned();
        if let Some((what, coming)) = self.sky.coming.take() {
            match coming.0.try_recv() {
                Ok(is) if what == name => self.is_behind(name, is),
                Err(TryRecvError::Empty) => self.sky.coming = Some((what, coming)),
                // another one is wanted by now
                Ok(_) | Err(TryRecvError::Disconnected) => {}
            }
            return;
        }
        if name == self.sky.name {
            return;
        }
        if backdrop::is_file(&name) {
            let what = name.clone();
            match Coming::begin(move || backdrop::load(&what)) {
                Some(coming) => self.sky.coming = Some((name, coming)),
                None => self.is_behind(name, Backdrop::Plain),
            }
        } else {
            let is = backdrop::load(&name);
            self.is_behind(name, is);
        }
    }

    fn is_behind(&mut self, name: String, is: Backdrop) {
        let s = &mut self.sky;
        (s.name, s.is, s.nth, self.dirty) = (name, is, s.nth + 1, true);
    }

    /// The background as it is below a tile. `None`: sharp
    pub(crate) fn soft_background(&self) -> Option<Rc<Soft>> {
        self.sky.soft.as_ref().map(|(_, _, soft)| soft.clone())
    }

    /// Below a page that has nothing else below it. Whether it is more than one colour
    pub(crate) fn draw_background(&mut self, c: &mut impl Canvas) -> bool {
        let radius = self.blur().map(|b| b.px);
        let s = &mut self.sky;
        if s.is.is_plain() {
            s.soft = None;
            return false;
        }
        s.softened(radius);
        // with another radius all of the page is another one
        if !c.ground(s.nth << 8 | radius.unwrap_or(0) as u64) {
            let Some(px) = c.pixels(0, 0, WIDTH as i32, HEIGHT as i32) else { return false };
            s.is.fill(px);
        }
        s.under_page = true;
        true
    }

    /// The page that was noted, on the screen, as it was drawn. Only where something has changed it is drawn: there
    pub(crate) fn show_page(&mut self, screen: &mut Screen) -> Vec<redraw::Box> {
        if self.places.redraw_whole().exists() {
            screen.forget_page();
        }
        // not with the front camera behind the page: its picture needs the memory more. Home closed, all of it is let go
        if self.room.is_shown() {
            self.sky.is.ready(false);
        } else if self.sky.under_page {
            self.sky.is.ready(true);
        }
        let is = &self.sky.is;
        let drawn = screen.show_page(&|px, part| is.fill_in(px, part));
        // before it is seen, and as late as can be: until then the places of the page before count
        self.blur_step(true);
        self.times.drawn(&self.places.times(), || page_number(&self.places.root, true));
        screen.present();
        drawn
    }

    /// The next key, `wait` ms at most
    pub(crate) fn wait_for_key(&mut self, wait: i32) -> Option<Key> {
        let (wait, bell) = self.web.bell(self.now, wait);
        self.screen.as_mut().and_then(|s| s.key_or(wait, bell))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use home_pages::behind::Tint;
    use home_pages::{grain, kit};

    impl App {
        pub(crate) fn background_name(&self) -> String {
            self.sky.name.clone()
        }

        pub(crate) fn behind_in_test(&mut self, name: &str, is: Backdrop) {
            self.is_behind(name.into(), is);
        }

        /// Bytes
        pub(crate) fn sky_keeps(&self) -> usize {
            match &self.sky.is {
                Backdrop::Sky(sky) => sky.keeps(),
                _ => 0,
            }
        }
    }

    /// From the one walk through Home. While Home is hidden nothing large is kept, and the next time it comes anew
    pub(crate) fn it_is_let_go(mut calm: App) {
        assert!(calm.is_background_seen(true) && !calm.is_background_seen(false));
        calm.behind_in_test("Last light", backdrop::load("Last light"));
        calm.sky.softened(Some(10));
        calm.sky.under_page = true;
        let nth = calm.sky.nth;
        calm.background_step();
        let s = &calm.sky;
        assert!(s.is.is_plain() && s.soft.is_none() && s.coming.is_none() && !s.under_page && s.name.is_empty() && s.nth == nth);
    }

    /// The toolkit's own tile: one step apart at most, and the same to the pixel at its edge. Letters on it are the toolkit's as before
    #[test]
    fn a_tile_with_grain_is_the_toolkits() {
        let _alone = crate::run::tests::STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        std::env::set_var("TG_UI_FONTS", std::path::Path::new(env!("TG_SRC")).join("device/lib/ui/font"));
        let mut screen = home_ui::Screen::unseen(c"grain").unwrap();
        let all = (0, 0, WIDTH as i32, HEIGHT as i32);
        for (place, radius) in [([90, 194, 416, 284], 24), ([1026, 38, 76, 76], 38), ([700, 600, 101, 37], 8), ([1800, 1000, 300, 200], 28)] {
            let [x, y, w, h] = place;
            for color in [kit::TILE, kit::LIT].map(|c| Tint::default().on_background(c)) {
                let mut pages = [false, true].map(|grained| {
                    let c = screen.canvas();
                    let px = c.pixels(all.0, all.1, all.2, all.3).unwrap();
                    backdrop::load("Last light").fill(px);
                    let under = px.to_vec();
                    if grained {
                        grain::tile(px, [0, 0, WIDTH as i32, HEIGHT as i32], place, radius, color);
                    } else {
                        c.rect(x, y, w, h, radius, color);
                    }
                    (under, c.pixels(all.0, all.1, all.2, all.3).unwrap().to_vec())
                });
                let (under, plain) = std::mem::take(&mut pages[0]);
                let grained = &pages[1].1;
                let is_near = |a: u32, b: u32| [0, 8, 16, 24].iter().all(|s| (a >> s & 255).abs_diff(b >> s & 255) <= 1);
                assert!(plain.iter().zip(grained).all(|(a, b)| is_near(*a, *b)), "{place:?}");
                // the round corner: from the outside up to the first pixel that is covered whole
                let mut parts = 0;
                for at in (0..plain.len()).filter(|at| plain[*at] != under[*at]) {
                    let (dx, dy) = ((at % WIDTH) as i32 - x, (at / WIDTH) as i32 - y);
                    let out = |at: i32, size: i32| (radius as f32 - at as f32 - 0.5).max(at as f32 + 0.5 - (size - radius) as f32).max(0.0);
                    let (dx, dy) = (out(dx, w), out(dy, h));
                    if dx > 0.0 && dy > 0.0 && dx.hypot(dy) > radius as f32 - 0.5 {
                        parts += 1;
                        assert_eq!(plain[at], grained[at], "{place:?}: {at}");
                    }
                }
                assert!(parts > 5, "{place:?}");
            }
        }
    }
}
