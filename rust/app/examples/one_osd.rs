//! Pictures to look at: the strip over the three receivers' pictures, with made-up values. Makes <folder>/<name>.ppm.
//! A picture to lie under them, 1920x1080 as bare RGB, may be named after the folder.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use home_pages::channels::Source;
use home_pages::goggles_osd::{draw, Antenna, Layout, Osd, Warning};
use home_pages::kit::{self, area, TEXT};
use home_pages::osd_set::{Edge, OsdSet, Set, Side, Size, When};
use home_pages::osd_signs::Space;
use home_pages::run_page::picture;
use home_ui::{Canvas, Font, Screen, HEIGHT, WIDTH};

#[derive(Clone, Copy, PartialEq)]
enum Rx {
    Analog,
    HdZero,
    FpvOs,
    Dji,
}
const ALL: [(Rx, &str, &str); 4] = [(Rx::Analog, "analog", "R4"), (Rx::HdZero, "hdzero", "R1"), (Rx::FpvOs, "fpvos", "CH 15"), (Rx::Dji, "dji", "")];

type Error = Box<dyn std::error::Error>;

struct Font54(Vec<u8>);

impl Font54 {
    /// One text of the aircraft's OSD, from cell (column, row), cells w x h, the first at x0
    fn text(&self, c: &mut impl Canvas, (x0, w, h): (i32, i32, i32), (col, row): (i32, i32), s: &str) {
        for (i, ch) in (0..).zip(s.bytes().filter(|b| (32..96).contains(b))) {
            let at = usize::from(ch - 32) * 36 * 54 * 4;
            let sign = self.0[at..at + 36 * 54 * 4].to_vec();
            let paint = move |x: i32, y: i32, was: u32| {
                let p = ((y * 54 / h * 36 + x * 36 / w) * 4) as usize;
                let v = &sign[p..p + 4];
                over(was, [v[0], v[1], v[2]].map(|v1| (u32::from(v1) * u32::from(v[3]) / 255) as u8), v[3])
            };
            c.paint(at as u64, [x0 + (col + i) * w, row * h, w, h], Rc::new(paint));
        }
    }
}

/// Premultiplied blue, green, red
fn over(was: u32, bgr: [u8; 3], alpha: u8) -> u32 {
    let mix = |shift: u32, v: u8| (u32::from(v) + ((was >> shift) & 255) * (255 - u32::from(alpha)) / 255).min(255) << shift;
    0xff00_0000 | mix(16, bgr[2]) | mix(8, bgr[1]) | mix(0, bgr[0])
}

/// `photo`: else a made-up one. And the texts of a flight controller where many pilots have them
fn aircraft(c: &mut impl Canvas, f: &Font54, photo: Option<&[u8]>, rx: Rx) {
    match photo {
        None => picture(c),
        Some(rgb) => c
            .pixels(0, 0, WIDTH, HEIGHT)
            .into_iter()
            .flat_map(|px| px.iter_mut().zip(rgb.as_chunks::<3>().0))
            .for_each(|(p, [r, g, b])| *p = u32::from_be_bytes([255, *r, *g, *b])),
    }
    if rx == Rx::Dji {
        return; // its own signs are DJI's, and not known here
    }
    if rx == Rx::Analog {
        c.rect(0, 0, 240, HEIGHT, 0, 0xff00_0000);
        c.rect(WIDTH - 240, 0, 240, HEIGHT, 0, 0xff00_0000);
        let g = (240, 48, 67);
        for (at, s) in [((1, 1), "99"), ((1, 14), "15.8V"), ((12, 14), "3:42"), ((23, 14), "12.4A"), ((23, 1), "ANGL"), ((11, 12), "LOW BAT")] {
            f.text(c, g, at, s);
        }
        return;
    }
    let g = (6, 36, 54);
    for (at, s) in [((1, 1), "99"), ((1, 18), "15.8V"), ((24, 18), "3:42"), ((45, 18), "12.4A"), ((46, 1), "ANGL"), ((22, 1), "DISARMED"), ((44, 9), "48M")] {
        f.text(c, g, at, s);
    }
}

fn title(c: &mut impl Canvas, s: &str) {
    let w = c.text_width(Font::Small, s) + 40;
    let b = area(WIDTH / 2 - w / 2, HEIGHT / 2, w, 50);
    c.rect(b.x, b.y, b.w, b.h, 10, 0xff00_0000);
    kit::center(c, Font::Small, b, s, TEXT);
}

