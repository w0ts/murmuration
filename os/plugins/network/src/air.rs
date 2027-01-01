//! Whether an aircraft may be in the air. Home writes what DJI's link has (`run/radio/dji`, mods/home/preload/dji_say.h);
//! it and the receivers keep a file `flying` while an aircraft is armed.

use std::fs;
use std::path::Path;

use tg_receivers::{Dji, Radio, Receivers};

/// For the page.
pub const WHY: &str = "5 GHz locked: drone connected or flying";

/// Seconds after power-on.
const HOME_SPEAKS_WITHIN: f64 = 60.0;

/// What the running receiver says, every 2 s: `video=1` with a picture. Its `armed=` counts for nothing here: a running
/// picture is what a new link could cost, whether its drone is armed or not.
const STATUS: &str = "run/radio/status";
/// Seconds, how old that may be. It has no start's number.
const FRESH: f64 = 10.0;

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

/// Whether Home says that DJI's link has nothing: not connected, armed or lost, by no receiver either. `None`: nobody knows.
pub fn is_clear(home: &Path, proc: &Path) -> Option<bool> {
    let boot = this_start(proc);
    if Receivers::installed(proc.parent().unwrap_or(proc)).any_armed(home, &boot) {
        return Some(false);
    }
    let dji = Dji::said(home, proc, &boot)?;
    if dji.linked == Some(1) || dji.armed == Some(1) || dji.may_be_flying() {
        return Some(false);
    }
    (dji.linked == Some(0) && dji.lost.is_some()).then_some(true)
}

/// Just after power-on, before Home's first word.
pub fn waits_for_home(home: &Path, proc: &Path) -> bool {
    is_starting(proc) && Dji::said(home, proc, &this_start(proc)).is_none()
}

/// Whether the link must not be made anew now. An aircraft is armed, or was lost and may fly. DJI's is linked and not said to be
/// disarmed. A receiver has a picture. `loads`: a driver is loaded for it, which is nothing beside any
/// receiver, with a picture or without.
pub fn forbids_a_try(home: &Path, proc: &Path, loads: bool) -> bool {
    let boot = this_start(proc);
    let dji = Dji::said(home, proc, &boot).is_some_and(|d| {
        let linked = d.linked == Some(1) && (loads || d.armed != Some(0));
        linked || d.armed == Some(1) || d.may_be_flying()
    });
    let all = Receivers::installed(proc.parent().unwrap_or(proc));
    let receives = || Receivers::is_wanted(home, &boot) || all.radio(home, &boot) != Radio::Free;
    dji || all.any_armed(home, &boot)
        || loads && receives()
        || has_a_picture(home) && (is_fresh(home, proc) || receives())
}

fn status(home: &Path, key: &str) -> Option<String> {
    let text = fs::read_to_string(home.join(STATUS)).ok()?;
    let mut all = text.lines().rev().filter_map(|l| l.split_once('='));
    all.find(|(k, _)| *k == key).map(|(_, v)| v.trim().into())
}

fn has_a_picture(home: &Path) -> bool {
    status(home, "video").as_deref() == Some("1")
}

/// Also when nobody can tell. An old one may be from a receiver that is gone.
fn is_fresh(home: &Path, proc: &Path) -> bool {
    let at = status(home, "at").and_then(|at| at.parse::<f64>().ok());
    let age = since_power_on(proc)
        .zip(at)
        .map(|(now, at)| now - at / 1000.0);
    age.is_none_or(|age| (-1.0..=FRESH).contains(&age))
}

/// Its number. Empty when it cannot be read.
pub fn this_start(proc: &Path) -> String {
    let text = fs::read_to_string(proc.join("sys/kernel/random/boot_id")).unwrap_or_default();
    text.trim().into()
}

/// The goggles went on less than a minute ago.
fn is_starting(proc: &Path) -> bool {
    since_power_on(proc).is_some_and(|s| s < HOME_SPEAKS_WITHIN)
}

/// Seconds.
fn since_power_on(proc: &Path) -> Option<f64> {
    let text = fs::read_to_string(proc.join("uptime")).ok()?;
    text.split_whitespace().next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DJI's word, the receiver's, and which one is wanted. Then whether a try waits with the interface there, and without it.
    #[test]
    fn what_forbids_another_try() {
        let root = std::env::temp_dir().join(format!("tg-try-{}", std::process::id()));
        let (home, proc) = (root.join("home"), root.join("proc"));
        fs::create_dir_all(home.join("run/radio")).unwrap();
        fs::create_dir_all(proc.join("sys/kernel/random")).unwrap();
        fs::write(proc.join("sys/kernel/random/boot_id"), "abc\n").unwrap();
        fs::write(proc.join("uptime"), "100.00 1.00\n").unwrap();
        let none = "linked=0\narmed=0\nlost=0";
        for (dji, status, want, there, gone) in [
            (none, "", "none", false, false),
            (none, "", "analog", false, true),
            // a picture counts, and nothing else that a receiver says
            (
                none,
                "source=analog\nvideo=1\nat=99000\n",
                "analog",
                true,
                true,
            ),
            (
                none,
                "source=analog\nvideo=0\nat=99000\n",
                "analog",
                false,
                true,
            ),
            (
                none,
                "source=fpvos\nvideo=1\narmed=0\nat=99000\n",
                "fpvos",
                true,
                true,
            ),
            (
                none,
                "source=fpvos\nvideo=0\narmed=1\nat=99000\n",
                "fpvos",
                false,
                true,
            ),
            // the clock that it was written with stands still in sleep
            (
                none,
                "source=analog\nvideo=1\nat=9000\n",
                "analog",
                true,
                true,
            ),
            (
                none,
                "source=analog\nvideo=1\nat=99000\n",
                "none",
                true,
                true,
            ),
            (none, "source=analog\nvideo=1\n", "none", true, true),
            // of a receiver that is gone, or of an earlier start
            (
                none,
                "source=analog\nvideo=1\nat=9000\n",
                "none",
                false,
                false,
            ),
            (
                none,
                "source=fpvos\narmed=1\nat=900000\n",
                "none",
                false,
                false,
            ),
            ("linked=1\narmed=0\nlost=0", "", "none", false, true),
            ("linked=1\narmed=-1\nlost=0", "", "none", true, true),
            ("linked=1\narmed=1\nlost=0", "", "none", true, true),
            (
                "linked=0\narmed=-1\nlost=2\naloft=2",
                "",
                "none",
                true,
                true,
            ),
            // nobody knows of its motors: that locks nothing
            (
                "linked=0\narmed=-1\nlost=2\naloft=0",
                "",
                "none",
                false,
                false,
            ),
            ("linked=-1\narmed=-1\nlost=0", "", "none", false, false),
        ] {
            let said = [
                ("dji", format!("boot=abc\npid=5\n{dji}\nat=99000\n")),
                ("status", status.into()),
                ("want", format!("boot=abc\nseq=1\nsource={want}\nup=0\n")),
            ];
            for (file, text) in said {
                fs::write(home.join("run/radio").join(file), text).unwrap();
            }
            let waits = [false, true].map(|loads| forbids_a_try(&home, &proc, loads));
            assert_eq!(waits, [there, gone], "{dji} {status} {want}");
        }
        fs::remove_dir_all(root).unwrap();
    }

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
            ("linked=0\narmed=-1\nlost=2\naloft=2", true),
            ("linked=0\narmed=-1\nlost=2\naloft=0", false),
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
