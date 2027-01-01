//! The settings of tinkerglass' own Network, taken over once. Its file stays as it is.

use std::path::Path;
use std::{fs, io};

use crate::{old_band, Supervisor};

const ID: &str = "network";
const BANDS: [(&str, &str); 4] = [
    ("24", "2.4 GHz"),
    ("5low", old_band::NEW),
    ("5", old_band::NEW),
    ("both", old_band::NEW),
];

pub fn take(core: &mut Supervisor, file: &Path) {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                eprintln!("{}: {e}", file.display());
            }
            return;
        }
    };
    for line in text.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        match core.set(ID, key, translate(key, value)) {
            Ok(()) => eprintln!("network: {key} is taken over"),
            // a comment, or one that ours does not have
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            // never the value: it may be a password
            Err(e) => eprintln!("network: {key} is not taken over: {e}"),
        }
    }
}

fn translate<'a>(key: &str, value: &'a str) -> &'a str {
    match (key, value) {
        ("hotspot_5g", "1" | "true") => "on",
        ("hotspot_5g", "0" | "false") => "off",
        ("band", _) => BANDS
            .iter()
            .find(|(old, _)| *old == value)
            .map_or(value, |(_, new)| new),
        _ => value,
    }
}
