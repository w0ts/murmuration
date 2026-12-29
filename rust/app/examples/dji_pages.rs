//! Pictures to look at: DJI's own start page, how to pair, its settings. dji_pages <folder>
//! All values are made up.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use home_pages::channels::Source;
use home_pages::dji_page;
use home_pages::field::{Field, Kind};
use home_pages::first;
use home_pages::fleet::{Craft, Fleet};
use home_pages::home::{Dji, Home};
use home_pages::kit;
use home_pages::parts::{Part, Parts};
use home_pages::rows;
use home_ui::{Canvas, Screen, HEIGHT, WIDTH};

type Error = Box<dyn std::error::Error>;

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

fn field(key: &str, label: &str, help: &str, on: bool) -> Field {
    let value = if on { "on" } else { "off" };
    Field { kind: Kind::Switch, live: true, key: key.into(), label: label.into(), help: help.into(), value: value.into(), ..Field::default() }
}

fn home(linked: bool) -> Home<'static> {
    let craft = |name: &str| Craft { source: Source::Dji, name: name.into(), ..Craft::default() };
    let fields = vec![
        field("dji_receiver", "Extended DJI mode", "", true),
        field("dji_strip", "OSD on DJI video", "Instead of DJI's own signal, bit rate and battery", true),
        field("dji_settings", "Picture settings in Down panel", "In the panel that Down opens", true),
        field("dji_camera", "Camera settings in Down panel", "In the panel that Down opens", true),
        field("dji_link", "Channel and band in Right panel", "It only shows them", false),
    ];
    let part = |id: &str| Part { id: id.into(), ..Part::default() };
    Home {
        parts: Parts {
            list: vec![Part { id: "home".into(), fields, ..Part::default() }, part("aircraft_list"), part("analog"), part("open_ofdm"), part("fpvos")],
            known: true,
            ..Parts::default()
        },
        fleet: Fleet { crafts: vec![craft("Heron"), craft("Plover")], ..Fleet::default() },
        dji: "Heron".into(),
        link: Dji { linked: Some(linked), signal: Some(4), lost: false },
        battery: Some(76),
        wall: 1_798_480_000,
        ..Home::default()
    }
}

fn main() -> Result<(), Error> {
    let folder = std::env::args().nth(1).map(PathBuf::from).ok_or("a folder")?;
    let mut screen = Screen::unseen(c"dji-pages").ok_or("no canvas")?;
    let c = screen.canvas();
    for linked in [false, true] {
        let h = home(linked);
        kit::clear(c);
        dji_page::draw(c, &h, 0, "");
        save(c, &folder.join(if linked { "2-start-linked.ppm" } else { "1-start.ppm" }))?;
    }
    let h = home(false);
    for step in 0..4 {
        kit::clear(c);
        dji_page::draw_pair(c, &h, step);
        save(c, &folder.join(format!("3-pair-{}.ppm", step + 1)))?;
    }
    kit::clear(c);
    rows::draw(c, &dji_page::settings(&h), Some(0), "");
    save(c, &folder.join("4-settings.ppm"))?;
    kit::clear(c);
    first::draw(c, &h, first::Focus { line: first::Line::Receiver, ..first::Focus::default() }, "", 0);
    save(c, &folder.join("0-home.ppm"))?;
    Ok(())
}
