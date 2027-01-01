//! What is behind Home's pages where there is no picture and no front camera: the choice "Background", and the page where it is
//! chosen. Whatever the joystick is on there is behind the page at once (rust/app/src/backdrop.rs); only OK keeps it.

use std::io::Read;
use std::path::{Path, PathBuf};

use home_ui::contract::PATH_DATA;
use home_ui::{redraw, tg, Key};

use crate::blur::Soft;
use crate::field::Field;
use crate::home::{Home, Wish};
use crate::parts::{said, Parts, BEHIND, HOME};
use crate::rows::{Page, Row};
use crate::sky::{self, Bounds, Sky, HEIGHT, WIDTH};
use crate::{grain, jpeg, kit};

const OWN_FILE: &str = "background_disconnect.jpg";
/// jpeg_ok.h: DJI's decoder gets no larger one either
const MOST: u64 = 4096 * 1024;
/// Of 255: letters stay readable on a picture whose bright parts are not brighter
const BRIGHT: u32 = 92;

/// Where the choice is kept: the part, and its setting
pub fn setting(parts: &Parts) -> Option<(usize, &Field)> {
    [(BEHIND, "picture"), (HOME, "background")].into_iter().find_map(|(part, key)| {
        let at = parts.place(part)?;
        Some((at, parts.list[at].field(key)?))
    })
}

/// What is behind the pages: the one in that row of the page, or the one that is kept
pub fn chosen(f: &Field, row: Option<usize>) -> &str {
    row.and_then(|i| f.choices.get(i)).unwrap_or(&f.value)
}

/// The row of the one that is kept
pub fn row_of(f: &Field) -> usize {
    f.choices.iter().position(|c| *c == f.value).unwrap_or(0)
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let mut page = Page::new("Background", "");
    // the rest of the screen is for the background
    (page.x, page.w) = (110, 620);
    page.hint = "Press: apply. Back: cancel.".into();
    let Some((_, f)) = setting(&h.parts) else { return page };
    let row = |(id, name): (i32, &String)| {
        let label = said(&Field { value: name.clone(), ..f.clone() }).into_owned();
        let is = if file(name).is_some_and(|f| !f.exists()) { "No file" } else { "" };
        Row::new(id, label).state(is).value(if *name == f.value { "Active" } else { "" })
    };
    page.rows = (1..).zip(&f.choices).map(row).collect();
    page
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let chosen = |(at, f): (usize, &Field)| Some((at, f.key.clone(), f.choices.get(usize::try_from(id - 1).ok()?)?.clone()));
    match setting(&h.parts).filter(|_| key == Key::Ok).and_then(chosen) {
        Some((at, key, value)) => vec![Wish::Set(at, vec![(key, value)]), Wish::Leave],
        None => vec![],
    }
}

/// `None`: it is not a picture
fn file(name: &str) -> Option<PathBuf> {
    match name {
        "My picture" => Some(tg::path(&format!("{PATH_DATA}/{HOME}/{OWN_FILE}"))),
        "Aurora" | "Stars" => Some(tg::installed(&format!("mods/home/assets/{}.jpg", name.to_lowercase()))),
        _ => None,
    }
}

/// Whether it takes long to load
pub fn is_file(name: &str) -> bool {
    file(name).is_some()
}

#[derive(Default)]
pub enum Backdrop {
    #[default]
    Plain,
    Sky(Box<Sky>),
    Picture(Vec<u32>),
}

/// The bright parts of it
fn brightest(px: &[u32]) -> u32 {
    let mut lights: Vec<u32> = px.iter().step_by(401).map(|p| ((p >> 16 & 255) * 54 + (p >> 8 & 255) * 183 + (p & 255) * 19) >> 8).collect();
    lights.sort_unstable();
    lights.get(lights.len() * 98 / 100).copied().unwrap_or(0)
}

/// All of a file, when it is one and not too large: nothing of another is read. Nor more than that of one that grows meanwhile
fn small(file: &Path) -> Option<Vec<u8>> {
    let file = tg::open(file).ok().filter(|f| f.metadata().is_ok_and(|m| m.len() <= MOST))?;
    let mut all = Vec::new();
    file.take(MOST + 1).read_to_end(&mut all).ok()?;
    (all.len() as u64 <= MOST).then_some(all)
}

/// Reads a file and takes long for a picture. One that cannot be read is Plain
pub fn load(name: &str) -> Backdrop {
    if let Some(look) = sky::look(name) {
        return Backdrop::Sky(Box::new(Sky::new(look)));
    }
    let Some(file) = file(name) else { return Backdrop::Plain };
    let read = small(&file).and_then(|b| jpeg::read(&b, (WIDTH, HEIGHT)));
    let Some(mut px) = read else {
        tg::log('W', &format!("background: {name}: not readable"));
        return Backdrop::Plain;
    };
    let bright = brightest(&px).max(BRIGHT);
    let part = BRIGHT * 256 / bright;
    grain::darken(&mut px, part);
    Backdrop::Picture(px)
}

