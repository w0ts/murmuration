//! Pictures to look at: our left panel over a DJI drone's picture, with a made-up drone. dji_panels <folder> <picture, 1920x1080 RGB>

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use home_pages::dji_panel::{Panel, Sees};
use home_pages::home::Home;
use home_pages::link::DjiLink;
use home_pages::recorder::Recorder;
use home_pages::sections;
use home_ui::{Canvas, Edge, Font, Key, Pixels, Screen, HEIGHT, WIDTH};

type Error = Box<dyn std::error::Error>;
const NOW: i64 = 100_000;

/// On the goggles a panel is a picture of its own, and DJI's is seen through what it leaves empty. Here both are one
struct Through<'c, C: Canvas>(&'c mut C);

impl<C: Canvas> Canvas for Through<'_, C> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        self.0.rect(x, y, w, h, radius, color);
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        self.0.outline(x, y, w, h, edge, color);
    }
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32) {
        self.0.text(font, x, y, text, color);
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32 {
        self.0.text_width(font, text)
    }
    fn line_height(&mut self, font: Font) -> i32 {
        self.0.line_height(font)
    }
    fn wipe(&mut self, _: [i32; 4]) {}
    fn paint(&mut self, what: u64, area: [i32; 4], f: Pixels) {
        self.0.paint(what, area, f);
    }
}

fn save(c: &mut impl Canvas, file: &Path) -> Result<(), Error> {
    let px = c.pixels(0, 0, 0, 0).ok_or("no pixels")?;
    let all: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    let mut f = fs::File::create(file)?;
    write!(f, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    f.write_all(&all)?;
    Ok(())
}

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let (folder, photo) = (args.next().ok_or("a folder")?, fs::read(args.next().ok_or("a picture")?)?);
    if photo.len() != (WIDTH * HEIGHT * 3) as usize {
        return Err("the picture is not 1920x1080 RGB".into());
    }
    let mut screen = Screen::unseen(c"dji-panels").ok_or("no canvas")?;
    for (name, armed, keys) in [("1-left", false, &[][..]), ("2-left-armed", true, &[Key::Down, Key::Ok])] {
        let link = DjiLink { linked: Some(true), armed: Some(armed), signal: Some(4), aircraft: "Heron".into(), ..DjiLink::default() };
        let sees = Sees { now: NOW, link, sections: sections::of(&Home::default()), ..Sees::default() };
        let mut panel = Panel::open(Recorder::default(), NOW);
        for key in keys {
            panel.key(&sees, *key);
        }
        let c = screen.canvas();
        let px = c.pixels(0, 0, WIDTH, HEIGHT).ok_or("no pixels")?;
        px.iter_mut().zip(photo.as_chunks::<3>().0).for_each(|(p, [r, g, b])| *p = u32::from_be_bytes([255, *r, *g, *b]));
        // without the strip: core.display takes it away while a panel is open (overlay_blocked)
        panel.draw(&mut Through(c), &sees);
        save(c, &folder.join(format!("{name}.ppm")))?;
    }
    Ok(())
}
