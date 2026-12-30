//! The file of a full backup: what Betaflight's own `diff all` or `dump all` printed, below a few comments that say whose it is.
//! Betaflight Configurator loads it as it is, and skips the comments.

use tg_sys::LocalTime;

use crate::fc::Identity;
use crate::record::sum;
use crate::settings::{commands, is_whole};

const HEAD: &str = "# Betaflight backup, made on the goggles";
/// Behind the end of a line: a name may have the rest of it.
const CHECK: &str = "\n# Check: ";
/// So many letters each; what somebody typed on a computer, or put on the card, may be longer.
const NAME: usize = 16;
const BOARD: usize = 32;
const VERSION: usize = 16;
const DATE: usize = 16;
const UID: usize = 24;

/// Whose it is, and from when.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    pub craft: String,
    pub board: String,
    pub version: String,
    /// "2026-12-30 00:21"
    pub date: String,
    pub uid: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Backup {
    pub about: About,
    /// As Betaflight printed it.
    pub diff: String,
}

pub fn date(t: LocalTime) -> String {
    let LocalTime {
        year,
        month,
        day,
        hour,
        minute,
    } = t;
    format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}")
}

/// "4.5" of "4.5.1": settings change with it.
fn main_version(version: &str) -> &str {
    version.rsplit_once('.').map_or(version, |(main, _)| main)
}

fn plain(text: &str, most: usize) -> String {
    let clean = |c: char| {
        if c == ' ' || c.is_ascii_graphic() {
            c
        } else {
            '?'
        }
    };
    text.chars()
        .take(most)
        .map(clean)
        .collect::<String>()
        .trim()
        .into()
}

impl About {
    pub fn of(craft: &str, fc: &Identity, date: String) -> Self {
        About {
            craft: plain(craft, NAME),
            board: plain(&fc.board, BOARD),
            version: plain(&fc.version, VERSION),
            date: plain(&date, DATE),
            uid: plain(&fc.uid, UID),
        }
    }

    /// Without an ending. Only letters that every card and computer takes.
    pub fn file_name(&self) -> String {
        let craft = if self.craft.is_empty() {
            "Drone"
        } else {
            &self.craft
        };
        let date = self.date.replace(':', "-");
        let all = format!("{craft}_{}_{}_{date}", self.board, self.version);
        let safe = |c: char| {
            if c.is_ascii_alphanumeric() || "-._".contains(c) {
                c
            } else {
                '_'
            }
        };
        all.chars()
            .map(safe)
            .collect::<String>()
            .trim_start_matches('.')
            .into()
    }

    /// Why it cannot go back to this flight controller.
    pub fn refuses(&self, fc: &Identity) -> Option<String> {
        if self.board != plain(&fc.board, BOARD) {
            return Some(format!("For board {}, connected: {}", self.board, fc.board));
        }
        let (own, other) = (main_version(&fc.version), main_version(&self.version));
        (own != other).then(|| format!("For Betaflight {other}, connected: {}", fc.version))
    }

    fn lines(&self) -> String {
        let About {
            craft,
            board,
            version,
            date,
            uid,
        } = self;
        format!("{HEAD}\n# Craft: {craft}\n# Board: {board}\n# Version: {version}\n# Date: {date}\n# Device: {uid}\n")
    }

    /// From the first lines of a file.
    pub fn read(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        if lines.next() != Some(HEAD) {
            return None;
        }
        let mut next = |name: &str, most: usize| {
            let value = lines.next()?.strip_prefix("# ")?.strip_prefix(name)?;
            Some(plain(value.strip_prefix(':')?.trim(), most))
        };
        Some(About {
            craft: next("Craft", NAME)?,
            board: next("Board", BOARD)?,
            version: next("Version", VERSION)?,
            date: next("Date", DATE)?,
            uid: next("Device", UID)?,
        })
    }
}

/// The whole file. `body`: what the command line printed.
pub fn file(about: &About, body: &str) -> String {
    let lines = about.lines();
    let (head, body) = (lines.trim_end(), format!("\n{}\n", body.trim()));
    let check = sum(&(head.to_string() + &body));
    format!("{head}{CHECK}{check:08x}\n{body}")
}

/// Everything in it was checked: it is whole, unchanged, and has only commands that bring settings back.
pub fn read(text: &str) -> Result<Backup, String> {
    let about = About::read(text).ok_or("Not a backup from these goggles")?;
    let damaged = "Backup damaged or edited";
    let (head, rest) = text.split_once(CHECK).ok_or(damaged)?;
    let (check, body) = rest.split_once('\n').ok_or(damaged)?;
    if check != format!("{:08x}", sum(&(head.to_string() + body))) || !is_whole(body) {
        return Err(damaged.into());
    }
    commands(body).map_err(|line| {
        format!(
            "Backup has an unknown command: {}",
            plain(line.split(' ').next().unwrap_or_default(), NAME)
        )
    })?;
    Ok(Backup {
        about,
        diff: body.trim().into(),
    })
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
