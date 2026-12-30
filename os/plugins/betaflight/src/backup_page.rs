//! The rows and questions of the full backup, and the pages that only show something.

use tg_plugin::Row;

use crate::fc::Identity;
use crate::list::Item;
use crate::look::{Fact, Look};
use crate::rows::{row, says};
use crate::shelf::Entry;
use crate::work::{Full, Plan, Seen};

/// With "Back" and the note a page of Home is full.
const FULL: usize = 10;

/// What is only shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Filters,
    Modes,
    Failsafe,
    Receiver,
    Ports,
}

const KINDS: [(&str, &str, Kind); 5] = [
    ("filters", "Filters", Kind::Filters),
    ("modes", "Modes", Kind::Modes),
    ("failsafe", "Failsafe", Kind::Failsafe),
    ("receiver", "Receiver", Kind::Receiver),
    ("ports", "Ports", Kind::Ports),
];

pub fn kind(id: &str) -> Option<Kind> {
    KINDS
        .iter()
        .find(|(name, ..)| *name == id)
        .map(|(.., kind)| *kind)
}

pub fn look_rows() -> Vec<Row> {
    KINDS
        .iter()
        .map(|(id, label, _)| row(id, label, "", "View only"))
        .collect()
}

pub fn shown(look: &Look, kind: Kind) -> Vec<Row> {
    let facts = match kind {
        Kind::Filters => look.filters(),
        Kind::Modes => look.modes(),
        Kind::Failsafe => look.failsafe(),
        Kind::Receiver => look.receiver(),
        Kind::Ports => look.ports(),
    };
    if facts.is_empty() {
        let none = if kind == Kind::Modes {
            "No mode has a switch"
        } else {
            "Not available"
        };
        return vec![row("fact.0", none, "", "")];
    }
    let one = |(i, f): (usize, &Fact)| {
        says(
            row(&format!("fact.{i}"), &f.what, &f.value, f.help),
            f.state,
        )
    };
    facts.iter().enumerate().map(one).collect()
}

/// A long list in pieces; after the last one the first comes again.
pub fn piece(rows: Vec<Row>, from: usize) -> Vec<Row> {
    let all = rows.len();
    if all <= FULL {
        return rows;
    }
    // the list may be shorter than a moment ago
    let from = if from < all { from } else { 0 };
    let shown = FULL - 1;
    let page = format!("{} of {}", from / shown + 1, all.div_ceil(shown));
    let rows = rows.into_iter().skip(from).take(shown);
    rows.chain([row("more", "More", &page, "")]).collect()
}

pub fn next_piece(from: usize, all: usize) -> usize {
    let next = from + FULL - 1;
    if next < all {
        next
    } else {
        0
    }
}

pub fn backup_rows(all: &[Entry], fc: &Identity) -> Vec<Row> {
    let one = |(i, e): (usize, &Entry)| {
        let about = &e.about;
        let name = if about.craft.is_empty() {
            "no name"
        } else {
            &about.craft
        };
        let other = if about.uid == fc.uid {
            ""
        } else {
            ", another flight controller"
        };
        let state = about
            .refuses(fc)
            .unwrap_or(format!("{}, {}{other}", about.board, about.version));
        says(
            row(
                &format!("backup.{i}"),
                name,
                &about.date,
                "Compares first, writes nothing",
            ),
            &state,
        )
    };
    all.iter().enumerate().map(one).collect()
}

/// The way back from a restore that stopped while it was saved.
pub fn interrupted_rows(seen: &Seen) -> Vec<Row> {
    let Some(journal) = &seen.restore else {
        return vec![];
    };
    let mut rows = vec![row(
        "verify",
        "Check the settings",
        "",
        "Compares with the backup",
    )];
    if !journal.target.is_empty() {
        rows.push(says(row("again", "Restore again", "", ""), &journal.target));
    }
    if !journal.before.is_empty() {
        rows.push(says(
            row("previous", "Restore settings from before", "", ""),
            &journal.before,
        ));
    }
    rows.push(row(
        "end_restore",
        "Keep the settings as now",
        "",
        "Not verified",
    ));
    rows
}

pub const INTERRUPTED: &str = "Restore interrupted. Settings unknown: do not fly before the check";

/// Task, question and yes of a press.
pub fn full_question(seen: &Seen, id: &str) -> Option<(Full, &'static str, &'static str)> {
    let compare = |file: &str| {
        let note = "Compare with the backup? Flight controller restarts. Nothing is written yet";
        (Full::Compare(file.into()), note, "Compare")
    };
    Some(match id {
        "backup" => (
            Full::Backup,
            "Save all settings to the SD card? Flight controller restarts",
            "Back up",
        ),
        "verify" => (
            Full::Verify,
            "Compare the settings with the backup? Flight controller restarts",
            "Check",
        ),
        "end_restore" => (
            Full::EndRestore,
            "Keep the settings as now? Not verified. Check them in Betaflight Configurator before flying",
            "Keep",
        ),
        "again" => compare(&seen.restore.as_ref()?.target),
        "previous" => compare(&seen.restore.as_ref()?.before),
        _ => {
            let number: usize = id.strip_prefix("backup.")?.parse().ok()?;
            compare(&seen.backups.get(number)?.file)
        }
    })
}

/// Before a restore: whose backup it is, and each setting.
pub fn plan_items(plan: &Plan, fc: &Identity) -> Vec<Item> {
    let about = &plan.about;
    let mut all = vec![(format!("Backup {}", about.craft), about.date.clone())];
    if about.version != fc.version {
        all.push((
            "Backup version".into(),
            format!("{}, connected: {}", about.version, fc.version),
        ));
    }
    if about.uid != fc.uid {
        all.push((
            "From another flight controller".into(),
            "calibrate afterwards".into(),
        ));
    }
    all.extend(plan.items.iter().cloned());
    all
}

pub const RESTORE: &str = "Propellers off! Replaces all settings, after a backup of them";
pub const RESTORE_YES: &str = "Propellers are off: restore";

#[cfg(test)]
#[path = "backup_page_tests.rs"]
mod tests;
