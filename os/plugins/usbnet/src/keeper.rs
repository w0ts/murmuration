//! When we end while USB is still let go, nobody would take it any more: `adb` would be gone until the goggles are switched off and on.
//! And a computer may stay connected without setting USB up again: then the goggles switch themselves off after 4 minutes. So a small script
//! of the system goes on without us until somebody has USB and the computer is back. In another mode it only takes what nobody is at: the core
//! may end our clean-up before that took USB again.

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use crate::gadget::{Gadget, CONTROLLERS, GADGET, MODE};
use crate::script;

const NAME: &str = "usbnet-keeper";
/// Seconds: before the first look, between two looks, USB let go, for the computer to come back.
const PAUSES: [&str; 4] = ["5", "3", "2", "8"];

/// `$1`: the gadget, `$2`: its controller, `$3`: our mode, `$4`: that controller's state, `$5`: whether a computer was there, then
/// [`PAUSES`]. Two looks with nobody: whoever just changes it needs less. Our part goes: nobody serves it any more. The pause before the first
/// look is for whoever is still at it. Another mode is taken when it has parts, and they are the same at the next look: tgd's pause between two
/// modes is 1 s. What cannot be read is left alone. A computer that did not set it up gets it again three times at most.
const SCRIPT: &str = r#"(
g=$1; c=$g/configs/c.1; first=$6; look=$7; off=$8; back=$9; turns=0
is_ours() { [ "$(cat "$g/configs/c.1/strings/0x409/configuration")" = "$mode" ] && [ -L "$g/configs/c.1/f1" ] && [ -L "$g/configs/c.1/f10" ]; }
is_free() { is_ours && [ -z "$(cat "$g/UDC")" ]; }
is_lost() { [ "$there" = yes ] && [ $turns -lt 3 ] && is_ours && [ -n "$(cat "$g/UDC")" ] && case "$(cat "$state")" in configured|suspended) false ;; esac; }
is_left() {
    name=$(cat "$c/strings/0x409/configuration") || return 1
    [ "$name" = "$mode" ] && [ -L "$c/f1" ] && [ -L "$c/f10" ] && return 1
    parts=; for part in "$c"/*; do [ -L "$part" ] && [ "$part" != "$c/f11" ] && parts="$parts $part"; done
    bound=$(cat "$g/UDC") && [ -z "$bound" ] && [ -n "$parts" ]
}
take() { rm -f "$g/configs/c.1/f11"; echo "$udc" > "$g/UDC"; [ "$there" = no ] || is_free || sleep $back; }
udc=$2; mode=$3; state=$4; there=$5
sleep $first
while :; do
    if is_free; then
        sleep $look
        is_free || continue
        take
    elif is_lost; then
        sleep $look
        is_lost || continue
        turns=$((turns + 1))
        echo > "$g/UDC"
        sleep $off
        is_free || continue
        take
    elif is_left; then
        was="$name $parts"
        sleep $look
        is_left && [ "$name $parts" = "$was" ] || continue
        take
    else
        break
    fi
done
) > /dev/null 2>&1 &"#;

/// Returns at once. `has_computer`: one was there, so it has to come back. When it cannot leave the session's group it runs all the same:
/// better than nobody.
pub fn start(root: &Path, gadget: &Gadget, has_computer: bool) -> io::Result<()> {
    start_with(root, gadget, has_computer, PAUSES)
}

fn start_with(
    root: &Path,
    gadget: &Gadget,
    has_computer: bool,
    pauses: [&str; 4],
) -> io::Result<()> {
    let controller = gadget.controller()?;
    let state = root.join(CONTROLLERS).join(&controller).join("state");
    let gadget = root.join(GADGET);
    let there = if has_computer { "yes" } else { "no" };
    let words: [&OsStr; 5] = [
        gadget.as_ref(),
        controller.as_ref(),
        MODE.as_ref(),
        state.as_ref(),
        there.as_ref(),
    ];
    let pauses = pauses.map(AsRef::as_ref);
    script::start(root, NAME, SCRIPT, words.into_iter().chain(pauses), false)
}

/// One is still at it: whoever wants to change USB waits for its end.
pub fn is_there(root: &Path) -> bool {
    script::is_there(root, NAME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const USB: &str = "usb.0";
    /// Shorter than in the goggles. The test stands in for the kernel and looks every 5 ms.
    const SHORT: [&str; 4] = ["0.1", "0.1", "0.1", "0.2"];

    struct Fake(PathBuf);

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Fake {
        /// `bound`: somebody has USB. Our part is still in.
        fn new(name: &str, bound: bool) -> Self {
            let root = std::env::temp_dir()
                .join(format!("tg-usbnet-keeper-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            let fake = Fake(root);
            fake.put("system/bin/x", "");
            symlink("/bin/sh", fake.0.join("system/bin/sh")).unwrap();
            fake.put(
                &format!("{GADGET}/configs/c.1/strings/0x409/configuration"),
                MODE,
            );
            for part in ["f1", "f10", "f11"] {
                symlink("x", fake.0.join(GADGET).join("configs/c.1").join(part)).unwrap();
            }
            fake.put(&format!("{GADGET}/UDC"), if bound { USB } else { "\n" });
            fake.says("addressed");
            fake
        }
        fn put(&self, file: &str, text: &str) {
            let file = self.0.join(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        fn says(&self, state: &str) {
            self.put(&format!("{CONTROLLERS}/{USB}/state"), state);
        }
        fn is_bound(&self) -> bool {
            let udc = fs::read_to_string(self.0.join(GADGET).join("UDC")).unwrap();
            !udc.trim().is_empty()
        }
        /// The computer sets USB up after it was taken so many times. Says how often it was let go, within these seconds.
        fn runs(&self, has_computer: bool, sets_up_after: usize, seconds: u64) -> usize {
            start_with(&self.0, &Gadget::new(&self.0), has_computer, SHORT).unwrap();
            let end = Instant::now() + Duration::from_secs(seconds);
            let (mut was, mut taken, mut let_go) = (self.is_bound(), 0, 0);
            while Instant::now() < end {
                let is = self.is_bound();
                if is && !was {
                    taken += 1;
                    if taken >= sets_up_after {
                        self.says("configured");
                    }
                }
                let_go += usize::from(was && !is);
                was = is;
                sleep(Duration::from_millis(5));
            }
            let_go
        }
        fn has_ours(&self) -> bool {
            let part = self.0.join(GADGET).join("configs/c.1/f11");
            part.symlink_metadata().is_ok()
        }
    }

    #[test]
    fn usb_that_is_let_go_is_taken() {
        let fake = Fake::new("free", false);
        assert_eq!(fake.runs(false, 9, 2), 0);
        assert!(fake.is_bound() && !fake.has_ours());
    }

    /// They only keep the adapter out. `adb` comes back whatever they say.
    #[test]
    fn damaged_notes_keep_nobody_off_the_cable() {
        let fake = Fake::new("damaged", false);
        for note in ["tries", "in", "adds", "lent", "mark"] {
            let note = fake.0.join(crate::KEPT).join(note);
            fs::create_dir_all(note.parent().unwrap()).unwrap();
            fs::write(note, [0xff]).unwrap();
        }
        // it was made since the goggles were switched on
        let made = fake.0.join(GADGET).join("functions/ecm.tg");
        fs::create_dir_all(made).unwrap();
        // whether a program is at the link, and whether a drone is on, is not known either
        fake.put("data/tinkerglass/run/link", "");
        let gadget = Gadget::new(&fake.0);
        assert!(crate::used::why(&fake.0, &gadget).is_some());
        crate::clear(&fake.0).unwrap();
        assert!(fake.is_bound() && !fake.has_ours());
    }

    /// The core ends the plugin's group of processes at each end, also at one in good order.
    #[test]
    fn it_outlives_the_plugins_group() {
        let fake = Fake::new("group", false);
        start(&fake.0, &Gadget::new(&fake.0), false).unwrap();
        let groups = crate::script::tests::running(NAME, &fake.0);
        let ours = rustix::process::getpgrp().as_raw_nonzero().get();
        assert_eq!(groups.len(), 1, "{groups:?}");
        assert_ne!(groups[0], ours);
    }

    #[test]
    fn a_computer_that_does_not_come_back_gets_it_again() {
        let fake = Fake::new("again", false);
        assert_eq!(fake.runs(true, 3, 4), 2);
        assert!(fake.is_bound() && !fake.has_ours());
    }

    #[test]
    fn not_without_an_end_and_not_without_a_computer() {
        let fake = Fake::new("end", true);
        assert_eq!(fake.runs(true, 99, 5), 3);
        assert!(fake.is_bound());
        let fake = Fake::new("nobody", true);
        assert_eq!(fake.runs(false, 99, 1), 0);
        // asleep is there
        let fake = Fake::new("asleep", true);
        fake.says("suspended");
        assert_eq!(fake.runs(true, 99, 1), 0);
    }

    /// Another mode, and USB is let go in it.
    fn other(name: &str) -> Fake {
        let fake = Fake::new(name, false);
        let mode = format!("{GADGET}/configs/c.1/strings/0x409/configuration");
        fake.put(&mode, "rndis");
        fake
    }

    /// The clean-up let go of USB, and the core ended it before it took USB again.
    #[test]
    fn another_mode_is_taken_when_nobody_is_at_it() {
        let fake = other("mode");
        assert_eq!(fake.runs(true, 99, 1), 0);
        assert!(fake.is_bound() && !fake.has_ours());
    }

    /// That is init's "none".
    #[test]
    fn a_mode_without_parts_is_left_alone() {
        let fake = other("none");
        for part in ["f1", "f10"] {
            fs::remove_file(fake.0.join(GADGET).join("configs/c.1").join(part)).unwrap();
        }
        assert_eq!(fake.runs(true, 99, 1), 0);
        assert!(!fake.is_bound() && fake.has_ours());
    }

    #[test]
    fn whoever_is_still_at_another_mode_is_left_alone() {
        let fake = other("busy");
        let part = |n: u32| fake.0.join(GADGET).join(format!("configs/c.1/g{n}"));
        let looks = ["0.1", "0.5", "0.1", "0.2"];
        start_with(&fake.0, &Gadget::new(&fake.0), false, looks).unwrap();
        for n in 0..8 {
            symlink("x", part(n)).unwrap();
            sleep(Duration::from_millis(200));
            assert!(!fake.is_bound() && fake.has_ours(), "{n}");
        }
        // it takes USB itself in the end, and that stays
        fake.put(&format!("{GADGET}/UDC"), "init's");
        sleep(Duration::from_millis(1500));
        let udc = fs::read_to_string(fake.0.join(GADGET).join("UDC")).unwrap();
        assert!(udc == "init's" && fake.has_ours());
    }

    /// Who has USB, or which mode it is.
    #[test]
    fn what_cannot_be_read_is_left_alone() {
        for file in ["UDC", "configs/c.1/strings/0x409/configuration"] {
            let fake = other("unread");
            let file = fake.0.join(GADGET).join(file);
            fs::remove_file(&file).unwrap();
            fs::create_dir(&file).unwrap();
            start_with(&fake.0, &Gadget::new(&fake.0), false, SHORT).unwrap();
            sleep(Duration::from_secs(1));
            assert!(fake.has_ours(), "{file:?}");
        }
    }

    #[test]
    fn whether_one_is_there() {
        let fake = Fake::new("proc", true);
        fake.put("proc/12/cmdline", "sh\0-c\0usbnet-keepers\0");
        assert!(!is_there(&fake.0));
        fake.put("proc/13/cmdline", "sh\0-c\0(...)\0usbnet-keeper\0/sys\0");
        assert!(is_there(&fake.0));
    }
}
