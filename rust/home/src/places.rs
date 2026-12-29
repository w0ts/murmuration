//! What no page knows: a new plugin, and a new setting of a part whose others have their rows here and there. System shows it, so that nothing that can
//! be set is out of reach.

use home_ui::Key;

use crate::field::Field;
use crate::home::{Home, Wish};
use crate::parts::{said, Part, HOME};
use crate::rows::Row;
use crate::settings::{is_here, is_left_out, is_listed, later, name_of, title_of, turn, DISPLAY_PART, DJI_LIST_PART};
use crate::{controls, dji_page, group, receiver_pages};

/// Of a part: its row, then those of its settings
const FIRST: i32 = 1000;
const EACH: i32 = 100;

/// Opened by a row of another page, with all that is in it
fn has_page(h: &Home, p: &Part) -> bool {
    [DJI_LIST_PART, DISPLAY_PART, "backpack"].contains(&&*p.id) || receiver_pages::source_of(p).is_some() || h.services.has(&p.id)
}

/// Its program has a row in Network, Receivers or Drone Setup
fn has_row(p: &Part) -> bool {
    ["pcdisplay", "bfconfig"].contains(&&*p.id)
}

fn is_known(p: &Part, f: &Field) -> bool {
    let own = || dji_page::has(&f.key) || controls::has(&f.key);
    is_left_out(p, f) || group::has(p, f) || dji_page::is_panels(&p.id, &f.key) || (p.id == HOME && own())
}

pub fn rows<'a>(h: &'a Home) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    for (first, p) in (FIRST..).step_by(EACH as usize).zip(&h.parts.list).filter(|(_, p)| !has_page(h, p)) {
        let is_new = !p.fields.iter().any(|f| is_known(p, f));
        if is_new && (!p.fields.is_empty() || (!has_row(p) && p.entries.iter().any(is_here))) {
            rows.push(Row::new(first, title_of(p)).value("›"));
        } else {
            let rest = (first + 1..).zip(&p.fields).filter(|(_, f)| !is_known(p, f) && is_listed(p, f));
            rows.extend(rest.map(|(id, f)| Row::new(id, name_of(&p.id, f)).help(later(f, &f.help)).value(said(f)).of(f)));
        }
    }
    rows
}

pub fn press(h: &Home, id: i32, key: Key) -> Vec<Wish> {
    let Ok(id) = usize::try_from(id - FIRST) else { return vec![] };
    let (part, nth) = (id / EACH as usize, id % EACH as usize);
    match nth.checked_sub(1) {
        None if key == Key::Left => vec![],
        None => vec![Wish::OpenPart(part)],
        Some(i) => h.parts.list.get(part).and_then(|p| p.fields.get(i)).map_or(vec![], |f| turn(part, f, key)),
    }
}