fn save(c: &mut impl Canvas, file: &Path) -> Result<(), Error> {
    let px = c.pixels(0, 0, 0, 0).ok_or("no pixels")?;
    let all: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    let mut f = fs::File::create(file)?;
    write!(f, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    f.write_all(&all)?;
    Ok(())
}

fn values(rx: Rx, channel: &str) -> Osd {
    let digital = matches!(rx, Rx::FpvOs | Rx::Dji);
    let ant = |used, bars| Antenna { used, bars: (!digital).then_some(bars) };
    Osd {
        link: digital.then_some(4),
        latency: digital.then_some(28),
        kbps: digital.then_some(24_310),
        antennas: (rx != Rx::Dji).then_some(match rx {
            Rx::Analog => [ant(true, 4), ant(true, 3), ant(false, 2), ant(false, 1)],
            Rx::HdZero => [ant(true, 4), ant(true, 3), ant(true, 3), ant(true, 2)],
            Rx::FpvOs | Rx::Dji => [ant(false, 0), ant(false, 0), ant(true, 4), ant(true, 4)],
        }),
        channel: (rx != Rx::Dji).then_some(channel.into()),
        battery: Some((76, false)),
        db: (!digital).then_some(-62),
        recording: Some(134),
        clock: (rx != Rx::Dji).then(|| "14:32".into()),
        card: (rx != Rx::Dji).then_some(Space::Left(8327)),
        ..Osd::default()
    }
}

/// Before the first picture: which antennas listen, and nothing of a signal
fn is_none(rx: Rx) -> Option<[Antenna; 4]> {
    (rx != Rx::Dji).then_some([Antenna { used: true, bars: Some(0) }; 4])
}

fn everything(rx: Rx, channel: &str) -> Osd {
    let digital = rx == Rx::FpvOs;
    Osd {
        picture: ["PAL", "720p60", "1080p60"].get(rx as usize).map(|p| (*p).into()),
        heat: digital.then_some(62),
        loss: digital.then_some(4),
        aircraft: (rx == Rx::Dji).then_some(71),
        ..values(rx, channel)
    }
}

fn main() -> Result<(), Error> {
    let folder = PathBuf::from(std::env::args().nth(1).ok_or("one_osd <folder with font.raw>")?);
    let font = Font54(fs::read(folder.join("font.raw"))?);
    let photo = std::env::args().nth(2).map(fs::read).transpose()?;
    if photo.as_ref().is_some_and(|rgb| rgb.len() != (WIDTH * HEIGHT * 3) as usize) {
        return Err("the picture is not 1920x1080 RGB".into());
    }
    let mut screen = Screen::unseen(c"one-osd").ok_or("no canvas")?;
    let set = OsdSet::default().of(Source::Analog);
    let full = Set { when: [When::Always; 13], ..set };
    let low = Set { place: Edge::Bottom, side: Side::Right, size: Size::Large, ..full };
    let mut scene = |name: String, say: &str, rx: Rx, o: &Osd, set: &Set| {
        let set = &o.seen(set);
        let c = screen.canvas();
        aircraft(c, &font, photo.as_deref(), rx);
        let at = Layout::of(set).frame;
        draw(c, o, set, (at.x, at.y));
        if photo.is_none() {
            title(c, say);
        }
        save(c, &folder.join(format!("{name}.ppm")))
    };
    for (rx, name, channel) in ALL {
        let said = ["Analog", "HDZero", "fpvOS", "DJI"][rx as usize];
        let is = values(rx, channel);
        let set = OsdSet::default().of([Source::Analog, Source::Hdzero, Source::Fpvos, Source::Dji][rx as usize]);
        scene(format!("1-default-{name}"), said, rx, &is, &set)?;
        scene(format!("2-all-{name}"), &format!("{said}, everything on"), rx, &everything(rx, channel), &full)?;
        let warnings = vec![Warning::red("Signal lost 4s"), Warning::amber("Goggles battery 14%")];
        let lost = Osd { card: Some(Space::Away), warnings, battery: Some((14, false)), lost: true, ..is };
        scene(format!("3-lost-{name}"), &format!("{said}, signal lost"), rx, &lost, &set)?;
        let warnings = vec![Warning::amber(format!("Searching on {channel} 5760 MHz"))];
        let none = Osd { warnings, antennas: is_none(rx), channel: (rx != Rx::Dji).then_some(channel.into()), battery: Some((76, false)), ..Osd::default() };
        scene(format!("5-searching-{name}"), &format!("{said}, no picture yet"), rx, &none, &set)?;
        scene(format!("4-low-{name}"), &format!("{said}, bottom right, large"), rx, &everything(rx, channel), &low)?;
    }
    // the VTX gets hot, and its sign is off
    for c in [84, 94] {
        let warnings = if c < 88 { Vec::new() } else { vec![Warning::amber(format!("Drone VTX hot: {c} °C"))] };
        let hot = Osd { heat: Some(c), warm: true, warnings, ..values(Rx::FpvOs, "CH 15") };
        scene(format!("6-hot-{c}"), "fpvOS, VTX hot", Rx::FpvOs, &hot, &OsdSet::default().of(Source::Fpvos))?;
    }
    Ok(())
}
