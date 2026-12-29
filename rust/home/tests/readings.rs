//! What Home reads from the system's own files, on made-up goggles. A process of its own: TG_ROOT counts for all of it.

use std::fs;
use std::path::PathBuf;

use home_pages::logs::{self, Level};
use home_pages::readings::{Meter, Reading, What};
use home_pages::slot;

struct Goggles(PathBuf);

impl Goggles {
    fn put(&self, name: &str, text: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn reading(what: What) -> Reading {
    let at = What::ALL.iter().position(|w| *w == what).unwrap();
    Meter::default().take(1000, slot::State::default())[at].clone()
}

fn memory(goggles: &Goggles) {
    assert_eq!((&*reading(What::Memory).value, &*reading(What::Swap).value), ("Unknown", "Unknown"));
    goggles.put("proc/meminfo", "MemTotal: 2000000 kB\nMemAvailable: 82000 kB\nSwapTotal: 152572 kB\nSwapFree: 0 kB\n");
    assert_eq!(reading(What::Memory).value, "80 MB free");
    let swap = reading(What::Swap);
    assert_eq!((&*swap.value, swap.percent, swap.fills), ("149 MB used", Some(100), false));
    goggles.put("proc/meminfo", "SwapTotal: 0 kB\nSwapFree: 0 kB\n");
    assert_eq!((&*reading(What::Swap).value, &*reading(What::Memory).value), ("None", "Unknown"));
}

fn log_files(goggles: &Goggles) {
    let texts = || logs::load("/log", Level::Info, "").lines.into_iter().map(|l| l.text).collect::<Vec<_>>();
    assert!(texts().is_empty());
    goggles.put("log.1", "2026-12-27T13:00:00.000Z I a[1] before\n");
    goggles.put("log", "2026-12-27T14:00:00.000Z I a[1] now\n");
    assert_eq!(texts(), ["now", "before"]);
    // only its end is read, from the first whole line on, and not the file before it
    goggles.put("log", &format!("{}\n2026-12-27T14:00:00.000Z I a[1] last\n", "x".repeat(200_000)));
    assert_eq!(texts(), ["last"]);
}

#[test]
fn files_of_the_system() {
    let goggles = Goggles(std::env::temp_dir().join(format!("home-test-{}-readings", std::process::id())));
    fs::create_dir_all(&goggles.0).unwrap();
    std::env::set_var("TG_ROOT", &goggles.0);
    memory(&goggles);
    log_files(&goggles);
}
