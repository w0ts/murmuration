//! The user's own photo of an aircraft, on its tile. Taken with the front cameras of the goggles and cut out here, or sent by the web page,
//! which has cut it out (web.rs). Kept in Home's own folder as a file per photo, and nowhere else; the aircraft's line in the list names it
//! (fleet.rs).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use home_ui::redraw::mix;
use home_ui::{tg, Canvas, Edge, Font, Key, HEIGHT, WIDTH};

use crate::fleet::{Craft, Fleet};
use crate::home::{Home, Place, Wish};
use crate::kit::{self, area, Area, ACCENT, BACK, DIM, TEXT};
use crate::panel::TILE_OVER;
use crate::previews::Picture;
use crate::rows::{Page, Row};
use crate::{aircraft, first, list::gone, theme};

/// As large as the tile
const W: usize = theme::CRAFT.0 as usize;
const H: usize = theme::CRAFT.1 as usize;
/// The most that a camera gives
const CAMERA: (usize, usize) = (1920, 1080);
/// The name of a file: so many letters and digits
const KEY: usize = 16;
const PANEL: u32 = 0xe60e_1316;
/// From this line of the tile on it gets darker, for the text
const SHADE_FROM: i32 = 150;

/// The browser has neither of these two
pub(crate) const OWN: i32 = 1;
pub(crate) const TAKE: i32 = 2;
const REMOVE: i32 = 3;

