//! A keyboard, for a name and for the settings that are a text.

use home_ui::{Canvas, Font, Key};

use crate::kit::{self, area, Area, ACCENT, DIM, TEXT, TILE, WARN};

/// A name has no | in it, it would end there in the list of aircraft: it gets the first two
const KEYS: [&[u8; LETTERS]; 3] =
    [b"1234567890qwertyuiopasdfghjkl-zxcvbnm_.'", b"1234567890QWERTYUIOPASDFGHJKL-ZXCVBNM_.'", b"1234567890!@#$%^&*()-_=+[]{}\\|;:'\",.<>/?"];
/// What the key for the next ones says
const NEXT: [&str; 3] = ["ABC", "#+=", "abc"];

const COLUMNS: usize = 10;
const LETTERS: usize = 40;
const SPACE: usize = LETTERS;
const SHIFT: usize = 41;
const ERASE: usize = 42;
const DONE: usize = 43;
/// Only for a password
const SHOW: usize = 44;

/// What a password is until its last key
const HIDDEN: &str = "*";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Typing {
    pub title: String,
    pub text: String,
    /// It is a setting's, not a name
    pub setting: bool,
    /// Only letters, digits and what else a name may have
    pub plain: bool,
    /// It is a password: hidden, but for as long as the user wants to see it
    pub secret: bool,
    pub shown: bool,
    /// The shortest text that is saved, and the longest, in bytes. An empty one changes nothing when there is a shortest
    pub least: usize,
    pub most: usize,
    pub layer: usize,
    /// The key in focus
    pub at: usize,
    /// Why the last press did nothing
    pub why: &'static str,
}

/// The keyboard goes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Keep,
    Leave,
}

/// `low`: keys in the last row
fn place(i: usize, low: usize) -> Area {
    let n = i as i32;
    if i < LETTERS {
        area(330 + n % 10 * 127, 330 + n / 10 * 116, 113, 100)
    } else {
        let step = 1272 / low as i32;
        area(330 + (n - 40) * step, 330 + 4 * 116, step - 14, 100)
    }
}

impl Typing {
    fn layers(&self) -> usize {
        if self.setting && !self.plain {
            KEYS.len()
        } else {
            2
        }
    }

    fn low(&self) -> usize {
        if self.secret {
            5
        } else {
            4
        }
    }

    fn is_too_short(&self) -> bool {
        !self.text.is_empty() && self.text.trim_end_matches(' ').len() < self.least
    }

    fn letter(&self) -> Option<char> {
        match self.at {
            SPACE => Some(' '),
            i => KEYS[self.layer % KEYS.len()].get(i).map(|b| char::from(*b)),
        }
    }

    fn end(&mut self, end: End) -> Option<End> {
        self.text.truncate(self.text.trim_end_matches(' ').len());
        Some(end)
    }

    fn press(&mut self) -> Option<End> {
        match self.at {
            // the line below says why
            DONE if self.is_too_short() => {}
            DONE => return self.end(if self.text.is_empty() && self.least > 0 { End::Leave } else { End::Keep }),
            SHOW => self.shown = !self.shown,
            SHIFT => self.layer = (self.layer + 1) % self.layers(),
            ERASE => {
                self.text.pop();
            }
            // no space at its beginning
            _ if self.text.len() < self.most && (self.at != SPACE || !self.text.is_empty()) => self.text.extend(self.letter()),
            _ => {}
        }
        None
    }

    pub fn key(&mut self, key: Key) -> Option<End> {
        self.why = "";
        let (at, low) = (self.at, self.at >= LETTERS);
        self.at = match key {
            Key::Back => return self.end(if self.setting { End::Leave } else { End::Keep }),
            Key::Ok => return self.press(),
            Key::Left if at != LETTERS && (low || at % COLUMNS > 0) => at - 1,
            Key::Right if if low { at + 1 < LETTERS + self.low() } else { at % COLUMNS < COLUMNS - 1 } => at + 1,
            Key::Up if low => LETTERS - COLUMNS + (at - LETTERS) * COLUMNS / self.low() + 1,
            Key::Up => at.checked_sub(COLUMNS).unwrap_or(at),
            Key::Down if low => at,
            Key::Down if at + COLUMNS < LETTERS => at + COLUMNS,
            Key::Down => LETTERS + at % COLUMNS * self.low() / COLUMNS,
            _ => at,
        };
        None
    }

