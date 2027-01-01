//! What can be done with an aircraft or a receiver of the first page: opened by holding the joystick on its tile.

use home_ui::Key;

use crate::channels::Source;
use crate::dji_page;
use crate::home::{Home, Place, Wish};
use crate::rows::{Page, Row};

pub(crate) const MOVE: i32 = 1;
const EDIT: i32 = 2;
const REMOVE: i32 = 3;
const CHANNELS: i32 = 4;
const SETTINGS: i32 = 5;
const HIDE: i32 = 6;
const DJI: i32 = 7;
const LOOK: i32 = 8;

/// Aircraft are counted from 0, and there are fewer
const RECEIVERS: usize = 100;

pub fn number(source: Source) -> usize {
    RECEIVERS + source as usize
}

pub fn source(number: usize) -> Option<Source> {
    Source::ALL.into_iter().find(|s| self::number(*s) == number)
}

fn move_row<'a>() -> Row<'a> {
    Row::new(MOVE, "Move").help("Left, Right, then press")
}

fn settings(h: &Home, source: Source) -> Option<usize> {
    h.parts.place(h.engine(source)?)
}

/// On the page of the receiver, too (receiver_pages.rs)
pub(crate) fn look_row<'a>(h: &Home, id: i32) -> Row<'a> {
    let value = match h.search.heard {
        _ if h.search.looking => "Searching",
        Some(false) => "No signal",
        Some(true) => "Powered on",
        None => "",
    };
    Row::new(id, "Search for fpvOS").help("About 10 seconds").value(value)
}

/// A receiver, or a drone of one, that is not in what is loaded: only an address on the web page leads there
fn is_missing(h: &Home, at: usize) -> bool {
    source(at).map_or_else(|| h.drone(at).is_none(), |s| h.engine(s).is_none() && h.receives().is_none_or(|c| c.source != s))
}

pub fn page<'a>(h: &'a Home, at: usize) -> Page<'a> {
    if let Some(source) = source(at).filter(|_| !is_missing(h, at)) {
        let about = source.about();
        let mut page = Page::new(about.name, about.help);
        page.rows.extend((h.receivers().len() > 1).then(move_row));
        if source == Source::Dji {
            page.rows.extend(dji_page::is_on(h).then(|| Row::new(DJI, "DJI page").help("Drones, pairing, settings").value("›")));
        } else {
            page.rows.push(Row::new(CHANNELS, "Channels").help("Channel list, scan"));
            page.rows.extend(settings(h, source).map(|_| Row::new(SETTINGS, "Settings").value("›")));
            page.rows.push(Row::new(HIDE, "Hide").help("Restore in Settings, Receivers"));
        }
        return page;
    }
    let Some(craft) = h.drone(at) else { return Page::new("Not available", "Not in the list.") };
    let mut page = Page::new(&*craft.name, craft.sub());
    page.rows.extend((h.drones().len() > 1).then(move_row));
    page.rows.push(Row::new(EDIT, "Edit").help("Name, receiver, channel, photo"));
    page.rows.push(Row::new(REMOVE, "Remove").help("From list only"));
    if craft.source == Source::Fpvos && h.search.possible {
        page.rows.push(look_row(h, LOOK));
    }
    page
}

pub fn press(h: &Home, at: usize, id: i32, key: Key) -> Vec<Wish> {
    if key != Key::Ok || is_missing(h, at) {
        return vec![];
    }
    match (id, source(at)) {
        (MOVE, _) => vec![Wish::Leave, Wish::Lift(at)],
        (EDIT, None) => vec![Wish::Edit(at), Wish::Go(Place::Craft, 0)],
        (REMOVE, None) => vec![Wish::Edit(at), Wish::Go(Place::Delete, 0)],
        (LOOK, None) => vec![Wish::Look],
        (DJI, Some(Source::Dji)) => vec![Wish::Enter(Place::Dji, 0)],
        (CHANNELS, Some(source)) => vec![Wish::Channels(source)],
        (SETTINGS, Some(source)) => settings(h, source).map(Wish::OpenPart).into_iter().collect(),
        (HIDE, Some(source)) => {
            let name = source.about().name;
            let say = format!("{name} hidden. Restore in Settings, Receivers");
            vec![Wish::Keep(Box::new(h.fleet.hiding(source, true))), Wish::Leave, Wish::Say(say)]
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse;
    use crate::parts::{Part, Parts};

    fn rows(h: &Home, at: usize) -> Vec<i32> {
        page(h, at).rows.iter().map(|r| r.id).collect()
    }

    #[test]
    fn what_there_is() {
        let mut h = Home { fleet: parse("craft=analog|R5|quad\n"), ..Home::default() };
        assert_eq!((rows(&h, 0), rows(&h, 1)), (vec![EDIT, REMOVE], vec![]));
        // the search is for the fpvOS drones
        let mut two = Home { fleet: parse("craft=analog|R5|quad\ncraft=fpvos|CH 15|Merlin\n"), ..Home::default() };
        assert_eq!(rows(&two, 1), [MOVE, EDIT, REMOVE]);
        two.search.possible = true;
        assert_eq!((rows(&two, 0), rows(&two, 1)), (vec![MOVE, EDIT, REMOVE], vec![MOVE, EDIT, REMOVE, LOOK]));
        assert_eq!((press(&two, 1, LOOK, Key::Ok), press(&two, number(Source::Fpvos), LOOK, Key::Ok)), (vec![Wish::Look], vec![]));
        // DJI's is the way back to its picture
        assert_eq!((rows(&h, number(Source::Dji)), rows(&h, number(Source::Fpvos))), (vec![MOVE], vec![MOVE, CHANNELS, HIDE]));
        h.parts = Parts { known: true, list: vec![Part { id: "fpvos".into(), ..Part::default() }], ..Parts::default() };
        assert_eq!(rows(&h, number(Source::Fpvos)), [MOVE, CHANNELS, SETTINGS, HIDE]);
        assert_eq!(press(&h, number(Source::Fpvos), SETTINGS, Key::Ok), [Wish::OpenPart(0)]);
        let Some(Wish::Keep(fleet)) = press(&h, number(Source::Fpvos), HIDE, Key::Ok).into_iter().next() else { panic!() };
        assert!(fleet.hidden[Source::Fpvos as usize]);
        assert_eq!((press(&h, 0, HIDE, Key::Ok), press(&h, 0, MOVE, Key::Left)), (vec![], vec![]));
    }
}
