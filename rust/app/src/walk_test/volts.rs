//! The battery in the flight controller's OSD, noted for a recording's subtitles: as of when it came, and an old one not at all

use std::fs;

use super::{later, World};

/// `ago`: how old the letters are. When the battery was noted, in seconds of the clock, and what the clock says now
fn noted(w: &World, ago: i64) -> (Vec<i64>, i64) {
    w.away("data/home/flight");
    let (mut app, lock) = w.analog();
    let mut file = format!("source=analog at={} cols=20 rows=1 fc=BTFL\n", app.now - ago).into_bytes();
    let mut row = b"\x9115.8\x06".to_vec();
    row.resize(20, 0);
    file.extend(row.into_iter().flat_map(|c| [c, 0]));
    fs::write(w.0.join("run/radio/osd"), file).unwrap();
    later(&mut app, 1000);
    drop(lock);
    w.away("run/radio/status");
    let mut said = String::new();
    for _ in 0..100 {
        later(&mut app, 100);
        said = fs::read_to_string(w.0.join("data/home/flight")).unwrap_or_default();
        if !said.is_empty() || !app.is_running() {
            break;
        }
    }
    later(&mut app, 1000);
    said = fs::read_to_string(w.0.join("data/home/flight")).unwrap_or(said);
    w.away("run/radio/osd");
    let at = said.lines().filter_map(|l| l.strip_prefix("v|")?.strip_suffix("|15.8")?.parse().ok()).collect();
    (at, crate::receiver::wall())
}

pub fn all(w: &World) {
    // read when 1.9 to 2.9 s old
    let (at, now) = noted(w, 1900);
    assert!(!at.is_empty() && at.iter().all(|at| (now - 60..now).contains(at)), "{at:?} {now}");
    assert_eq!(noted(w, 3100).0, [], "an old one");
}