    pub fn draw(&self, c: &mut impl Canvas) {
        let line = area(330, 180, 1256, 100);
        let hidden = HIDDEN.repeat(self.text.chars().count());
        let mut shown = if self.secret && !self.shown { &*hidden } else { &*self.text };
        // its end is what matters
        while !shown.is_empty() && c.text_width(Font::Strong, shown) > line.w - 70 {
            shown = &shown[shown.ceil_char_boundary(1)..];
        }
        kit::text(c, Font::Title, 330, 76, 1260, &self.title, TEXT);
        c.rect(line.x, line.y, line.w, line.h, 20, TILE);
        kit::left(c, Font::Strong, line, 31, shown, TEXT);
        let end = c.text_width(Font::Strong, shown);
        c.rect(line.x + 35 + end, line.y + 28, 4, 44, 2, ACCENT);
        for (i, letter) in KEYS[self.layer % KEYS.len()].iter().enumerate() {
            self.draw_key(c, i, Font::Strong, char::from(*letter).encode_utf8(&mut [0; 4]));
        }
        let next = if self.layer + 1 < self.layers() { NEXT[self.layer] } else { "abc" };
        let show = if self.shown { "Hide" } else { "Show" };
        for (i, word) in (LETTERS..).zip(["Space", next, "Delete", "Done", show]).take(self.low()) {
            self.draw_key(c, i, Font::Small, word);
        }
        let hint = match self.least {
            _ if !self.why.is_empty() => self.why,
            0 if self.setting => "Done: save. Back: cancel.",
            0 => "Back: done.",
            _ => &format!("At least {} characters. Done: save. Back: cancel.", self.least),
        };
        c.text(Font::Small, 330, 980, hint, if self.is_too_short() || !self.why.is_empty() { WARN } else { DIM });
    }

    fn draw_key(&self, c: &mut impl Canvas, i: usize, font: Font, word: &str) {
        let place = place(i, self.low());
        kit::tile(c, place, 20, self.at == i);
        kit::center(c, font, place, word, TEXT);
        kit::spot(c, place, 0, i, word);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(t: &mut Typing, keys: &[usize]) {
        for k in keys {
            t.at = *k;
            assert_eq!(t.key(Key::Ok), None);
        }
    }

    #[test]
    fn a_name() {
        let mut t = Typing { most: 5, ..Typing::default() };
        // no space at its beginning, and no longer than it may be
        typed(&mut t, &[SPACE, 10, SHIFT, 20, SPACE, SHIFT, 0, 1, 2]);
        assert_eq!(t.text, "qA 12");
        typed(&mut t, &[ERASE, ERASE]);
        assert_eq!((t.key(Key::Back), &*t.text), (Some(End::Keep), "qA"));
    }

    #[test]
    fn a_whole_letter_is_erased() {
        let mut t = Typing { text: "Zoé".into(), most: 23, ..Typing::default() };
        typed(&mut t, &[ERASE]);
        assert_eq!(t.text, "Zo");
        typed(&mut t, &[ERASE, ERASE, ERASE]);
        assert_eq!(t.text, "");
    }

    #[test]
    fn a_setting_has_a_third_layer() {
        let mut t = Typing { setting: true, most: 9, ..Typing::default() };
        typed(&mut t, &[SHIFT, SHIFT, 10, 31, SHIFT, 10]);
        assert_eq!(t.key(Key::Back), Some(End::Leave));
        assert_eq!(t.text, "!:q");
        t.at = DONE;
        assert_eq!(t.key(Key::Ok), Some(End::Keep));
    }

    #[test]
    fn a_name_that_is_a_setting() {
        let mut t = Typing { setting: true, plain: true, most: 20, ..Typing::default() };
        typed(&mut t, &[SHIFT, 10, SHIFT, 10]);
        assert_eq!((t.key(Key::Back), &*t.text), (Some(End::Leave), "Qq"));
    }

    #[test]
    fn a_password() {
        let new = || Typing { setting: true, secret: true, least: 3, most: 5, ..Typing::default() };
        let mut t = new();
        typed(&mut t, &[0, 1, DONE, SHOW, SPACE, DONE]);
        assert_eq!((&*t.text, t.shown), ("12 ", true), "a space at its end does not count");
        typed(&mut t, &[2, SHOW]);
        t.at = DONE;
        assert_eq!((t.key(Key::Ok), &*t.text, t.shown), (Some(End::Keep), "12 3", false));
        // nothing typed: the one before stays
        let mut t = Typing { at: DONE, ..new() };
        assert_eq!(t.key(Key::Ok), Some(End::Leave));
        assert_eq!((t.key(Key::Right), t.at), (None, SHOW));
        assert_eq!((t.key(Key::Right), t.at), (None, SHOW));
        assert_eq!((t.key(Key::Up), t.at), (None, 39));
        assert_eq!((t.key(Key::Down), t.at), (None, SHOW));
    }

    #[test]
    fn the_joystick() {
        let go = |from: usize, keys: &[Key]| {
            let mut t = Typing { at: from, ..Typing::default() };
            keys.iter().for_each(|k| assert_eq!(t.key(*k), None));
            t.at
        };
        assert_eq!((go(0, &[Key::Left]), go(9, &[Key::Right]), go(39, &[Key::Right]), go(40, &[Key::Left]), go(43, &[Key::Right])), (0, 9, 39, 40, 43));
        assert_eq!((go(5, &[Key::Up]), go(15, &[Key::Up]), go(35, &[Key::Down]), go(39, &[Key::Down; 2])), (5, 5, 42, 43));
        assert_eq!((40..44).map(|i| go(i, &[Key::Up])).collect::<Vec<_>>(), [31, 33, 36, 38]);
    }
}
