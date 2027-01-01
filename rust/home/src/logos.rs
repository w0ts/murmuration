//! The receivers' logos on the first page. A small file for each, made ready beforehand: cut out, coloured for a dark ground, and as large as
//! it is drawn. All are read once, when Home starts. Of a receiver without such a file the name is written.
//!
//! In the version are only those whose licence lets them be passed on (mods/home/NOTICE). Others lie in Home's own folder on the goggles.

use std::array;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use home_ui::redraw::mix;
use home_ui::{Canvas, Font};

use crate::channels::Source;
use crate::kit;
use crate::panel::LETTER_EDGE;

/// "TGL1", then width, height, and how many lines there are above the foot of the letters: two bytes each. Then the pixels line by line as
/// 0xAARRGGBB with straight alpha, all of it little endian
const MAGIC: &[u8] = b"TGL1";
const HEAD: usize = 10;
/// The largest one
const W: usize = 200;
const H: usize = 56;
/// From the top of a line of `Font::Strong` to the foot of its letters
const FOOT: i32 = 34;
/// The most above that foot and below it: it stays on its tile, and off the line below
const ABOVE: usize = 40;
const BELOW: usize = 11;
/// Between a logo and the word behind it
const GAP: i32 = 14;

/// By `Source as usize`
const NAMES: [&str; 4] = ["dji", "analog", "fpvos", "hdzero"];

#[derive(Clone, Debug, PartialEq, Eq)]
struct Logo {
    w: usize,
    h: usize,
    foot: i32,
    pixels: Rc<[u32]>,
    /// A hash of all that, for [`Canvas::paint`]
    made: u64,
}

impl Logo {
    fn parse(b: &[u8]) -> Option<Self> {
        let (head, body) = b.split_at_checked(HEAD)?;
        let side = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
        let (w, h, foot) = (side(4), side(6), side(8));
        if !head.starts_with(MAGIC) || !(1..=W).contains(&w) || !(1..=H).contains(&h) || foot > h.min(ABOVE) || h - foot > BELOW || body.len() != w * h * 4 {
            return None;
        }
        let pixels: Rc<[u32]> = body.as_chunks().0.iter().copied().map(u32::from_le_bytes).collect();
        let made = pixels.iter().fold(mix(w as u64, h as u64), |made, p| mix(made, u64::from(*p)));
        Some(Self { w, h, foot: foot as i32, pixels, made })
    }

    fn read(file: &Path) -> Option<Self> {
        let mut b = Vec::new();
        File::open(file).ok()?.take((HEAD + W * H * 4 + 1) as u64).read_to_end(&mut b).ok()?;
        Self::parse(&b)
    }

    /// Of 255: how far the edge covers this pixel, as `Canvas::edged` lays one round letters. The files have an empty line all round for it
    fn edge(&self, x: usize, y: usize) -> u32 {
        let of = |x: usize, y: usize| if x < self.w && y < self.h { self.pixels[y * self.w + x] >> 24 } else { 0 };
        let round = [(0, 0), (2, 0), (0, 2), (2, 2)].map(|(dx, dy)| (x + dx).checked_sub(1).zip((y + dy).checked_sub(1)).map_or(0, |(x, y)| of(x, y)));
        round.into_iter().max().unwrap_or(0) * (LETTER_EDGE >> 24) / 255
    }

    /// Its letters stand on the line `foot`
    fn draw(&self, c: &mut impl Canvas, x: i32, foot: i32) {
        // 255 is all of it
        let part = |alpha: u32| alpha + (alpha >> 7);
        let (own, has_edge) = (self.clone(), c.has_edges());
        let paint = move |x: i32, y: i32, was: u32| {
            let (x, y) = (x as usize, y as usize);
            let p = own.pixels[y * own.w + x];
            let below = if has_edge { kit::cover(was, LETTER_EDGE, part(own.edge(x, y))) } else { was };
            kit::cover(below, p, part(p >> 24))
        };
        c.paint(mix(self.made, u64::from(has_edge)), [x, foot - self.foot, self.w as i32, self.h as i32], Rc::new(paint));
    }
}

/// None at all: every receiver has its name
#[derive(Clone, Debug, Default)]
pub struct Logos(Rc<[Option<Logo>; NAMES.len()]>);

impl Logos {
    /// `own`: Home's folder for them on the goggles, which counts first. `ours`: where that of this name is in the version
    pub fn read(own: &Path, ours: impl Fn(&str) -> PathBuf) -> Self {
        let one = |name: &str| Logo::read(&own.join(format!("{name}.tgl"))).or_else(|| Logo::read(&ours(name)));
        Self(Rc::new(array::from_fn(|i| one(NAMES[i]))))
    }