pub fn is_key(text: &str) -> bool {
    text.len() == KEY && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Those that are on the screen are in memory: 4 at most, 1 MB
#[derive(Default)]
pub struct Photos {
    folder: PathBuf,
    have: Vec<(String, Option<Rc<Picture>>)>,
}

impl Photos {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, have: Vec::new() }
    }

    fn file(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.tgp"))
    }

    /// Of these aircraft, and no others
    pub fn only<'a>(&mut self, crafts: impl Iterator<Item = &'a Craft>) {
        let was = std::mem::take(&mut self.have);
        for key in crafts.map(|c| &c.picture).filter(|k| is_key(k)) {
            let known = was.iter().find(|(k, _)| k == key).cloned();
            self.have.push(known.unwrap_or_else(|| (key.clone(), self.read(key))));
        }
    }

    fn read(&self, key: &str) -> Option<Rc<Picture>> {
        Picture::parse(&fs::read(self.file(key)).ok()?, (W, H)).map(Rc::new)
    }

    pub fn of(&self, craft: &Craft) -> Option<&Picture> {
        self.have.iter().find(|(k, _)| *k == craft.picture)?.1.as_deref()
    }

    /// A new file. Its key; `seed`: another one each time
    pub fn store(&self, p: &Picture, seed: u64) -> io::Result<String> {
        let mixed = |n: u64| (seed ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let key = (0..).map(|n| format!("{:016x}", mixed(n))).find(|k| !self.file(k).exists()).unwrap_or_default();
        let (new, bytes) = (self.folder.join(format!("{key}.new")), p.bytes());
        let whole = || {
            fs::create_dir_all(&self.folder)?;
            let mut file = File::create(&new)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&new, self.file(&key))
        };
        tg::save(&new, bytes.len(), whole).inspect_err(|_| {
            // it may not be there at all
            let _ = fs::remove_file(&new);
        })?;
        Ok(key)
    }

    /// Removes the photos that no aircraft has, neither in the list nor in a copy of a damaged one. Only after the list was saved.
    /// `copies`: what these hold (notes.rs)
    pub fn tidy(&mut self, fleet: &Fleet, copies: &[Vec<u8>]) -> io::Result<()> {
        let is_in_a_copy = |path: &Path| path.file_stem().and_then(|key| key.to_str()).is_some_and(|key| copies.iter().any(|c| names_it(c, key)));
        let files = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            files => files?,
        };
        for path in files.flatten().map(|f| f.path()) {
            let ours = path.extension().is_some_and(|end| end == "tgp" || end == "new");
            let named = |c: &Craft| self.file(&c.picture) == path;
            if ours && !fleet.crafts.iter().any(named) && !is_in_a_copy(&path) {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
}

/// Whether a damaged list has this photo, wherever it is in it. Of a name that was cut off: whatever begins so
fn names_it(list: &[u8], key: &str) -> bool {
    let word = b"picture=";
    list.windows(word.len()).enumerate().filter(|(_, w)| w == word).any(|(at, _)| {
        let rest = &list[at + word.len()..];
        let digits = rest.iter().take(KEY).take_while(|b| b.is_ascii_hexdigit()).count();
        key.as_bytes().starts_with(&rest[..digits])
    })
}

/// What the web page has cut out: as large as the tile, or none
pub fn sent(bytes: &[u8]) -> Option<Picture> {
    Picture::parse(bytes, (W, H)).filter(|p| (p.w, p.h) == (W, H))
}

/// Brightness, of 255: with less between the darkest and the brightest there is no picture yet
const FLAT: u32 = 12;

/// What the cameras gave. `None`: nothing to be seen, as in their first moment, or another shape than the screen's
pub fn taken(w: usize, h: usize, pixels: &[u16]) -> Option<Picture> {
    let picture = Picture::of(w, h, pixels).filter(|_| w <= CAMERA.0 && h <= CAMERA.1 && w * HEIGHT as usize == h * WIDTH as usize)?;
    // green has most of the brightness, and the most steps
    let light = |p: &u16| u32::from(p >> 5 & 63) * 4;
    // what the view does not fill is black: only its middle counts
    let middle = (h / 4..h * 3 / 4).step_by(4).flat_map(|y| picture.line(y)[w / 4..w * 3 / 4].iter().step_by(4)).map(light);
    let (least, most) = middle.fold((u32::MAX, 0), |(least, most), l| (least.min(l), most.max(l)));
    (most.saturating_sub(least) >= FLAT).then_some(picture)
}

/// How much of a pixel is inside round corners, of 256
fn inside(x: i32, y: i32, b: Area, r: i32) -> u32 {
    let d = |v: i32, n: i32| if v < r { r - v } else { (v - (n - r - 1)).max(0) };
    let (dx, dy) = (d(x, b.w), d(y, b.h));
    if dx == 0 || dy == 0 {
        return 256;
    }
    let far = f64::from(dx * dx + dy * dy).sqrt() - 0.5;
    ((f64::from(r) - far + 0.5).clamp(0.0, 1.0) * 256.0) as u32
}

/// Darker, `below` lines of a tile under the photo's bright part
fn shaded(color: u32, below: i32) -> u32 {
    kit::between(color, BACK, (below * 5).clamp(0, 200) as u32)
}

/// The whole tile
pub fn fill(c: &mut impl Canvas, b: Area, r: i32, p: &Picture) {
    // a narrower tile shows less of its sides
    let w = b.w.max(b.h * W as i32 / H as i32);
    let (what, p) = (mix(p.made(), r as u64), p.clone());
    let photo = move |x, y, was| kit::cover(was, shaded(p.at(x + (w - b.w) / 2, y, w, b.h), y - SHADE_FROM), inside(x, y, b, r));
    c.paint(what, [b.x, b.y, b.w, b.h], Rc::new(photo));
}

// ---- the page "Photo" ----

/// The row of an aircraft's page that leads here
pub fn row<'a>(id: i32, c: &Craft) -> Row<'a> {
    Row::new(id, "Photo").value(if c.picture.is_empty() { "None" } else { "Own" })
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let Some((_, c)) = h.edited() else { return gone() };
    let own = !c.picture.is_empty();
    let mut page = Page::new(format!("Photo: {}", c.name), "");
    (page.x, page.w) = (130, 1080);
    if own && h.photos.of(c).is_none() {
        page.rows.push(Row::new(OWN, "Photo").value("Not readable"));
    }
    page.rows.push(Row::new(TAKE, if own { "Retake photo" } else { "Take photo" }).help("Front camera"));
    if own {
        page.rows.push(Row::new(REMOVE, "Remove photo"));
    }
    page
}

/// Beside its rows: the tile, when there is a photo on it
pub fn draw_beside(c: &mut impl Canvas, h: &Home) {
    let Some((_, craft)) = h.edited().filter(|(_, c)| h.photos.of(c).is_some()) else { return };
    let b = area(1310, 228, W as i32, H as i32);
    first::draw_craft(c, h, craft, false, b, false);
    c.text(Font::Small, b.x, b.y + b.h + 22, "Preview", DIM);
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match (id, h.edited()) {
        (TAKE, Some(_)) if key == Key::Ok => vec![Wish::TakePhoto],
        (REMOVE, Some((i, c))) if key == Key::Ok && !c.picture.is_empty() => vec![Wish::Keep(Box::new(with(h, i, c, String::new())))],
        _ => vec![],
    }
}

/// The list with another photo for this one
pub fn with(h: &Home, i: usize, c: &Craft, picture: String) -> Fleet {
    h.fleet.with(i, Craft { picture, ..c.clone() })
}

// ---- before it is taken ----

/// The simulator's file, as wide as the screen
pub fn shot(bytes: &[u8]) -> Option<Picture> {
    let p = Picture::parse(bytes, CAMERA)?;
    let all: Vec<u16> = (0..p.h).flat_map(|y| p.line(y)).copied().collect();
    taken(p.w, p.h, &all)
}

/// The same behind the page
pub fn draw_room(c: &mut impl Canvas, room: &Picture) {
    let p = room.clone();
    c.paint(p.made(), [0, 0, WIDTH, HEIGHT], Rc::new(move |x, y, _| p.at(x, y, WIDTH, HEIGHT)));
}

/// Over the front camera: where the tile will be. `waits`: why it cannot be taken yet. Empty: it can
pub fn draw_view(c: &mut impl Canvas, waits: &str) {
    let b = frame(1, WIDTH / 2, HEIGHT / 2);
    outline(c, b);
    let what = if waits.is_empty() { "Press: photo" } else { waits };
    // a button as the others over the room: panel::Over gives it the ground of the settings
    hint(c, 988, &format!("{what}.  Back: cancel."), TILE_OVER);
}

// ---- what of the photo is on the tile ----

/// How high the frame is on the screen
const HIGH: [i32; 3] = [560, 823, 1040];
const STEP: i32 = 30;

/// The photo that was just taken, over the whole screen, and the frame
pub struct Crop {
    photo: Picture,
    size: usize,
    /// The middle of the frame
    x: i32,
    y: i32,
    /// The joystick is pressed, since then
    pub pressed_at: Option<i64>,
}

/// Around this place, and never beyond the screen
fn frame(size: usize, x: i32, y: i32) -> Area {
    let h = HIGH[size];
    let w = h * W as i32 / H as i32;
    area((x - w / 2).clamp(0, WIDTH - w), (y - h / 2).clamp(0, HEIGHT - h), w, h)
}

fn outline(c: &mut impl Canvas, b: Area) {
    c.outline(b.x - 6, b.y - 6, b.w + 12, b.h + 12, Edge { radius: 34, width: 6 }, ACCENT);
}

fn hint(c: &mut impl Canvas, y: i32, text: &str, ground: u32) {
    let w = c.text_width(Font::Strong, text) + 80;
    let b = area((WIDTH - w) / 2, y, w, 72);
    c.rect(b.x, b.y, b.w, b.h, 24, ground);
    kit::center(c, Font::Strong, b, text, TEXT);
}

impl Crop {
    pub fn new(photo: Picture) -> Self {
        Self { photo, size: 1, x: WIDTH / 2, y: HEIGHT / 2, pressed_at: None }
    }

    fn frame(&self) -> Area {
        frame(self.size, self.x, self.y)
    }

    pub fn step(&mut self, key: Key) {
        let (dx, dy) = match key {
            Key::Left => (-STEP, 0),
            Key::Right => (STEP, 0),
            Key::Up => (0, -STEP),
            Key::Down => (0, STEP),
            _ => return,
        };
        // from where it really is: at the edge it does not go on
        let b = self.frame();
        (self.x, self.y) = (b.x + b.w / 2 + dx, b.y + b.h / 2 + dy);
        let b = self.frame();
        (self.x, self.y) = (b.x + b.w / 2, b.y + b.h / 2);
    }

    /// Smaller, and after the smallest the largest
    pub fn resize(&mut self) {
        self.size = (self.size + HIGH.len() - 1) % HIGH.len();
    }

    /// `holds`: it is told when the joystick is let go
    pub fn draw(&self, c: &mut impl Canvas, craft: &Craft, holds: bool) {
        let (b, p) = (self.frame(), self.photo.clone());
        let what = [b.x, b.y, b.w].into_iter().fold(p.made(), |what, n| mix(what, n as u64));
        let photo = move |x, y, _| {
            let (fx, fy) = (x - b.x, y - b.y);
            if (0..b.w).contains(&fx) && (0..b.h).contains(&fy) {
                return shaded(p.at(x, y, WIDTH, HEIGHT), fy * H as i32 / b.h - SHADE_FROM);
            }
            kit::between(p.at(x, y, WIDTH, HEIGHT), BACK, 165)
        };
        c.paint(what, [0, 0, WIDTH, HEIGHT], Rc::new(photo));
        outline(c, b);
        if self.pressed_at.is_some() {
            // only its two sides: a whole frame would draw all of the photo again before it is used
            [b.x, b.x + b.w - 10].into_iter().for_each(|x| c.rect(x, b.y + 34, 10, b.h - 68, 5, ACCENT));
        }
        let line = |at: i32| b.y + b.h * at / H as i32;
        kit::text(c, Font::Title, b.x + 80, line(182), b.w - 160, &craft.name, TEXT);
        kit::text(c, Font::Strong, b.x + 80, line(236), b.w - 160, &craft.sub(), DIM);
        let size = if holds { "Hold" } else { "Press twice" };
        let y = if b.y + b.h > 970 && b.y > 110 { 24 } else { 988 };
        hint(c, y, &format!("Joystick: move.  {size}: size.  Press: apply.  Back: retake."), PANEL);
    }

    /// What is in the frame, as large as the tile: each pixel is the middle of those that it covers
    pub fn cut(&self) -> Picture {
        let (b, p) = (self.frame(), &self.photo);
        let place = |at: i32, room: i32, n: usize| at as usize * n / room as usize;
        let (left, top) = (place(b.x, WIDTH, p.w), place(b.y, HEIGHT, p.h));
        let (w, h) = (place(b.w, WIDTH, p.w), place(b.h, HEIGHT, p.h));
        let span = |i: usize, n: usize, all: usize| (i * all / n, ((i + 1) * all / n).max(i * all / n + 1));
        let pixel = |i: usize| {
            let ((x0, x1), (y0, y1)) = (span(i % W, W, w), span(i / W, H, h));
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                for q in &p.line(top + y)[left + x0..left + x1] {
                    let q = u32::from(*q);
                    sum = [sum[0] + (q >> 11), sum[1] + (q >> 5 & 63), sum[2] + (q & 31)];
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            let [r, g, b] = sum.map(|s| (s + n / 2) / n);
            (r << 11 | g << 5 | b) as u16
        };
        let pixels: Vec<u16> = (0..W * H).map(pixel).collect();
        Picture::of(W, H, &pixels).expect("W x H of them")
    }
}

pub fn back() -> Vec<Wish> {
    vec![Wish::Go(Place::Craft, aircraft::PICTURE_ROW)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::notes;
    use crate::testing::Folder;

    fn plain(w: usize, h: usize, color: u16) -> Picture {
        Picture::of(w, h, &vec![color; w * h]).unwrap()
    }

    #[test]
    fn kept_read_and_removed_with_the_aircraft() {
        let d = Folder::new("photo");
        let mut photos = Photos::new(d.path("pictures"));
        let (one, two) = (plain(W, H, 0x1234), plain(W, H, 0x4321));
        let keys = [photos.store(&one, 7).unwrap(), photos.store(&two, 7).unwrap()];
        assert!(keys[0] != keys[1] && keys.iter().all(|k| is_key(k)));
        let mut fleet = parse("craft=analog|R5|a\ncraft=analog|R5|b\n");
        (fleet.crafts[0].picture, fleet.crafts[1].picture) = (keys[0].clone(), keys[1].clone());
        assert_eq!(parse(&fleet.text()), fleet);
        photos.only(fleet.crafts.iter());
        assert_eq!((photos.of(&fleet.crafts[0]), photos.of(&fleet.crafts[1])), (Some(&one), Some(&two)));
        assert_eq!(photos.of(&Craft::default()), None);
        d.put("pictures/other.txt", "not ours", 1);
        photos.tidy(&fleet.without(0), &[]).unwrap();
        photos.only([].iter());
        photos.only(fleet.crafts.iter());
        assert_eq!((photos.of(&fleet.crafts[0]), photos.of(&fleet.crafts[1])), (None, Some(&two)));
        assert!(d.path("pictures/other.txt").exists());
    }

    /// A copy of a damaged list keeps the photos that are named in it, also where it was cut off in the middle of a name
    #[test]
    fn those_in_a_copy_stay() {
        let d = Folder::new("photo-copies");
        let mut photos = Photos::new(d.path("pictures"));
        let key = |n: u8| format!("{n:x}123456789abcdef");
        (1..=6).for_each(|n| d.put(&format!("pictures/{}.tgp", key(n)), "x", 1));
        let there = || (1..=6).filter(|n| d.path(&format!("pictures/{}.tgp", key(*n))).exists()).collect::<Vec<u8>>();
        let fleet = parse(&format!("craft=analog|R5|a\npicture={}\n", key(1)));
        let list = d.path("aircraft");
        let mut tidy = |fleet: &Fleet| notes::copies(&list).and_then(|copies| photos.tidy(fleet, &copies));
        d.put("aircraft.broken", &format!("craft=analog|R5|b\npicture={}\ncraft=analog|R5|c\npicture={}", key(2), &key(3)[..5]), 1);
        // the first one may be gone, and its number be free
        d.put("aircraft.broken7", &format!("\0\0\0picture={}\n", key(4)), 1);
        d.put("aircraft.own.broken", &format!("picture={}\n", key(5)), 1);
        tidy(&fleet).unwrap();
        assert_eq!(there(), [1, 2, 3, 4]);
        // cut off right behind the word: nobody knows whose
        d.put("aircraft.broken2", "craft=analog|R5|b\npicture=\0\0\0\0", 1);
        tidy(&Fleet::default()).unwrap();
        assert_eq!(there(), [1, 2, 3, 4]);
        fs::remove_file(d.path("aircraft.broken2")).unwrap();
        // a copy that cannot be read: nobody knows, either
        fs::create_dir(d.path("aircraft.broken3")).unwrap();
        assert!(tidy(&Fleet::default()).is_err() && there() == [1, 2, 3, 4]);
        fs::remove_dir(d.path("aircraft.broken3")).unwrap();
        tidy(&Fleet::default()).unwrap();
        assert_eq!(there(), [2, 3, 4]);
        ["aircraft.broken", "aircraft.broken7"].iter().for_each(|f| fs::remove_file(d.path(f)).unwrap());
        tidy(&Fleet::default()).unwrap();
        assert!(there().is_empty());
    }

    #[test]
    fn beside_the_page_there_is_a_photo_or_nothing() {
        let d = Folder::new("beside");
        let mut h = Home { fleet: parse("craft=analog|R5|a\n"), craft: Some(0), photos: Photos::new(d.path("pictures")), ..Home::default() };
        let drawn = |h: &Home| {
            let mut c = crate::testing::Shapes::default();
            draw_beside(&mut c, h);
            c.grounds.len()
        };
        assert_eq!(drawn(&h), 0);
        h.fleet.crafts[0].picture = h.photos.store(&plain(W, H, 7), 1).unwrap();
        h.photos.only(h.fleet.crafts.iter());
        assert!(drawn(&h) > 0);
        fs::remove_dir_all(d.path("pictures")).unwrap();
        h.photos.only([].iter());
        h.photos.only(h.fleet.crafts.iter());
        assert_eq!(drawn(&h), 0, "not readable");
    }

    /// "Panel transparency" and "Panel darkness" count for the hint over the front camera, too, and the picture is blurred below it
    #[test]
    fn the_hint_over_the_camera_is_a_panel_as_the_others() {
        use crate::behind::Tint;
        use crate::panel::Over;
        for (through, alpha) in [("0", 255), ("60", 102), ("100", 0)] {
            let mut c = crate::testing::Shapes::default();
            let tint = Tint::from_settings("80", through);
            let mut over = Over { tint, bare: true, ..Over::new(&mut c, true) };
            draw_view(&mut over, "");
            assert_eq!(over.buttons.len(), 1);
            assert_eq!(c.grounds.iter().map(|(_, color)| (*color, color >> 24)).collect::<Vec<_>>(), [(tint.button(false), alpha)], "{through}");
        }
    }

    #[test]
    fn a_key_is_no_path() {
        let of = |key: &str| parse(&format!("craft=analog|R5|a\npicture={key}\n")).crafts[0].picture.clone();
        assert_eq!(of("0123456789abcdef"), "0123456789abcdef");
        for bad in ["", "../../etc/passwd", "0123456789ABCDEF", "0123456789abcde", "0123456789abcdef0"] {
            assert_eq!(of(bad), "", "{bad}");
        }
        assert!(parse("picture=0123456789abcdef\n").crafts.is_empty());
    }

    #[test]
    fn the_frame_stays_on_the_photo() {
        let mut crop = Crop::new(plain(1280, 720, 0xf800));
        for size in 0..HIGH.len() {
            for key in [Key::Left, Key::Up, Key::Right, Key::Down] {
                (0..100).for_each(|_| crop.step(key));
                let b = crop.frame();
                assert!(b.x >= 0 && b.y >= 0 && b.x + b.w <= WIDTH && b.y + b.h <= HEIGHT, "{size} {key:?}");
                assert_eq!(crop.cut(), plain(W, H, 0xf800));
            }
            crop.resize();
        }
        // at the edge one step back is seen at once
        (0..100).for_each(|_| crop.step(Key::Left));
        crop.step(Key::Right);
        assert_eq!(crop.frame().x, STEP);
    }

    #[test]
    fn what_is_in_the_frame_is_on_the_tile() {
        // the left half is red, the right one blue; the frame stands in the middle
        let pixels: Vec<u16> = (0..1280 * 720).map(|i| if i % 1280 < 640 { 0xf800 } else { 0x001f }).collect();
        let cut = Crop::new(Picture::of(1280, 720, &pixels).unwrap()).cut();
        assert_eq!((cut.line(9)[W / 2 - 2], cut.line(9)[W / 2 + 2]), (0xf800, 0x001f));
    }

    #[test]
    fn a_camera_that_shows_nothing_gives_no_photo() {
        let room: Vec<u16> = (0..1280 * 720).map(|i: i32| (i % 32 * 32) as u16).collect();
        assert!(taken(1280, 720, &room).is_some());
        assert_eq!(taken(1280, 720, &vec![0x1084; 1280 * 720]), None, "one colour");
        // a narrow view that shows nothing, with black beside it
        let bars: Vec<u16> = (0..1280 * 720).map(|i| if (200..1080).contains(&(i % 1280)) { 0x1084 } else { 0 }).collect();
        assert_eq!(taken(1280, 720, &bars), None);
        assert_eq!((taken(1280, 700, &room[..1280 * 700]), taken(1280, 720, &room[1..]), taken(0, 0, &[])), (None, None, None));
    }

    #[test]
    fn only_a_picture_as_large_as_the_tile_is_taken_from_the_web_page() {
        let good = plain(W, H, 0x1234);
        assert_eq!(sent(&good.bytes()), Some(good.clone()));
        let long = [good.bytes(), vec![0]].concat();
        for bad in [&plain(W - 1, H, 0).bytes()[..], &plain(H, W, 0).bytes(), &long[..long.len() - 2], &long, b"TGP1", b"", b"\xff\xd8\xff\xe1Exif"] {
            assert_eq!(sent(bad), None);
        }
    }

    /// Pressed: the frame's sides, and nothing that would draw the photo again
    #[test]
    fn a_press_on_the_frame_is_seen() {
        let photo = Picture::of(1280, 720, &vec![0; 1280 * 720]).unwrap();
        let mut crop = Crop::new(photo);
        let craft = Craft::default();
        let grounds = |crop: &Crop| {
            let mut c = crate::testing::Shapes::default();
            crop.draw(&mut c, &craft, true);
            c.grounds
        };
        let before = grounds(&crop);
        crop.pressed_at = Some(1);
        let now = grounds(&crop);
        let more: Vec<_> = now.iter().filter(|g| !before.contains(g)).collect();
        assert!(more.len() == 2 && more.iter().all(|(b, color)| b.w == 10 && *color == ACCENT), "{more:?}");
    }

    #[test]
    fn taken_again_and_removed() {
        let mut h = Home { fleet: parse("craft=analog|R5|a\n"), craft: Some(0), ..Home::default() };
        let rows = |h: &Home| page(h).rows.iter().map(|r| r.label.clone().unwrap_or_default().into_owned()).collect::<Vec<_>>();
        assert_eq!(rows(&h), ["Take photo"]);
        assert_eq!((press(&h, TAKE, Key::Ok), press(&h, TAKE, Key::Left), press(&h, REMOVE, Key::Ok)), (vec![Wish::TakePhoto], vec![], vec![]));
        h.fleet.crafts[0].picture = "0123456789abcdef".into();
        assert_eq!(rows(&h), ["Photo", "Retake photo", "Remove photo"], "its file is gone");
        let [Wish::Keep(fleet)] = &press(&h, REMOVE, Key::Ok)[..] else { panic!() };
        assert_eq!((&*fleet.crafts[0].picture, &*fleet.crafts[0].name), ("", "a"));
        h.craft = None;
        assert_eq!((page(&h).rows.len(), press(&h, TAKE, Key::Ok)), (0, vec![]));
    }
}
