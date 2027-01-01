//! Pictures to look at: "Streaming" in Settings, and the web page's own page with its warning. streaming_page <folder>
//! All values are made up.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use home_pages::field::{Field, Kind};
use home_pages::home::{Home, Nav, Place};
use home_pages::parts::{Part, Parts};
use home_pages::services::{Login, Phase, Service, ServiceRow, Services, Tone};
use home_pages::{kit, list};
use home_ui::{Canvas, Screen, HEIGHT, WIDTH};

type Error = Box<dyn std::error::Error>;
/// Places in the list of services
const WEB: usize = 1;
const SHARING: usize = 4;

fn save(c: &mut impl Canvas, file: &Path) -> Result<(), Error> {
    let px = c.pixels(0, 0, 0, 0).ok_or("no pixels")?;
    let all: Vec<u8> = px.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]).collect();
    let mut f = fs::File::create(file)?;
    write!(f, "P6\n{WIDTH} {HEIGHT}\n255\n")?;
    f.write_all(&all)?;
    Ok(())
}

fn choice(key: &str, label: &str, help: &str, value: &str) -> Field {
    let choices = ["Off", "With password", "Open", "30 min"].map(String::from).into();
    Field { kind: Kind::Choice, live: true, key: key.into(), label: label.into(), help: help.into(), value: value.into(), choices, ..Field::default() }
}

fn row(id: &str, label: &str, state: &str, value: &str) -> ServiceRow {
    ServiceRow { id: id.into(), label: label.into(), state: state.into(), value: value.into(), ..ServiceRow::default() }
}

fn service(id: &str, name: &str, help: &str, text: &str) -> Service {
    let phase = if text.is_empty() { Phase::Off } else { Phase::On };
    let tone = if text.is_empty() { Tone::Quiet } else { Tone::Good };
    Service { id: id.into(), name: name.into(), help: help.into(), text: text.into(), phase, tone, power_on: Some(false), ..Service::default() }
}

fn home(has_password: bool) -> Home<'static> {
    let web = vec![
        row("address0", "Wi-Fi address", "", "http://goggles-made-up.local"),
        row("no-password", "Recordings", "No password: open to this Wi-Fi", ""),
        row("remote", "Remote control", "", "Login or USB"),
        row("state-view", "Goggles view", "1 viewer", ""),
        row("state-feed", "Drone view", "1 viewer", ""),
        row("viewer.7", "Browser", "Goggles view, USB", "3 min"),
        row("viewer.9", "Player", "Drone view, 192.0.2.7", "12 min"),
    ];
    let sharing = Service {
        follows: true,
        power_on: None,
        fields: vec![
            choice("view", "Goggles view", "Login or USB. Not encrypted", "With password"),
            choice("feed", "Drone view", "Receiver's picture, without menus", "Open"),
            choice("link", "Link valid", "Goggles view: login too", "30 min"),
        ],
        rows: vec![row("link", "VLC, OBS link", "", "http://made.up/live/word.mp4"), row("new", "New link", "", "")],
        ..service("share", "Sharing", "", "On")
    };
    let list = vec![
        service("network", "Wi-Fi", "", "Connected"),
        Service { rows: web, ..service("airdrop", "Web page", "Recordings, screen, settings, logs", "http://goggles-made-up.local") },
        service("airplaytv", "Screen mirroring to TV", "", ""),
        service("screencast", "Screen mirroring to PC", "", ""),
        sharing,
    ];
    let gps = Field { kind: Kind::Switch, live: true, key: "recording_gps".into(), value: "on".into(), ..Field::default() };
    Home {
        services: Services { list, login: Some(Login { user: "mia".into(), has_password }), seen: true, there: true },
        parts: Parts { list: vec![Part { id: "home".into(), fields: vec![gps], ..Part::default() }], known: true, ..Parts::default() },
        ..Home::default()
    }
}

fn main() -> Result<(), Error> {
    let folder = std::env::args().nth(1).map(PathBuf::from).ok_or("a folder")?;
    let mut screen = Screen::unseen(c"streaming").ok_or("no canvas")?;
    let c = screen.canvas();
    let section = |at, sel| Nav { place: Place::Service, at, sel, root: Some((Place::Service, at)), ..Nav::default() };
    let pages = [
        ("1-streaming", true, section(SHARING, 5)),
        ("2-no-password", false, section(SHARING, 0)),
        ("3-web-page", true, Nav { root: None, ..section(WEB, 0) }),
    ];
    for (name, has_password, mut nav) in pages {
        kit::clear(c);
        list::draw(c, &home(has_password), &mut nav, "");
        save(c, &folder.join(format!("{name}.ppm")))?;
    }
    Ok(())
}
