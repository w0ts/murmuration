//! Whether an aircraft may be in the air. Home writes what DJI's link has (`run/radio/dji`, mods/home/preload/dji_say.h);
//! it and the receivers keep a file `flying` while an aircraft is armed.

use std::fs;
use std::path::Path;

use tg_receivers::{Dji, Receivers};

/// For the page.
pub const WHY: &str = "5 GHz locked: drone connected or flying";

/// Seconds after power-on.
const HOME_SPEAKS_WITHIN: f64 = 60.0;

/// Connected, armed, or lost and nobody has answered for it. Asked anew each time. Once Home has spoken in this start, "not
/// known whether one is connected" counts, too. Nothing said at all counts only in the first minute after power-on, until Home
/// is up: without Home there would never be 5 GHz.
pub fn is_near(home: &Path, proc: &Path) -> bool {
    let boot = this_start(proc);
    // DJI's screen may start again while it flies: its last words count, too. Old ones only when they warn, else nobody knows
    let dji = Dji::said(home, proc, &boot).map_or_else(
        || is_starting(proc),
        |d| d.linked != Some(0) || d.armed == Some(1) || d.may_be_flying(),
    );
    // `flying` says so whoever has the radio, and what an earlier start left is removed when DJI's screen starts
    dji || Receivers::installed(proc.parent().unwrap_or(proc)).any_armed(home, &boot)
}

/// Its number. Empty when it cannot be read.
pub fn this_start(proc: &Path) -> String {
    let text = fs::read_to_string(proc.join("sys/kernel/random/boot_id")).unwrap_or_default();
    text.trim().into()
}

/// The goggles went on less than a minute ago.
fn is_starting(proc: &Path) -> bool {
    let text = fs::read_to_string(proc.join("uptime")).unwrap_or_default();
    let seconds = text.split_whitespace().next().map(str::parse::<f64>);
    matches!(seconds, Some(Ok(s)) if s < HOME_SPEAKS_WITHIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_known_is_near() {
        let root = std::env::temp_dir().join(format!("tg-near-{}", std::process::id()));
        let (home, proc) = (root.join("home"), root.join("proc"));
        fs::create_dir_all(home.join("run/radio")).unwrap();
        fs::create_dir_all(proc.join("sys/kernel/random")).unwrap();
        fs::write(proc.join("sys/kernel/random/boot_id"), "abc\n").unwrap();
        assert!(!is_near(&home, &proc), "nobody has said anything");
        for (uptime, near) in [("7.31 20.02\n", true), ("60.00 99.1\n", false), ("", false)] {
            fs::write(proc.join("uptime"), uptime).unwrap();
            assert_eq!(is_near(&home, &proc), near, "{uptime}");
        }
        fs::write(proc.join("uptime"), "7.31 20.02\n").unwrap();
        for (said, near) in [
            ("linked=0\narmed=0\nlost=0", false),
            ("linked=0\narmed=-1\nlost=0", false),
            ("linked=0\narmed=-1\nlost=2", true),
            ("linked=1\narmed=-1\nlost=0", true),
            ("linked=-1\narmed=-1\nlost=0", true),
            ("armed=-1\nlost=0", true),
        ] {
            fs::write(
                home.join("run/radio/dji"),
                format!("boot=abc\npid=5\n{said}\nat=7000\n"),
            )
            .unwrap();
            assert_eq!(is_near(&home, &proc), near, "{said}");
        }
        // Home hangs or was killed. In the first minute or long after: what it said last does not clear the way for 5 GHz
        let free = "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=7000\n";
        fs::write(home.join("run/radio/dji"), free).unwrap();
        for (uptime, near) in [
            ("14.30 1.0\n", false),
            ("17.01 1.0\n", true),
            ("3600.00 1.0\n", true),
        ] {
            fs::write(proc.join("uptime"), uptime).unwrap();
            assert_eq!(is_near(&home, &proc), near, "{uptime}");
        }
        fs::write(proc.join("uptime"), "7.31 20.02\n").unwrap();
        for cut in 0..free.len() {
            fs::write(home.join("run/radio/dji"), &free[..cut]).unwrap();
            assert!(is_near(&home, &proc), "cut after {cut}");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
