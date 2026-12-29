//! The flight controller on the USB-C port. Two parts of the goggles hang on USB too, DJI's radio among them: only makers of
//! what flight controllers use for USB are spoken to, never anything else.

use std::fs;
use std::path::{Path, PathBuf};

/// ST, Artery, Geehy, Raspberry Pi; and the chips that make a serial line for older ones: Silicon Labs, FTDI, WCH.
const MAKERS: [&str; 7] = ["0483", "2e3c", "314b", "2e8a", "10c4", "0403", "1a86"];
/// ST's and Artery's number for a chip that waits for new firmware.
const UPDATE_MODE: &str = "df11";
const LINES: [&str; 8] = [
    "ttyACM0", "ttyACM1", "ttyACM2", "ttyACM3", "ttyUSB0", "ttyUSB1", "ttyUSB2", "ttyUSB3",
];

#[derive(Debug, PartialEq)]
pub enum Found {
    Nothing,
    /// Waits for new firmware.
    UpdateMode,
    /// It is there, but the goggles' system gives no serial line for it.
    NoLine,
    Line(PathBuf),
}

/// `root`: `/` on the goggles.
pub fn find(root: &Path) -> Found {
    let is_ours = |name: &&str| {
        let device = fs::canonicalize(root.join("sys/class/tty").join(name).join("device"));
        device.is_ok_and(|d| d.ancestors().find_map(maker).is_some_and(|m| is_maker(&m)))
    };
    let lines = LINES.iter().copied().filter(is_ours);
    if let Some(line) = lines.map(|n| root.join("dev").join(n)).find(|p| p.exists()) {
        return Found::Line(line);
    }
    let devices = fs::read_dir(root.join("sys/bus/usb/devices"))
        .into_iter()
        .flatten()
        .flatten();
    let ours = devices
        .map(|d| d.path())
        .filter(|d| maker(d).is_some_and(|m| is_maker(&m)));
    let products: Vec<String> = ours
        .map(|d| word(&d.join("idProduct")).unwrap_or_default())
        .collect();
    match products.iter().any(|p| p == UPDATE_MODE) {
        true => Found::UpdateMode,
        false if products.is_empty() => Found::Nothing,
        false => Found::NoLine,
    }
}

fn word(file: &Path) -> Option<String> {
    fs::read_to_string(file)
        .ok()
        .map(|t| t.trim().to_lowercase())
}

fn maker(device: &Path) -> Option<String> {
    word(&device.join("idVendor"))
}

fn is_maker(id: &str) -> bool {
    MAKERS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn only_a_flight_controller_is_found() {
        let f = Folder::new("find");
        assert_eq!(find(&f.0), Found::Nothing);
        // the goggles' own parts, as in a saved log
        f.usb("1-1", "18d1", "d00d", None);
        f.usb("2-1", "2ca3", "1020", Some("ttyACM0"));
        f.usb("3-1", "05ac", "1905", Some("ttyUSB0"));
        assert_eq!(find(&f.0), Found::Nothing);
        f.usb("3-2", "0483", "DF11", None);
        assert_eq!(find(&f.0), Found::UpdateMode);
        f.usb("3-2", "0483", "5740", None);
        assert_eq!(find(&f.0), Found::NoLine);
        f.usb("3-2", "0483", "5740", Some("ttyACM1"));
        assert_eq!(find(&f.0), Found::Line(f.0.join("dev/ttyACM1")));
    }
}
