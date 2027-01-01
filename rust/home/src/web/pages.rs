//! Which pages a browser gets, what leads from one to another, and the two that Home draws in another way: the tiles of the first page
//! and the channels of a drone. What a press does is the page's own press, here as on the goggles.

use home_ui::Key;

use super::{service, LOGS};
use crate::field::{Field, Kind};
use crate::fleet::Craft;
use crate::home::{Home, Nav, Place, Wish};
use crate::parts::said;
use crate::power::Do;
use crate::recordings::Wish as OfClip;
use crate::rows::{Page, Row};
use crate::services::BACKPACK;
use crate::{afresh, first, grid, photo, service_page, tile};

/// The logs have a page of their own there, with their lines cleaned. A radio's key is shown to nobody but who holds the goggles: a
/// browser gives one, and gets none
const ELSEWHERE: [Place; 3] = [Place::Logs, Place::Log, Place::RadioKey];
/// The recordings
const CLIPS: &str = "/";
/// In "My drones", behind the numbers of the tiles
const ADD: i32 = 1000;

pub(super) fn is_page(place: Place) -> bool {
    matches!(place, Place::Home | Place::Channel) || Place::list(place as i32).is_some() && !ELSEWHERE.contains(&place)
}

/// Any page of rows, by its number: one that Home gets is there, too
pub(super) fn place(number: i32) -> Option<Place> {
    Place::from_number(number).filter(|p| is_page(*p))
}

/// The page's address. `None`: a browser does not get it
pub fn address(place: Place, at: usize) -> Option<String> {
    match place {
        Place::Clips => Some(CLIPS.into()),
        Place::Logs | Place::Log => Some(LOGS.into()),
        _ => is_page(place).then(|| format!("{}/{at}", place as i32)),
    }
}

/// These are about the drone with this number
pub fn is_of_a_drone(place: Place) -> bool {
    matches!(place, Place::Craft | Place::Delete | Place::Channel | Place::Picture)
}

fn nav(place: Place, at: usize) -> Nav {
    Nav { place, at, ..Nav::default() }
}

pub(super) fn page<'a>(h: &'a Home, place: Place, at: usize) -> Page<'a> {
    let mut page = match place {
        Place::Home => tiles(h),
        Place::Channel => channels(h),
        _ => crate::list::page(h, &nav(place, at)),
    };
    if place == Place::Picture {
        // the camera is on the goggles, and there is a button for a file (web.rs)
        page.rows.retain(|r| ![photo::OWN, photo::TAKE].contains(&r.id));
    }
    if place == Place::Tile {
        // on the goggles it is lifted, moved and put down
        let of = first::place_of(h, at).map(|(i, n)| format!("{} of {n}", i + 1)).unwrap_or_default();
        page.rows.iter_mut().filter(|r| r.id == tile::MOVE).for_each(|r| *r = Row::new(r.id, "Move").value(of.clone()).turns(true));
    }
    page
}

pub(super) fn press(h: &Home, place: Place, at: usize, id: i32, key: Key) -> Vec<Wish> {
    match place {
        Place::Home => press_tile(id, key),
        Place::Channel => usize::try_from(id - 1).ok().filter(|_| key == Key::Ok).map_or(vec![], |i| grid::press(h, i)),
        Place::Tile if id == tile::MOVE => first::moved(h, at, key),
        _ => crate::list::press(h, &nav(place, at), id, key),
    }
}

/// The first page: its drones, the plus, its receivers. A row leads to what holding the tile opens
fn tiles<'a>(h: &'a Home) -> Page<'a> {
    let trouble = afresh::of_drones(h);
    let mut page = Page::new("My drones", trouble);
    let on = |is: bool| if is { "On ›" } else { "›" };
    // a row has the drone's number in the list, also when one before it is not shown
    let shown = h.drones().into_iter().filter_map(|i| Some((i as i32 + 1, h.drone(i)?)));
    let drones = shown.map(|(id, c)| Row::new(id, &*c.name).help(c.sub()).value(on(h.runs(c) || h.is_on(c))));
    page.rows.extend(drones);
    page.rows.push(Row::new(ADD, "Add drone").state(if h.fleet.is_unread() { trouble } else { "" }).value("›"));
    let receivers = h.receivers().into_iter().map(|s| Row::new(tile::number(s) as i32 + 1, s.about().name).help("Receiver").value("›"));
    page.rows.extend(receivers);
    page
}

