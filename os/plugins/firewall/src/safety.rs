//! Whether the firewall may be changed now: only when no aircraft is connected and none that was lost may still be flying.
//! Home writes what DJI's link has (`run/radio/dji`, mods/home/preload/dji_say.h); every receiver says when it has the radio.

use std::fs;
use std::path::Path;

use tg_receivers::{Dji, Radio, Receivers};

const ARMED: &str = "Drone armed";
const CONNECTED: &str = "DJI drone connected, may be armed";
const LOST: &str = "DJI drone lost while armed";
const UNKNOWN: &str = "Drone status unknown";

/// `Err`: why not, for the user.
pub fn is_safe(home: &Path, proc: &Path) -> Result<(), &'static str> {
    let boot = fs::read_to_string(proc.join("sys/kernel/random/boot_id")).unwrap_or_default();
    let boot = boot.trim();
    let receivers = Receivers::installed(proc.parent().unwrap_or(proc));
    if receivers.any_armed(home, boot) {
        return Err(ARMED);
    }
    match receivers.radio(home, boot) {
        Radio::Free => {}
        Radio::Receiver(_) => return Err("Receiver running"),
        Radio::Unclear(_) => return Err("Receiver status unknown"),
    }
    let Some(dji) = Dji::said(home, proc, boot) else {
        return Err(UNKNOWN);
    };
    let is_alive = |pid: u32| proc.join(pid.to_string()).exists();
    if !dji.pid.is_some_and(is_alive) {
        return Err(UNKNOWN);
    }
    match (dji.linked, dji.armed, dji.lost) {
        (_, Some(1), _) => Err(ARMED),
        // "not armed" is not proven while it is connected
        (Some(1), ..) => Err(CONNECTED),
        (Some(0), Some(0 | -1), Some(0..)) if dji.may_be_flying() => Err(LOST),
        (Some(0), Some(0 | -1), Some(0..)) => Ok(()),
        _ => Err(UNKNOWN),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_without_any_aircraft_is_it_safe() {
        let dir = std::env::temp_dir().join(format!("tg-safe-{}", std::process::id()));
        let (home, proc) = (dir.join("home"), dir.join("proc"));
        for folder in [
            home.join("run/radio"),
            home.join("run/fpvos"),
            home.join("run/open_ofdm"),
            home.join("run/twotoz_analog"),
            home.join("run/fifth"),
            home.join("data/analog"),
            proc.join("5"),
            proc.join("sys/kernel/random"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(proc.join("sys/kernel/random/boot_id"), "abc\n").unwrap();
        fs::write(proc.join("uptime"), "100.00 1.00\n").unwrap();
        let says = |text: &str| {
            fs::write(home.join("run/radio/dji"), text).unwrap();
            is_safe(&home, &proc).is_ok()
        };
        assert!(is_safe(&home, &proc).is_err(), "nobody says anything");
        assert!(says(
            "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n"
        ));
        assert!(
            !says("boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=89000\n"),
            "an old word"
        );
        for bad in [
            "boot=old\npid=5\nlinked=0\narmed=0\nlost=0\n",
            "boot=abc\npid=6\nlinked=0\narmed=0\nlost=0\n",
            "boot=abc\n",
        ] {
            assert!(!says(bad), "{bad}");
        }
        let good = "boot=abc\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n";
        // one that came later says itself where it is
        let its = dir.join("vendor/tinkerglass/current/mods/fifth/assets");
        fs::create_dir_all(&its).unwrap();
        let text = "receiver=1\nsource=fifth\nname=Fifth\ndir=run/fifth\nlock=view.lock\n";
        fs::write(its.join("receiver.txt"), text).unwrap();
        for receiver in [
            "run/fpvos",
            "run/open_ofdm",
            "run/twotoz_analog",
            "run/fifth",
            "data/analog",
        ] {
            let folder = home.join(receiver);
            fs::write(folder.join("radio"), "abc\n").unwrap();
            assert!(!says(good), "{receiver} has the radio");
            fs::write(folder.join("radio"), "old\n").unwrap();
            assert!(says(good));
            fs::write(folder.join("flying"), "").unwrap();
            assert!(!says(good), "{receiver} sees an armed aircraft");
            fs::remove_file(folder.join("flying")).unwrap();
        }
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn what_djis_link_says() {
        let dir = std::env::temp_dir().join(format!("tg-safe-dji-{}", std::process::id()));
        let (home, proc) = (dir.join("home"), dir.join("proc"));
        for folder in [
            home.join("run/radio"),
            proc.join("5"),
            proc.join("sys/kernel/random"),
        ] {
            fs::create_dir_all(folder).unwrap();
        }
        fs::write(proc.join("sys/kernel/random/boot_id"), "abc\n").unwrap();
        fs::write(proc.join("uptime"), "100.00 1.00\n").unwrap();
        // the user has answered for the second loss
        fs::write(home.join("run/radio/answered"), "boot=abc\nlost=2\n").unwrap();
        for (rest, says) in [
            ("linked=0\narmed=0\nlost=0", Ok(())),
            ("linked=0\narmed=-1\nlost=0", Ok(())),
            ("linked=0\narmed=0\nlost=2\naloft=2", Ok(())),
            ("linked=0\narmed=-1\nlost=2\naloft=2", Ok(())),
            ("linked=0\narmed=0\nlost=3\naloft=3", Err(LOST)),
            ("linked=0\narmed=-1\nlost=1\naloft=1", Err(LOST)),
            // nobody knows of its motors: that locks nothing
            ("linked=0\narmed=-1\nlost=1\naloft=0", Ok(())),
            ("linked=0\narmed=-1\nlost=1", Ok(())),
            ("linked=0\narmed=1\nlost=0", Err(ARMED)),
            ("linked=0\narmed=1\nlost=2", Err(ARMED)),
            ("linked=1\narmed=1\nlost=0", Err(ARMED)),
            ("linked=-1\narmed=1\nlost=0", Err(ARMED)),
            ("armed=1", Err(ARMED)),
            ("linked=1\narmed=0\nlost=0", Err(CONNECTED)),
            ("linked=1\narmed=0\nlost=2", Err(CONNECTED)),
            ("linked=1\narmed=-1\nlost=0", Err(CONNECTED)),
            ("linked=-1\narmed=0\nlost=0", Err(UNKNOWN)),
            ("linked=-1\narmed=-1\nlost=2", Err(UNKNOWN)),
            ("linked=0\nlost=0", Err(UNKNOWN)),
            ("linked=0\narmed=0", Err(UNKNOWN)),
            ("armed=0\nlost=0", Err(UNKNOWN)),
            ("linked=x\narmed=0\nlost=0", Err(UNKNOWN)),
            ("linked=0\narmed=x\nlost=0", Err(UNKNOWN)),
            ("linked=0\narmed=7\nlost=0", Err(UNKNOWN)),
            ("linked=0\narmed=0\nlost=", Err(UNKNOWN)),
            ("linked=0\narmed=0\nlost=-1", Err(UNKNOWN)),
        ] {
            let text = format!("boot=abc\npid=5\n{rest}\nat=100000\n");
            fs::write(home.join("run/radio/dji"), text).unwrap();
            assert_eq!(is_safe(&home, &proc), says, "{rest:?}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
