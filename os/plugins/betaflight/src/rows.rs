//! The rows that a page is made of.

use tg_plugin::{Page, Row};

use crate::list::{on_off, place, power};
use crate::values::{shown, Spot, Values};
use crate::work::Seen;

/// With how it is now, or a warning, in the row itself.
pub fn says(row: Row, state: &str) -> Row {
    Row {
        state: state.into(),
        ..row
    }
}

pub fn row(id: &str, label: &str, value: &str, help: &str) -> Row {
    Row {
        id: id.into(),
        label: label.into(),
        help: help.into(),
        state: String::new(),
        value: value.into(),
    }
}

pub fn spot_id(spot: Spot) -> String {
    format!("n.{}", spot.label())
}

pub fn spot_row(values: &Values, spot: Spot) -> Option<Row> {
    let value = values.get(spot)?;
    Some(row(&spot_id(spot), &spot.label(), &spot.show(value), ""))
}

pub fn profile_row(id: &str, profile: Option<u8>, kind: &str) -> Row {
    let value = profile.map_or("?".into(), |p| shown(p).to_string());
    let kind = if kind.is_empty() {
        String::new()
    } else {
        format!("Rates type: {kind}")
    };
    says(row(id, "Profile", &value, ""), &kind)
}

pub fn number_rows(values: &Values, spot: Spot) -> Vec<Row> {
    let Some(value) = values.get(spot) else {
        return vec![];
    };
    let (small, big) = spot.steps();
    let now = spot.show(value);
    [
        ("much_more", '+', big),
        ("more", '+', small),
        ("less", '-', small),
        ("much_less", '-', big),
    ]
    .iter()
    .map(|(id, sign, step)| {
        let by = match spot {
            Spot::CellLowest | Spot::CellWarning | Spot::CellFull => spot.show(*step),
            _ => step.to_string(),
        };
        row(id, &format!("{} {sign}{by}", spot.label()), &now, "")
    })
    .collect()
}

pub fn vtx_rows(seen: &Seen, wanted: &Values) -> Vec<Row> {
    let (Some(craft), Some(vtx)) = (&seen.craft, &wanted.vtx) else {
        return vec![];
    };
    if craft.bands.is_empty() || craft.powers.is_empty() {
        let why = "Load a VTX table in Betaflight Configurator";
        return vec![
            row("about", &place(craft, vtx), "", ""),
            says(row("no_table", "No VTX table", "", ""), why),
        ];
    }
    let band = usize::from(vtx.band)
        .checked_sub(1)
        .and_then(|b| craft.bands.get(b));
    let letter = band.map_or("none".into(), |b| b.letter.to_string());
    let mhz = place(craft, vtx);
    vec![
        says(row("band", "Band", &letter, ""), &mhz),
        says(
            row("channel", "Channel", &vtx.channel.to_string(), ""),
            &mhz,
        ),
        says(
            row("power", "Power", &power(craft, vtx), ""),
            "High power on the ground: cooling required",
        ),
        row("pit", "Pit mode", on_off(vtx.pit), "Minimum power"),
    ]
}

/// So many letters fit into one row; Home cuts the rest off. The widest text of this service has some 15 pixels a letter.
const LINE: usize = 68;

/// A long note in several rows: what stopped a restore has to be read to its end.
pub fn in_lines(page: Page) -> Page {
    let mut lines: Vec<String> = vec![];
    for word in page.note.split(' ') {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= LINE => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.into()),
        }
    }
    let mut lines = lines.into_iter();
    let note = lines.next().unwrap_or_default();
    // rows that begin like this do nothing when pressed
    let more = lines
        .enumerate()
        .map(|(i, line)| row(&format!("about.{i}"), &line, "", ""));
    Page {
        note,
        rows: more.chain(page.rows).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_note_is_whole_in_several_rows() {
        let of = |note: &str| {
            in_lines(Page {
                note: note.into(),
                rows: vec![row("back", "Back", "", "")],
            })
        };
        let long = "Propellers off! Replaces all settings. The present ones are saved to the SD card first. Another drone may be flying";
        let page = of(long);
        let ids: Vec<_> = page.rows.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, ["about.0", "back"]);
        assert_eq!(format!("{} {}", page.note, page.rows[0].label), long);
        assert!(page.note.len() <= LINE && page.rows[0].label.len() <= LINE);
        assert_eq!(of("Short").rows.len(), 1);
        assert_eq!(of("").note, "");
    }
}