fn press_tile(id: i32, key: Key) -> Vec<Wish> {
    match usize::try_from(id - 1) {
        Ok(_) if key != Key::Ok => vec![],
        Ok(_) if id == ADD => vec![Wish::Go(Place::New, 0)],
        Ok(number) => vec![Wish::Enter(Place::Tile, number)],
        Err(_) => vec![],
    }
}

/// Of a drone, in a list: what a scan hears is not shown
fn channels<'a>(h: &'a Home) -> Page<'a> {
    let Some((_, c)) = h.edited() else { return crate::list::gone() };
    let mut page = Page::new(format!("{} channel", c.name), "");
    let row =
        |(id, (label, mhz)): (i32, (&'static str, i32))| Row::new(id, label).help(format!("{mhz} MHz")).value(if label == c.channel { "Active" } else { "" });
    page.rows = (1..).zip(grid::channels(h)).map(row).collect();
    page
}

/// Where a press only leads to another page: its address. A browser opens it by itself, and nothing on the goggles changes. The channels
/// of a drone come without the scan that the goggles begin with them
pub(super) fn leads(h: &Home, place: Place, at: usize, wishes: &[Wish]) -> Option<String> {
    match wishes {
        [Wish::Edit(i), Wish::Go(to, _)] => address(*to, *i),
        [Wish::Go(Place::Channel, _), Wish::Scan(_)] => address(Place::Channel, at),
        [Wish::Go(to @ (Place::Delete | Place::Picture), _)] => address(*to, at),
        [Wish::Go(to, _)] => address(*to, 0),
        [Wish::Enter(to, at)] => address(*to, *at),
        [Wish::Card(OfClip::AskDelete(i))] if place == Place::Clip => address(Place::ClipDelete, *i),
        [Wish::OpenPart(i)] => address(Place::Part, *i),
        // Cancel
        [Wish::Leave] if place == Place::RegionAsk => address(Place::Region, 0),
        [Wish::Leave] if place == Place::Afresh => afresh::above(h, at).first().map_or_else(|| address(Place::Home, 0), |(to, at)| address(*to, *at)),
        [Wish::Service(id)] => page_of(h, id),
        [Wish::OpenLog { .. }] => Some(LOGS.into()),
        _ => None,
    }
}

/// Of a service, or of the part that it was
pub(super) fn page_of(h: &Home, id: &str) -> Option<String> {
    let service = h.services.list.iter().position(|s| s.id == id).map(|i| (Place::Service, i));
    let (place, at) = service.or_else(|| Some((Place::Part, h.parts.place(id)?)))?;
    address(place, at)
}

/// The goggles' screen is needed for it: a video, DJI's pages, a program, a scan
pub fn needs_screen(wishes: &[Wish]) -> bool {
    wishes.iter().any(|w| match w {
        Wish::Enter(to, _) | Wish::Go(to, _) => matches!(to, Place::Dji | Place::DjiPair),
        Wish::Program(..) | Wish::Channels(_) | Wish::Look | Wish::Start(_) | Wish::ScanFirst(_) | Wish::DjiLegacy | Wish::Pair | Wish::TakePhoto => true,
        Wish::Card(of) => matches!(of, OfClip::Play(_)),
        _ => false,
    })
}

/// The pages above this one, as the goggles would have come to it: Back, and "Cancel", lead there
pub fn above(h: &Home, place: Place, at: usize) -> Vec<(Place, usize)> {
    let backpack = || h.services.list.iter().position(|s| s.id == BACKPACK).map(|i| (Place::Service, i));
    match place {
        Place::Clip => vec![(Place::Clips, 0)],
        Place::ClipDelete => vec![(Place::Clips, 0), (Place::Clip, at)],
        Place::Sure if at == Do::Plugins as usize => vec![(Place::General, 0), (Place::Plugins, 0)],
        Place::Sure => vec![(Place::Power, 0)],
        Place::Plugins => vec![(Place::General, 0)],
        Place::Background => vec![(Place::Group, 0)],
        Place::RegionAsk => vec![(Place::Region, 0)],
        Place::Afresh => afresh::above(h, at),
        Place::Advanced => vec![(Place::Part, at)],
        Place::Radio => backpack().into_iter().collect(),
        Place::RadioDelete => backpack().into_iter().chain([(Place::Radio, at)]).collect(),
        _ => vec![],
    }
}

// ---- the same one as the browser saw ----

fn is_one_of_many(place: Place) -> bool {
    is_of_a_drone(place) || matches!(place, Place::Tile | Place::Current | Place::Clip | Place::ClipDelete)
}

/// What the page is about, where its number may mean another one by now
fn subject(h: &Home, place: Place, at: usize) -> Option<String> {
    let craft = |c: &Craft| format!("{}|{}|{}|{:?}|{:?}", c.source as usize, c.channel, c.name, c.radio, c.own_name);
    match place {
        // two may be alike: which one it is only the whole list tells
        Place::Craft | Place::Delete | Place::Channel | Place::Picture | Place::Tile if at < h.fleet.crafts.len() => {
            let all: Vec<_> = h.fleet.crafts.iter().map(craft).collect();
            Some(format!("{at}|{}", all.join("\n")))
        }
        Place::Advanced => h.parts.list.get(at).map(|p| p.id.clone()),
        Place::Current => h.draft.as_ref().map(craft),
        Place::Clip | Place::ClipDelete => h.card.clips.get(at).map(|c| format!("{}|{}|{}", c.name.display(), c.when, c.bytes)),
        Place::Service => h.services.list.get(at).map(|s| s.id.clone()),
        // fpvOS's settings are an air unit's
        Place::Part => h.parts.list.get(at).map(|p| format!("{}{}", p.id, p.held.unit())),
        _ => None,
    }
}

/// A number for it (FNV-1a): the browser gives it back with a change
pub(super) fn mark(h: &Home, place: Place, at: usize) -> Option<u32> {
    let step = |hash: u32, b: u8| (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
    subject(h, place, at).map(|s| s.bytes().fold(0x811c_9dc5, step))
}

/// Whether the page is still about what the browser saw. Of a drone or a recording it has to say which one that was
pub(super) fn is_meant(h: &Home, place: Place, at: usize, said: Option<u32>) -> bool {
    let now = mark(h, place, at);
    said == now || said.is_none() && !is_one_of_many(place)
}

// ---- all values of a row at once ----

fn field<'h>(h: &'h Home, place: Place, at: usize, row: i32) -> Option<&'h Field> {
    if let Some(s) = service(h, place, at) {
        return service_page::field_at(s, row);
    }
    match &press(h, place, at, row, Key::Right)[..] {
        [Wish::Set(part, set)] if set.len() == 1 => h.parts.list.get(*part)?.field(&set[0].0),
        _ => None,
    }
}

/// The values of a setting, as the row says them, and as they are kept. None: there is no choice
pub(super) fn choices(h: &Home, place: Place, at: usize, row: &Row) -> Vec<(String, String)> {
    let Some(f) = field(h, place, at, row.id).filter(|f| f.kind == Kind::Choice) else { return vec![] };
    let plain = |c: &String| (c.clone(), c.clone());
    let named = |c: &String| (said(&Field { value: c.clone(), ..f.clone() }).into_owned(), c.clone());
    let ways: [Vec<_>; 2] = [f.choices.iter().map(plain).collect(), f.choices.iter().map(named).collect()];
    // a page with words of its own for them is changed step by step
    ways.into_iter().find(|all| all.iter().any(|(said, _)| *said == row.value)).unwrap_or_default()
}
