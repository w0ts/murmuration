//! What `diff all` and `dump all` say, as single settings: to compare two of them, and to send one back. The commands are those
//! that Betaflight 4.1 to 2026.12 print there (`printConfig` in `src/main/cli/cli.c`).

use std::collections::BTreeMap;

use crate::list::Item;

/// What names the flight controller and frames the list: no setting.
const FRAME: [&str; 7] = [
    "batch",
    "defaults",
    "board_name",
    "manufacturer_id",
    "mcu_id",
    "signature",
    "save",
];
/// Only these are ever sent. Others turn motors, erase the log or write firmware.
const SETTINGS: [&str; 27] = [
    "name",
    "resource",
    "timer",
    "dma",
    "feature",
    "mixer",
    "mmix",
    "servo",
    "smix",
    "beeper",
    "beacon",
    "map",
    "serial",
    "led",
    "color",
    "mode_color",
    "aux",
    "adjrange",
    "rxrange",
    "vtxtable",
    "vtx",
    "rxfail",
    "waypoint",
    "set",
    "profile",
    "rateprofile",
    "battery_profile",
];
/// Whose flight controller it is, given by its maker. Read, and never sent.
const NAMES: [&str; 4] = ["board_name", "manufacturer_id", "mcu_id", "signature"];
const FIRST: [&str; 2] = ["batch start", "defaults nosave"];
const LAST: &str = "save";
/// Its own line has 256 places, 128 in small ones: it prints none that it cannot take.
const LONGEST: usize = 250;

fn lines(text: &str) -> impl Iterator<Item = &str> {
    let all = text.lines().map(str::trim);
    all.filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// The end is the last line of a list, or it was cut.
pub fn is_whole(text: &str) -> bool {
    lines(text).last() == Some(LAST)
}

/// Its command line takes no accents, ends a line at `#` and completes a word at `?`. A name set by another program may have them.
fn is_typed(line: &str) -> bool {
    line.bytes()
        .all(|b| (b' '..127).contains(&b) && !matches!(b, b'#' | b'?'))
}

/// The names of the settings that no command line can bring back.
pub fn by_hand(diff: &str) -> Vec<String> {
    // the same list with those lines changed: what differs then has its name with its profile
    let all: Vec<&str> = lines(diff).collect();
    let without: Vec<&str> = lines(diff).filter(|l| is_typed(l)).collect();
    let (all, without) = (
        Settings::read(&all.join("\n")),
        Settings::read(&without.join("\n")),
    );
    all.names()
        .filter(|name| !without.0.contains_key(name))
        .collect()
}

/// Without comments, to see whether two are the same.
pub fn bare(text: &str) -> String {
    lines(text).fold(String::new(), |all, l| all + l + "\n")
}

/// The commands that bring all of it back, without the last one, that saves. `Err`: this line is none of them.
pub fn commands(diff: &str) -> Result<Vec<&str>, &str> {
    let all: Vec<&str> = lines(diff).collect();
    let Some((&LAST, all)) = all.split_last() else {
        return Err("end");
    };
    if all.get(..FIRST.len()) != Some(&FIRST) {
        return Err("begin");
    }
    let of = |l: &str| l.split(' ').next().unwrap_or_default().to_string();
    let is_known = |l: &&str| {
        let plain = l.len() <= LONGEST && !l.contains(char::is_control);
        let word = of(l);
        plain && (SETTINGS.contains(&word.as_str()) || NAMES.contains(&word.as_str()))
    };
    if let Some(odd) = all[FIRST.len()..].iter().find(|l| !is_known(l)) {
        return Err(odd);
    }
    // the defaults leave them as they are, and the list before a restore does not have them
    let is_sent = |l: &&str| !NAMES.contains(&of(l).as_str()) && is_typed(l);
    Ok(all.iter().copied().filter(is_sent).collect())
}

/// Each setting under its name, with its profile.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings(BTreeMap<String, String>);

/// How many words after the command still belong to the name.
fn named(command: &str, rest: &[&str]) -> usize {
    match (command, rest.first()) {
        ("name" | "map" | "mixer", _) => 0,
        ("mode_color", _) | ("vtxtable", Some(&"band")) | ("waypoint", _) => 2,
        // the last word is the value
        ("resource" | "timer" | "dma", _) => rest.len().saturating_sub(1),
        _ => 1,
    }
}

/// Name and value of one line.
fn setting(line: &str, profile: &str) -> Option<Item> {
    let (command, rest) = line.split_once(' ')?;
    if FRAME.contains(&command) {
        return None;
    }
    if command == "set" {
        let (name, value) = rest.split_once('=')?;
        return Some((format!("{profile}{}", name.trim()), value.trim().into()));
    }
    if matches!(command, "feature" | "beeper" | "beacon") {
        let off = rest.strip_prefix('-');
        let value = if off.is_some() { "off" } else { "on" };
        return Some((format!("{command} {}", off.unwrap_or(rest)), value.into()));
    }
    let words: Vec<&str> = rest.split_whitespace().collect();
    if matches!(words[..], ["reset"] | ["clear"]) {
        // before the lines that follow
        return None;
    }
    let (name, value) = words.split_at(named(command, &words).min(words.len()));
    let name = [&[command], name].concat().join(" ");
    Some((name, value.join(" ")))
}

impl Settings {
    pub fn read(text: &str) -> Self {
        let mut all = BTreeMap::new();
        let mut profile = String::new();
        for line in lines(text) {
            let chosen = line.split_once(' ').and_then(|(command, number)| {
                let kind = match command {
                    "profile" => "PID profile",
                    "rateprofile" => "rate profile",
                    "battery_profile" => "battery profile",
                    _ => return None,
                };
                Some((kind, number.trim().parse::<u8>().ok()?.checked_add(1)?))
            });
            if let Some((kind, number)) = chosen {
                profile = format!("{kind} {number}: ");
                // the last one of each kind is the one in use
                all.insert(format!("{kind} in use"), number.to_string());
            } else {
                all.extend(setting(line, &profile));
            }
        }
        Settings(all)
    }

    pub fn names(self) -> impl Iterator<Item = String> {
        self.0.into_keys()
    }

    /// Everything that `to` changes. `diff`: only what is not the default; `dump`: all.
    pub fn changes(diff: &str, dump: &str, to: &Settings) -> Vec<Item> {
        let (diff, dump) = (Settings::read(diff), Settings::read(dump));
        let old = |name: &String| dump.0.get(name).or(diff.0.get(name));
        let short = |value: &str| if value.is_empty() { "empty" } else { value }.to_string();
        let new = to.0.iter().filter(|(name, new)| old(name) != Some(new));
        let new = new.map(|(name, new)| {
            let old = old(name).map_or("default".into(), |o| short(o));
            (name.clone(), format!("{old} to {}", short(new)))
        });
        let gone = diff.0.iter().filter(|(name, _)| !to.0.contains_key(*name));
        let gone = gone.map(|(name, old)| (name.clone(), format!("{} to default", short(old))));
        new.chain(gone).collect()
    }
}

#[cfg(test)]
#[path = "settings_tests.rs"]
mod tests;
