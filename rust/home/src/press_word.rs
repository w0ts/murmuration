//! The foot of every page of rows: what a press on the row in focus does, in one or two words. It comes from what the press would do,
//! so a new row has its word without anything here.

use home_ui::Key;

use crate::home::{Home, Nav, Place, Wish};
use crate::recordings::Wish as OfClip;
use crate::rows::Row;
use crate::service_page;

/// So a help or a state names the press itself, more exactly
const NAMED: &str = "Press: ";

/// Empty: a press does nothing, or it changes the row as Right does, or the row says it already
pub(crate) fn word(h: &Home, nav: &Nav, row: &Row) -> &'static str {
    if row.help.contains(NAMED) || row.state.contains(NAMED) {
        return "";
    }
    let press = |key| crate::list::press(h, nav, row.id, key);
    let wishes = press(Key::Ok);
    if row.turns && wishes == press(Key::Right) {
        return "";
    }
    of(h, nav, &wishes)
}

pub(crate) fn of(h: &Home, nav: &Nav, wishes: &[Wish]) -> &'static str {
    match wishes {
        [] => "",
        [Wish::Ask { what: "press", a, .. }] => service_page::press_word(h.services.list.get(nav.at), a),
        [Wish::Unwatch(_)] => "end",
        [Wish::Uncover(row)] => ["show", "hide"][usize::from(*row == h.uncovered)],
        [Wish::Type { .. }] | [Wish::Edit(_), Wish::Go(Place::Craft, _)] => "edit",
        [Wish::Edit(_), Wish::Keep(_), ..] => "add",
        [Wish::Keep(_), .., Wish::HomeAt(_)] => "save",
        [Wish::Keep(_), Wish::First, ..] | [Wish::PowerYes(_) | Wish::DropRadio(_) | Wish::KeepKey] | [Wish::Region(Some(_)) | Wish::Afresh(_), ..] => {
            "confirm"
        }
        [Wish::Keep(_), Wish::Leave, ..] => "hide",
        // the first one is on top already
        [Wish::Keep(f), Wish::Edit(_)] => ["move", ""][usize::from(**f == h.fleet)],
        [Wish::Leave, Wish::Lift(_)] => "move",
        [Wish::Keep(_)] if nav.place == Place::Picture => "remove",
        [Wish::Keep(_) | Wish::Plugin(..) | Wish::Clear(_)] => "change",
        [Wish::Leave] => "cancel",
        [Wish::Look] => "search",
        [Wish::TakePhoto] => "open",
        [Wish::Tones(_)] => "reset",
        [Wish::MakeKey(radio)] => ["pair", "replace"][usize::from(h.radios.contains(radio))],
        [Wish::Card(what)] => of_clip(what),
        // a question comes first
        [.., Wish::Go(Place::Delete, _)] | [Wish::Enter(Place::RadioDelete | Place::RegionAsk | Place::Afresh, _)] => "select",
        [.., Wish::Go(..) | Wish::Scan(_)] => "open",
        [Wish::Enter(..) | Wish::OpenPart(_) | Wish::OpenLog { .. } | Wish::Service(_) | Wish::Program(..) | Wish::Channels(_)] => "open",
        _ => "select",
    }
}

fn of_clip(wish: &OfClip) -> &'static str {
    match wish {
        OfClip::Play(_) => "play",
        OfClip::Share => "share",
        OfClip::Leave => "cancel",
        OfClip::Favourite(_) => "change",
        OfClip::Delete(_) => "confirm",
        _ => "select",
    }
}
