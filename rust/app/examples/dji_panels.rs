//! Pictures to look at: our panels over a DJI aircraft's picture, with a made-up aircraft. dji_panels <folder> <picture, 1920x1080 RGB>

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use home_pages::channels::Source;
use home_pages::dji_panel::{Panel, Sees, Side};
use home_pages::fleet::Craft;
use home_pages::link::DjiLink;
use home_pages::recorder::Recorder;
use home_ui::{Canvas, Edge, Font, Key, Screen, HEIGHT, WIDTH};

type Error = Box<dyn std::error::Error>;
const NOW: i64 = 100_000;
const CAMERA: &str = "mode=1\nmode.all=Auto|Pro\nev=1\nev.all=-0.3|0|+0.3\nev.locked=1\niso=2\niso.all=100|200|400|800|1600|3200|6400\nshutter=4\nshutter.all=1/50|1/60|1/100|1/120|1/240|1/500|1/1000|1/2000\nwb=36\nwb.all=";
const LINK: &str = "tried=0\nchannel=2\nchannel.all=1|2|3|4|5|6|7\nchoice=1\nchoice.all=DJI chooses|By hand\nband=2\nband.all=Both|2.4 GHz|5.8 GHz\nbandwidth=2\nbandwidth.all=60 MHz|40 MHz|20 MHz|10 MHz\nrace=0\nrace.all=Off|On\npower=3\n";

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
    fn paint(&mut self, x: i32, y: i32, w: i32, h: i32, f: &dyn Fn(i32, i32, u32) -> u32) {
        self.0.paint(x, y, w, h, &|x, y, was| match f(x, y, was) {
            0 => was,
            new => new,
        });
    }
}

fn save(c: &mut impl Canvas, file: &Path) -> Result<(), Error> {
    let all = std::cell::RefCell::new(Vec::with_capacity((WIDTH * HEIGHT * 3) as usize));
    c.paint(0, 0, WIDTH, HEIGHT, &|_, _, p| {
        all.borrow_mut().extend([(p >> 16) as u8, (p >> 8) as u8, p as u8]);
        p
    });
    let mut f = fs::File::create(file)?;
    write!(f, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    f.write_all(&all.into_inner())?;
    Ok(())
}

fn main() -> Result<(), Error> {
    let mut args = std::env::args().skip(1).map(PathBuf::from);
    let (folder, photo) = (args.next().ok_or("a folder")?, fs::read(args.next().ok_or("a picture")?)?);
    if photo.len() != (WIDTH * HEIGHT * 3) as usize {
        return Err("the picture is not 1920x1080 RGB".into());
    }
    let root = folder.join("made-up");
    fs::create_dir_all(root.join("run/radio"))?;
    let kelvin: Vec<String> = (20..=100).map(|n| format!("{n}00 K")).collect();
    let camera = format!("{CAMERA}Auto|{}\neis=1\neis.all=Off|RockSteady|HorizonSteady\nsharp=1\nsharp.all=-1|0|+1\n", kelvin.join("|"));
    let write = |armed: bool| -> std::io::Result<()> {
        let put = |name: &str, text: &str| fs::write(root.join("run/radio").join(name), format!("boot=b\nseq=0\n{text}at={NOW}\n"));
        put("dji_has", "brightness=3\ndefog=0\n")?;
        put("dji_camera", &format!("{camera}{}", if armed { "eis.locked=1\n" } else { "" }))?;
        put("dji_link", LINK)
    };
    let craft = |source, name: &str, channel: &str| Craft { source, name: name.into(), channel: channel.into(), ..Craft::default() };
    let crafts = [craft(Source::Dji, "Heron", ""), craft(Source::Analog, "Swift 75", "R5"), craft(Source::Fpvos, "Martin", "CH 15")];
    let mut screen = Screen::unseen(c"dji-panels").ok_or("no canvas")?;
    let scenes: [(&str, Side, bool, &[Key]); 7] = [
        ("1-down", Side::Down, true, &[]),
        ("2-down-iso", Side::Down, true, &[Key::Right, Key::Right, Key::Right, Key::Right, Key::Up]),
        ("3-down-end", Side::Down, true, &[Key::Right; 8]),
        ("4-right", Side::Right, false, &[]),
        ("5-right-list", Side::Right, false, &[Key::Ok, Key::Down]),
        ("6-right-armed", Side::Right, true, &[Key::Down, Key::Down]),
        ("7-down-battery", Side::Down, true, &[]),
    ];
    for (name, side, armed, keys) in scenes {
        write(armed)?;
        let link = DjiLink { linked: Some(true), armed: Some(armed), signal: Some(4), aircraft: "Heron".into(), ..DjiLink::default() };
        let low = name.ends_with("battery").then_some(12);
        let sees = Sees { now: NOW, link, crafts: &crafts, battery: Some(low.unwrap_or(76)), low, card: true, on: [true; 3], ..Sees::default() };
        let mut panel = Panel::open(side, Recorder { root: root.clone(), boot: "b".into(), ..Recorder::default() }, NOW);
        panel.tick(&sees);
        for key in keys {
            panel.key(&sees, *key);
        }
        let c = screen.canvas();
        c.paint(0, 0, WIDTH, HEIGHT, &|x, y, _| {
            let p = ((y * WIDTH + x) * 3) as usize;
            u32::from_be_bytes([255, photo[p], photo[p + 1], photo[p + 2]])
        });
        // without the strip: core.display takes it away while a panel is open (overlay_blocked)
        panel.draw(&mut Through(c), &sees);
        save(c, &folder.join(format!("{name}.ppm")))?;
    }
    fs::remove_dir_all(&root)?;
    Ok(())
}
