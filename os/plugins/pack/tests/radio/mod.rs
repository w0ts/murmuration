//! The goggles' Wi-Fi in the test's folder: made-up programs, their answers and what they were asked.

use std::fs;

use crate::bench::Bench;

mod goggles;
pub use goggles::goggles;

pub const SIGNAL: &str = "RSSI=-50\nFREQUENCY=2437\nWIDTH=20 MHz\n";

pub fn new(name: &str) -> Bench {
    Bench::new(name, &["network"], goggles)
}

/// Another answer from now on, all at once.
pub fn fake(b: &Bench, file: &str, text: &str) {
    fs::write(b.dir.join("new"), text).unwrap();
    fs::rename(b.dir.join("new"), b.dir.join("fake").join(file)).unwrap();
}
pub fn faked(b: &Bench, file: &str) -> String {
    fs::read_to_string(b.dir.join("fake").join(file)).unwrap_or_default()
}
pub fn log(b: &Bench) -> Vec<String> {
    fs::read_to_string(b.dir.join("log"))
        .unwrap()
        .lines()
        .map(String::from)
        .collect()
}
pub fn up(b: &mut Bench) {
    b.core.switch("network", true);
    b.until("up", |b| b.core.network().is_some());
}
/// It could join none, and goes on trying.
pub fn tells(b: &mut Bench, why: &str) {
    // the text alone may still be the one from before: a network that is back comes before its text
    b.until(why, |b| {
        b.status("network").detail == why && b.core.network().is_none()
    });
    assert_eq!(b.status("network").text, "Not connected");
    assert!(b.core.network().is_none() && b.phase("network") == tg_core::Phase::On);
}
pub fn address(b: &Bench) -> &str {
    b.core.network().map_or("", |n| &n.address)
}
pub fn kill(pid: &str) {
    assert!(std::process::Command::new("kill")
        .args(["-9", pid])
        .status()
        .unwrap()
        .success());
}
