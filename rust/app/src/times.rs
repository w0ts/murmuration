//! How long a press takes until it is seen, for the log. Only while the file run/home/times is there: `touch` it. Home notes in it what
//! it knows of its newest page, and who shows that page goes on from there: home_over over the front camera (mods/home/over/over.c),
//! core.display elsewhere.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::path::Path;

use home_pages::home::Place;
use home_ui::{tg, Key};

use crate::App;

/// Nothing was drawn for that press: what is drawn so much later is for something else
const LATE_US: i64 = 1_000_000;
/// So often is looked whether the file is there, and only when a key is pressed
const LOOKS_US: i64 = 1_000_000;

/// Of one press, in microseconds of `tg::now_us`. 0: not yet
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Times {
    pressed: i64,
    read: i64,
    draws: i64,
    drawn: i64,
    page: u32,
    /// The file, when it was looked for last
    is_wanted: bool,
    looked_at: Option<i64>,
}

impl Times {
    /// Of no press
    fn none(&self) -> Self {
        Self { is_wanted: self.is_wanted, looked_at: self.looked_at, ..Self::default() }
    }

    fn is_wanted(&mut self, file: &Path, now: i64) -> bool {
        if self.looked_at.is_none_or(|at| now - at >= LOOKS_US) {
            (self.is_wanted, self.looked_at) = (file.exists(), Some(now));
        }
        self.is_wanted
    }

    fn key(&mut self, pressed: i64, read: i64) {
        *self = Self { pressed: if pressed > 0 { pressed.min(read) } else { read }, read, ..self.none() };
    }

    pub(crate) fn draws(&mut self) {
        if self.pressed == 0 {
            return;
        }
        let now = tg::now_us();
        if now - self.read > LATE_US {
            *self = self.none();
        } else {
            self.draws = now;
        }
    }

    /// Right before it is given to who shows it, as `page`
    pub(crate) fn drawn(&mut self, file: &Path, page: impl FnOnce() -> u32) {
        if self.draws == 0 {
            return;
        }
        (self.page, self.drawn) = (page(), tg::now_us());
        // never made anew: whoever has taken it away wants no more of it
        match OpenOptions::new().write(true).truncate(true).open(file).and_then(|mut f| f.write_all(self.text().as_bytes())) {
            Err(why) if why.kind() == ErrorKind::NotFound => *self = Self { is_wanted: false, ..self.none() },
            Err(why) => tg::log('W', &format!("{}: {why}", file.display())),
            Ok(()) => {}
        }
    }

    fn text(&self) -> String {
        format!("page={}\npressed={}\nread={}\ndraws={}\ndrawn={}\n", self.page, self.pressed, self.read, self.draws, self.drawn)
    }

    pub(crate) fn given(&mut self, place: Place) {
        if self.drawn != 0 {
            tg::log('I', &self.line(place, tg::now_us()));
        }
        *self = self.none();
    }

    fn line(&self, place: Place, now: i64) -> String {
        let ms = |us: i64| us as f64 / 1000.0;
        format!(
            "press: page {} ({place:?}): {:.1} ms until read, {:.1} until drawing began, {:.1} drawn, {:.1} given: {:.1} in all",
            self.page,
            ms(self.read - self.pressed),
            ms(self.draws - self.read),
            ms(self.drawn - self.draws),
            ms(now - self.drawn),
            ms(now - self.pressed)
        )
    }
}

impl App {
    /// One from the goggles' or the controller's own buttons
    pub(crate) fn times_key(&mut self, key: Option<Key>) {
        let now = tg::now_us();
        if key.is_some() && self.times.is_wanted(&self.places.times(), now) {
            self.times.key(self.screen.as_ref().map_or(0, |s| s.pressed_us()), now);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn a_press_is_told_with_its_page() {
        let file = std::env::temp_dir().join(format!("home-times-{}", std::process::id()));
        let mut t = Times::default();
        // no press: nothing is noted
        t.draws();
        t.drawn(&file, || 4);
        assert!(!file.exists());
        fs::write(&file, "").unwrap();
        let now = tg::now_us();
        t.key(now - 30_000, now);
        t.draws();
        t.drawn(&file, || 8);
        let said = fs::read_to_string(&file).unwrap();
        fs::remove_file(&file).unwrap();
        assert!(said.starts_with(&format!("page=8\npressed={}\nread={now}\n", now - 30_000)) && said.ends_with(&format!("drawn={}\n", t.drawn)), "{said}");
        let line = t.line(Place::Home, t.drawn + 2500);
        assert!(line.starts_with("press: page 8 (Home): 30.0 ms until read, ") && line.contains(", 2.5 given: "), "{line}");
        t.given(Place::Home);
        assert_eq!((t.pressed, t.drawn), (0, 0));
    }

    #[test]
    fn the_file_is_looked_for_once_a_second_and_never_made() {
        let file = std::env::temp_dir().join(format!("home-times-gone-{}", std::process::id()));
        let mut t = Times::default();
        assert!(!t.is_wanted(&file, 5));
        fs::write(&file, "").unwrap();
        assert!(!t.is_wanted(&file, 5 + LOOKS_US - 1) && t.is_wanted(&file, 5 + LOOKS_US));
        fs::remove_file(&file).unwrap();
        let now = tg::now_us();
        t.key(now, now);
        assert!(t.is_wanted(&file, 6 + LOOKS_US));
        t.draws();
        t.drawn(&file, || 8);
        assert!(!file.exists() && !t.is_wanted(&file, 7 + LOOKS_US));
        assert_eq!((t.pressed, t.drawn), (0, 0));
    }

    #[test]
    fn what_is_drawn_much_later_is_for_something_else() {
        let mut t = Times::default();
        let long_ago = tg::now_us() - LATE_US - 1;
        t.key(0, long_ago);
        assert_eq!(t.pressed, long_ago);
        t.draws();
        assert_eq!((t.pressed, t.draws), (0, 0));
    }
}
