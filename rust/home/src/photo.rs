//! The user's own photo of an aircraft, on its tile. Taken with the front cameras of the goggles, cut out here, and kept in Home's own
//! folder as a file per photo; the aircraft's line in the list names it (fleet.rs).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use home_ui::{tg, Canvas, Edge, Font, Key, HEIGHT, WIDTH};

use crate::fleet::{Craft, Fleet};
use crate::home::{Home, Place, Wish};
use crate::kit::{self, area, Area, ACCENT, BACK, DIM, TEXT};
use crate::previews::Picture;
use crate::rows::{Page, Row};
use crate::{aircraft, first, list::gone};

/// As large as the tile
const W: usize = 417;
const H: usize = 286;
/// The most that a camera gives
const CAMERA: (usize, usize) = (1920, 1080);
/// The name of a file: so many letters and digits
const KEY: usize = 16;
const PANEL: u32 = 0xe60e_1316;
/// From this line of the tile on it gets darker, for the text
const SHADE_FROM: i32 = 150;

const OWN: i32 = 1;
const TAKE: i32 = 2;
const DRAWING: i32 = 3;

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

    /// Removes the photos that no aircraft has. Only after the list was saved
    pub fn tidy(&mut self, fleet: &Fleet) -> io::Result<()> {
        let files = match fs::read_dir(&self.folder) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            files => files?,
        };
        for path in files.flatten().map(|f| f.path()) {
            let ours = path.extension().is_some_and(|end| end == "tgp" || end == "new");
            let named = |c: &Craft| self.file(&c.picture) == path;
            if ours && !fleet.crafts.iter().any(named) {
                fs::remove_file(&path)?;
            }
        }
        Ok(())
    }
}

/// What the camera gave, as wide as the screen is
pub fn taken(file: &Path) -> Option<Picture> {
    Picture::parse(&fs::read(file).ok()?, CAMERA).filter(|p| p.w * HEIGHT as usize == p.h * WIDTH as usize)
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
    c.paint(b.x, b.y, b.w, b.h, &|x, y, was| kit::cover(was, shaded(p.at(x + (w - b.w) / 2, y, w, b.h), y - SHADE_FROM), inside(x, y, b, r)));
}

// ---- the page "Picture" ----

/// The row of an aircraft's page that leads here; none when there is nothing to choose
pub fn row<'a>(h: &Home, id: i32, c: &Craft) -> Option<Row<'a>> {
    (h.camera || !c.picture.is_empty()).then(|| Row::new(id, "Tile image").value(if c.picture.is_empty() { "Drawing" } else { "My photo" }))
}

pub fn page<'a>(h: &'a Home) -> Page<'a> {
    let Some((_, c)) = h.edited() else { return gone() };
    let own = !c.picture.is_empty();
    let mut page = Page::new(format!("Tile image: {}", c.name), "Tile image");
    (page.x, page.w) = (130, 1080);
    if own {
        page.rows.push(Row::new(OWN, "My photo").value(if h.photos.of(c).is_some() { "Shown" } else { "Not readable" }));
    }
    if h.camera {
        let label = if own { "Take another photo" } else { "Take a photo" };
        page.rows.push(Row::new(TAKE, label).help("Front camera"));
    }
    page.rows.push(Row::new(DRAWING, "Drawing").help(if own { "Removes photo" } else { "" }).value(if own { "" } else { "Shown" }));
    page
}

/// Beside its rows: the tile
pub fn draw_beside(c: &mut impl Canvas, h: &Home) {
    let Some((_, craft)) = h.edited() else { return };
    let b = area(1310, 228, W as i32, H as i32);
    first::draw_craft(c, h, craft, b, false);
    c.text(Font::Small, b.x, b.y + b.h + 22, "Preview", DIM);
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    match (id, h.edited()) {
        _ if key != Key::Ok => vec![],
        (TAKE, _) => vec![Wish::TakePhoto],
        (DRAWING, Some((i, c))) if !c.picture.is_empty() => {
            vec![Wish::Keep(Box::new(h.fleet.with(i, Craft { picture: String::new(), ..c.clone() })))]
        }
        _ => vec![],
    }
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

fn hint(c: &mut impl Canvas, y: i32, text: &str) {
    let w = c.text_width(Font::Strong, text) + 80;
    let b = area((WIDTH - w) / 2, y, w, 72);
    c.rect(b.x, b.y, b.w, b.h, 24, PANEL);
    kit::center(c, Font::Strong, b, text, TEXT);
}

impl Crop {
    pub fn new(photo: Picture) -> Self {
        Self { photo, size: 1, x: WIDTH / 2, y: HEIGHT / 2, pressed_at: None }
    }

    fn frame(&self) -> Area {
        let h = HIGH[self.size];
        let w = h * W as i32 / H as i32;
        area((self.x - w / 2).clamp(0, WIDTH - w), (self.y - h / 2).clamp(0, HEIGHT - h), w, h)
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
        let (b, p) = (self.frame(), &self.photo);
        c.paint(0, 0, WIDTH, HEIGHT, &|x, y, _| {
            let (fx, fy) = (x - b.x, y - b.y);
            if (0..b.w).contains(&fx) && (0..b.h).contains(&fy) {
                return shaded(p.at(x, y, WIDTH, HEIGHT), fy * H as i32 / b.h - SHADE_FROM);
            }
            kit::between(p.nearest(x, y, WIDTH, HEIGHT), BACK, 165)
        });
        c.outline(b.x - 6, b.y - 6, b.w + 12, b.h + 12, Edge { radius: 34, width: 6 }, ACCENT);
        let line = |at: i32| b.y + b.h * at / H as i32;
        kit::text(c, Font::Title, b.x + 80, line(182), b.w - 160, &craft.name, TEXT);
        kit::text(c, Font::Strong, b.x + 80, line(236), b.w - 160, &craft.sub(), DIM);
        let size = if holds { "Hold" } else { "Press twice" };
        let y = if b.y + b.h > 970 && b.y > 110 { 24 } else { 988 };
        hint(c, y, &format!("Joystick: move.  {size}: size.  Press: apply.  Back: cancel."));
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
                for q in &p.pixels[(top + y) * p.w + left + x0..(top + y) * p.w + left + x1] {
                    let q = u32::from(*q);
                    sum = [sum[0] + (q >> 11), sum[1] + (q >> 5 & 63), sum[2] + (q & 31)];
                }
            }
            let n = ((x1 - x0) * (y1 - y0)) as u32;
            let [r, g, b] = sum.map(|s| (s + n / 2) / n);
            (r << 11 | g << 5 | b) as u16
        };
        Picture { w: W, h: H, pixels: (0..W * H).map(pixel).collect() }
    }
}

pub fn back() -> Vec<Wish> {
    vec![Wish::Go(Place::Craft, aircraft::PICTURE_ROW)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::testing::Folder;

    fn plain(w: usize, h: usize, color: u16) -> Picture {
        Picture { w, h, pixels: vec![color; w * h] }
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
        photos.tidy(&fleet.without(0)).unwrap();
        photos.only([].iter());
        photos.only(fleet.crafts.iter());
        assert_eq!((photos.of(&fleet.crafts[0]), photos.of(&fleet.crafts[1])), (None, Some(&two)));
        assert!(d.path("pictures/other.txt").exists());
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
        let pixels = (0..1280 * 720).map(|i| if i % 1280 < 640 { 0xf800 } else { 0x001f }).collect();
        let cut = Crop::new(Picture { w: 1280, h: 720, pixels }).cut();
        assert_eq!((cut.pixels[W / 2 - 2], cut.pixels[W / 2 + 2]), (0xf800, 0x001f));
    }
}
