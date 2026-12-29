//! Pictures to look at: Home over the room. room <folder>. The page as it is given to the display (RGBA, straight alpha), and where its
//! buttons are, for whoever lays both over a picture. All values are made up.
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use home_pages::behind::{self, Blur, Tint, BLUR, DARKNESS, ROOM, ROOM_GROUND, THROUGH};
use home_pages::channels::Source;
use home_pages::field::{Field, Kind};
use home_pages::fleet::{Craft, Fleet};
use home_pages::home::{Home, Nav, Place};
use home_pages::panel::Over;
use home_pages::parts::{Part, Parts, HOME};
use home_pages::services::{Service, Services};
use home_pages::{first, kit, list};
use home_ui::{Canvas, Screen, HEIGHT, WIDTH};

type Error = Box<dyn std::error::Error>;

fn save(c: &mut impl Canvas, file: &Path) -> Result<(), Error> {
    let all = RefCell::new(Vec::with_capacity((WIDTH * HEIGHT * 4) as usize));
    c.paint(0, 0, WIDTH, HEIGHT, &|_, _, p| {
        all.borrow_mut().extend([16, 8, 0, 24].map(|shift| (p >> shift & 255) as u8));
        p
    });
    Ok(fs::write(file, all.into_inner())?)
}

/// The page with these three settings
fn over<C: Canvas>(c: &mut C, [_, darkness, through]: [i32; 3]) -> Over<'_, C> {
    Over { bare: true, tint: Tint::from_settings(&darkness.to_string(), &through.to_string()), ..Over::new(c, true) }
}

fn main() -> Result<(), Error> {
    let folder = PathBuf::from(std::env::args().nth(1).ok_or("a folder")?);
    let craft = |name: &str, source: Source, channel: &str| Craft { source, name: name.into(), channel: channel.into(), ..Craft::default() };
    let field = Field { kind: Kind::Switch, live: true, key: ROOM.into(), label: "Room behind Home".into(), value: "on".into(), ..Field::default() };
    let service = |id: &str| Service { id: id.into(), ..Service::default() };
    let number = |key: &str, now: i32| Field {
        kind: Kind::Number,
        live: true,
        key: key.into(),
        label: key.into(),
        value: now.to_string(),
        max: 100,
        step: 10,
        unit: "%".into(),
        ..Field::default()
    };
    let home = |[blur, darkness, through]: [i32; 3]| Home {
        parts: Parts {
            list: vec![Part {
                id: HOME.into(),
                fields: vec![field.clone(), number(BLUR, blur), number(DARKNESS, darkness), number(THROUGH, through)],
                ..Part::default()
            }],
            ..Parts::default()
        },
        services: Services { list: vec![service("network"), service("airdrop"), service("screencast")], seen: true, there: true, ..Services::default() },
        fleet: Fleet {
            crafts: vec![craft("Whoop", Source::Analog, "R5"), craft("Five inch", Source::Hdzero, "R1"), craft("Long range", Source::Fpvos, "CH 15")],
            ..Fleet::default()
        },
        battery: Some(76),
        ..Home::default()
    };
    let mut screen = Screen::unseen(c"room").ok_or("no canvas")?;
    let c = screen.canvas();
    for all in [[0, 80, 50], [20, 80, 50], [50, 80, 50], [100, 80, 50], [50, 0, 50], [50, 50, 50], [50, 100, 50], [50, 80, 0], [50, 80, 100]] {
        let (h, [blur, darkness, through]) = (home(all), all);
        let mut nav = Nav { place: Place::Group, depth: 1, base: 1, ..Nav::default() };
        for page in ["home", "settings"] {
            kit::see_through(c, ROOM_GROUND);
            let mut o = over(c, all);
            if page == "home" {
                first::draw(&mut o, &h, first::Focus::default(), "", 0);
            } else {
                list::draw(&mut o, &h, &mut nav, "");
            }
            let buttons = std::mem::take(&mut o.buttons);
            let name = folder.join(format!("{page}-{blur}-{darkness}-{through}"));
            save(c, &name.with_extension("rgba"))?;
            let words = Blur::from_setting(&blur.to_string()).map(|b| b.room_lines().concat() + &behind::buttons(&buttons, b));
            fs::write(name.with_extension("txt"), words.unwrap_or_default())?;
        }
    }
    Ok(())
}