impl Backdrop {
    pub fn is_plain(&self) -> bool {
        matches!(self, Self::Plain)
    }

    pub fn fill(&self, px: &mut [u32]) {
        match self {
            Self::Plain => px.fill(kit::BACK),
            Self::Sky(sky) => sky.fill(px),
            Self::Picture(all) => px.iter_mut().zip(all).for_each(|(to, from)| *to = *from),
        }
    }

    /// Kept for the next press, or not any more. A picture is there anyway
    pub fn ready(&mut self, on: bool) {
        if let Self::Sky(sky) = self {
            sky.ready(on);
        }
    }

    /// All of it blurred, for what lies on it. Takes some ms. `None`: it is one colour
    pub fn soft(&self, radius: i32) -> Option<Soft> {
        match self {
            Self::Plain => None,
            Self::Sky(sky) => Some(Soft::of_sky(sky, radius)),
            Self::Picture(px) => Some(Soft::of_picture(px, radius)),
        }
    }

    /// The same, and only this part of the canvas is changed: left, top, right, bottom
    pub fn fill_in(&self, px: &mut [u32], part: redraw::Box) {
        let b @ Bounds { x0, y0, x1, y1 } = bounds(part);
        if let Self::Sky(sky) = self {
            return sky.fill_in(px, b);
        }
        for row in (y0..y1).map(|y| y * WIDTH + x0..y * WIDTH + x1) {
            match self {
                Self::Picture(all) => px[row.clone()].copy_from_slice(&all[row]),
                _ => px[row].fill(kit::BACK),
            }
        }
    }
}

/// Of a part that lies on the canvas
pub fn bounds(part: redraw::Box) -> Bounds {
    let [x0, y0, x1, y1] = part.map(|n| n as usize);
    Bounds { x0, y0, x1, y1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field::tests::choice;
    use crate::parts::tests::{part, parts};

    #[test]
    fn only_ok_keeps_it() {
        let f = choice("background", "Stars", &["Plain", "Last light", "Stars", "My picture"]);
        let h = Home { parts: parts(vec![part(HOME, vec![f.clone()])]), ..Home::default() };
        let p = page(&h);
        let told: Vec<_> = p.rows.iter().map(|r| (r.label.as_deref().unwrap(), &*r.help, &*r.value)).collect();
        assert_eq!(told[..2], [("Plain", "", ""), ("Last light", "", "")]);
        assert_eq!((told[2].2, told[3].0), ("Active", "Custom image"));
        assert_eq!(press(&h, 2, Key::Ok), [Wish::Set(0, vec![("background".into(), "Last light".into())]), Wish::Leave]);
        for key in [Key::Left, Key::Right] {
            assert!(press(&h, 2, key).is_empty());
        }
        assert!(press(&h, 9, Key::Ok).is_empty() && press(&Home::default(), 1, Key::Ok).is_empty());
    }

    #[test]
    fn a_huge_or_broken_file_is_left() {
        let folder = std::env::temp_dir().join(format!("home-backdrop-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("own.jpg");
        // far more than there is memory; it takes no room
        std::fs::File::create(&path).unwrap().set_len(1 << 40).unwrap();
        assert_eq!(small(&path), None);
        std::fs::File::create(&path).unwrap().set_len(MOST + 1).unwrap();
        assert_eq!(small(&path), None);
        std::fs::write(&path, b"no picture").unwrap();
        assert_eq!(small(&path).as_deref(), Some(&b"no picture"[..]));
        assert_eq!(small(&path).and_then(|b| jpeg::read(&b, (WIDTH, HEIGHT))), None);
        assert_eq!((small(&folder), small(&folder.join("none"))), (None, None));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// There is no setting for the flock any more. What an older version kept of it is nothing, also when it was on
    #[test]
    fn there_is_no_flock() {
        assert!(!include_str!("../../../mods/home/mod.json").contains("flock"));
        let f = choice("background", "Dusk", &["Plain", "Last light", "Dusk"]);
        let old = Field { key: "flock".into(), value: "on".into(), ..Field::default() };
        let h = Home { parts: parts(vec![part(HOME, vec![f, old])]), ..Home::default() };
        let rows = page(&h).rows;
        assert_eq!(rows.iter().map(|r| r.label.as_deref().unwrap()).collect::<Vec<_>>(), ["Plain", "Last light", "Dusk"]);
        assert!(rows.iter().all(|r| r.help.is_empty() && r.state.is_empty()));
    }
}