    /// The head of a receiver's tile: its logo with `name`, or alone where it is that name in letters. `more`: a word behind the name
    pub fn head(&self, c: &mut impl Canvas, source: Source, more: &str, [x, y, w]: [i32; 3]) {
        let name = source.about().name;
        let (at, said) = match &self.0[source as usize] {
            Some(logo) => {
                logo.draw(c, x, y + FOOT);
                let is_name = matches!(source, Source::Dji | Source::Fpvos);
                (logo.w as i32 + GAP, if is_name { more.into() } else { with(name, more) })
            }
            None => (0, with(name, more)),
        };
        if !said.is_empty() {
            kit::text(c, Font::Strong, x + at, y, w - at, &said, kit::TEXT);
        }
    }
}

fn with(name: &str, more: &str) -> String {
    [name, more].join(" ").trim_end().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use home_ui::{Edge, Pixels};

    fn file(w: u16, h: u16, foot: u16, color: u32) -> Vec<u8> {
        let head = [w, h, foot].into_iter().flat_map(u16::to_le_bytes);
        let body = std::iter::repeat_n(color, usize::from(w) * usize::from(h)).flat_map(u32::to_le_bytes);
        MAGIC.iter().copied().chain(head).chain(body).collect()
    }

    /// What is written and what is painted, and where
    #[derive(Default)]
    struct Seen(Vec<(String, i32)>, Vec<([i32; 4], u32)>);

    impl Canvas for Seen {
        fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
        fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
        fn text(&mut self, _: Font, x: i32, _: i32, text: &str, _: u32) {
            self.0.push((text.into(), x));
        }
        fn text_width(&mut self, _: Font, text: &str) -> i32 {
            10 * text.len() as i32
        }
        fn line_height(&mut self, _: Font) -> i32 {
            40
        }
        fn wipe(&mut self, _: [i32; 4]) {}
        fn paint(&mut self, _: u64, area: [i32; 4], f: Pixels) {
            // its last pixel, too
            f(area[2] - 1, area[3] - 1, 0);
            self.1.push((area, f(0, 0, 0xff00_0000)));
        }
    }

    fn seen(logos: &Logos, of: Source, more: &str) -> (Vec<(String, i32)>, Vec<([i32; 4], u32)>) {
        let mut c = Seen::default();
        logos.head(&mut c, of, more, [100, 200, 275]);
        (c.0, c.1)
    }

    #[test]
    fn without_a_file_there_is_the_name() {
        let none = Logos::default();
        for source in Source::ALL {
            assert_eq!(seen(&none, source, ""), (vec![(source.about().name.into(), 100)], vec![]));
        }
        assert_eq!(seen(&none, Source::Dji, "legacy").0, [("DJI legacy".into(), 100)]);
    }

    #[test]
    fn a_logo_beside_the_name_or_in_its_place() {
        let f = Folder::new("logos");
        for name in NAMES {
            f.put(&format!("own/{name}.tgl"), file(40, 30, 28, 0xffff_ffff), 1);
        }
        let all = Logos::read(&f.path("own"), |_| f.path("none"));
        let place = [100, 200 + FOOT - 28, 40, 30];
        for (of, more, said) in
            [(Source::Analog, "", "Analog"), (Source::Hdzero, "", "HDZero"), (Source::Fpvos, "", ""), (Source::Dji, "", ""), (Source::Dji, "legacy", "legacy")]
        {
            let words = if said.is_empty() { vec![] } else { vec![(said.to_owned(), 100 + 40 + GAP)] };
            assert_eq!(seen(&all, of, more), (words, vec![(place, 0xffff_ffff)]), "{of:?} {more}");
        }
    }

    #[test]
    fn the_goggles_own_one_counts_first() {
        let f = Folder::new("logos-own");
        f.put("own/fpvos.tgl", file(10, 10, 10, 0xff11_1111), 1);
        f.put("own/analog.tgl", "broken", 1);
        for name in ["fpvos", "analog"] {
            f.put(&format!("ours/{name}.tgl"), file(20, 20, 20, 0xff22_2222), 1);
        }
        let all = Logos::read(&f.path("own"), |name| f.path(&format!("ours/{name}.tgl")));
        assert_eq!(seen(&all, Source::Fpvos, "").1[0].1, 0xff11_1111);
        assert_eq!(seen(&all, Source::Analog, "").1[0].1, 0xff22_2222);
        assert_eq!(seen(&all, Source::Hdzero, "").0, [("HDZero".into(), 100)]);
    }

    #[test]
    fn only_whole_files() {
        let good = file(40, 30, 28, 0x8011_2233);
        assert!(Logo::parse(&good).is_some());
        let longer = [&good[..], &[0]].concat();
        for bad in [&good[..good.len() - 1], &longer, &good[..5], b"", &file(0, 0, 0, 0), &file(201, 1, 1, 0), &file(1, 57, 1, 0), &file(4, 4, 5, 0)] {
            assert_eq!(Logo::parse(bad), None);
        }
        assert_eq!(Logo::parse(&[b"TGP1", &good[4..]].concat()), None);
    }

    /// Whatever is in the file: none or a logo that can be drawn, and never more memory than the largest one takes
    #[test]
    fn any_file_at_all() {
        let f = Folder::new("logos-any");
        let good = file(W as u16, (ABOVE + BELOW) as u16, ABOVE as u16, 0x8011_2233);
        let mut huge = good.clone();
        huge.resize(5_000_000, 0xff);
        let mut all: Vec<Vec<u8>> = (0..good.len()).step_by(997).chain(0..=HEAD).map(|n| good[..n].to_vec()).collect();
        all.extend([huge, vec![0xff; 10], vec![0xff; 5000], [MAGIC, &[0xff; 6]].concat(), file(40, 30, 0, 0), file(40, 50, 50, 0)]);
        for (at, b) in all.into_iter().enumerate() {
            f.put(&format!("own/{at}.tgl"), b, 1);
            assert_eq!(Logo::read(&f.path(&format!("own/{at}.tgl"))), None, "{at}");
        }
        f.put("own/fpvos.tgl/is/a/folder", "", 1);
        f.put("own/dji.tgl", good, 1);
        let logos = Logos::read(&f.path("own"), |_| f.path("none"));
        assert_eq!(seen(&logos, Source::Fpvos, "").0, [("fpvOS".into(), 100)]);
        let (words, painted) = seen(&logos, Source::Dji, "legacy");
        assert_eq!((words, painted.len()), (vec![("legacy".into(), 100 + W as i32 + GAP)], 1));
        assert_eq!(Logos::read(&f.path("no/such/folder"), |_| f.path("none")).0.iter().flatten().count(), 0);
    }

    /// White on a white wall: as the name would, it has a dark edge there, and nowhere else
    #[test]
    fn an_edge_over_a_picture() {
        let mut logo = Logo::parse(&file(5, 5, 5, 0)).unwrap();
        logo.pixels = (0..25).map(|i| if i == 12 { 0xffff_ffff } else { 0 }).collect();
        let wall = 0xffff_ffff;
        for (over, corner) in [(false, wall), (true, kit::cover(wall, LETTER_EDGE, 256 * (LETTER_EDGE >> 24) / 255))] {
            struct One(Vec<u32>);
            impl Canvas for One {
                fn rect(&mut self, _: i32, _: i32, _: i32, _: i32, _: i32, _: u32) {}
                fn outline(&mut self, _: i32, _: i32, _: i32, _: i32, _: Edge, _: u32) {}
                fn text(&mut self, _: Font, _: i32, _: i32, _: &str, _: u32) {}
                fn text_width(&mut self, _: Font, _: &str) -> i32 {
                    0
                }
                fn line_height(&mut self, _: Font) -> i32 {
                    0
                }
                fn wipe(&mut self, _: [i32; 4]) {}
                fn paint(&mut self, _: u64, [_, _, w, h]: [i32; 4], f: Pixels) {
                    self.0 = (0..w * h).map(|i| f(i % w, i / w, u32::MAX)).collect();
                }
            }
            let mut c = One(vec![]);
            logo.draw(&mut crate::panel::Over::new(&mut c, over), 0, 5);
            let near = |a: u32, b: u32| (a & 255).abs_diff(b & 255) <= 1;
            assert!(near(c.0[6], corner) && [0, 7, 12].iter().all(|i| c.0[*i] == wall), "{over}: {:x?}", c.0);
        }
    }

    /// Those whose licence lets them be passed on, and no others
    #[test]
    fn what_is_in_the_version() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../mods/home/assets");
        let names = std::fs::read_dir(&assets).unwrap().flatten().map(|f| f.file_name().into_string().unwrap());
        let mut all: Vec<String> = names.filter(|n| n.ends_with(".tgl")).collect();
        all.sort();
        assert_eq!(all, ["logo-fpvos.tgl"]);
        assert!(all.iter().all(|n| Logo::read(&assets.join(n)).is_some()));
    }
}
