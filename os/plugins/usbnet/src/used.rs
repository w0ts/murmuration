//! Whether somebody uses USB, or the goggles, right now. Then it is not taken apart: a picture would stop, a copy would break, and with an
//! aircraft in the air nothing is tried at all.

use std::fs;
use std::io;
use std::path::Path;

use tg_air::Air;

use crate::gadget::{Files, Gadget};

const SOCKETS: &str = "proc/net/unix";
/// `SS_CONNECTED` of the kernel, as its list has it.
const CONNECTED: &str = "03";
const RUN: &str = "/data/tinkerglass/run/";
/// Over the cable a computer's stream ends at one of these: the drone's picture and PC display (`tg_stream.h`), and the web page by `adb`.
const STREAMS: [&str; 2] = ["/stream.sock", "/usb.sock"];
/// `core.link` has a file `used.<its number>.<which link>` here while a computer's program talks with it. In it is the start of the goggles
/// it is about: the storage keeps it when they are switched off, and later another program has that number.
const LINK: &str = "data/tinkerglass/run/link";
const USED: &str = "used.";
const BOOT: &str = "proc/sys/kernel/random/boot_id";

/// Why USB has to stay as it is. When something cannot be read, too. With our part in another mode only [`crate::away`] lets go of it, and
/// only at once: later somebody may be copying.
pub fn why<F: Files>(root: &Path, gadget: &Gadget<F>) -> Option<&'static str> {
    if gadget.is_added() && !gadget.is_our_mode() {
        return Some("USB in another mode");
    }
    if gadget.is_card_lent() {
        return Some("SD card lent");
    }
    if Air::look(root) != Air::Clear {
        return Some("drone or receiver on, or unknown");
    }
    let Ok(sockets) = fs::read_to_string(root.join(SOCKETS)) else {
        return Some("USB use unknown");
    };
    if has_stream(&sockets) {
        return Some("USB stream");
    }
    has_session(root).then_some("web app connected")
}

/// `Num RefCount Protocol Flags Type St Inode Path`: one that was taken has the path of the one that listens.
fn has_stream(sockets: &str) -> bool {
    sockets.lines().any(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let &[_, _, _, _, _, state, _, path] = &words[..] else {
            return false;
        };
        let is_ours = path.starts_with(RUN) && STREAMS.iter().any(|end| path.ends_with(end));
        state == CONNECTED && is_ours
    })
}

fn has_session(root: &Path) -> bool {
    let start = |file: &Path| {
        let text = fs::read_to_string(file).unwrap_or_default();
        Some(text.trim().to_string()).filter(|start| !start.is_empty())
    };
    let boot = start(&root.join(BOOT));
    // one that does not say of which start it is counts as of this one
    let is_now = |file: &fs::DirEntry| match (start(&file.path()), &boot) {
        (Some(its), Some(boot)) => its == *boot,
        _ => true,
    };
    let all = match fs::read_dir(root.join(LINK)) {
        Ok(all) => all.flatten(),
        Err(e) => return e.kind() != io::ErrorKind::NotFound,
    };
    all.filter(is_now)
        .filter_map(|file| file.file_name().into_string().ok())
        .filter_map(|name| Some(name.strip_prefix(USED)?.split_once('.')?.0.to_string()))
        // one that crashed left its file
        .any(|pid| root.join("proc").join(pid).exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_over_the_cable() {
        let head = "Num       RefCount Protocol Flags    Type St Inode Path\n";
        let one = |state: &str, path: &str| {
            has_stream(&format!(
                "{head}0000000000000000: 00000003 00000000 00000000 0001 {state} 24938 {path}\n"
            ))
        };
        assert!(one("03", "/data/tinkerglass/run/pcdisplay/stream.sock"));
        assert!(one("03", "/data/tinkerglass/run/airdrop/usb.sock"));
        // it only listens
        assert!(!one("01", "/data/tinkerglass/run/pcdisplay/stream.sock"));
        assert!(!one("03", "/data/tinkerglass/run/core/core.sock"));
        assert!(!one("03", "/dev/socket/stream.sock"));
        assert!(!one("03", ""));
        assert!(!has_stream(head));
    }

    #[test]
    fn a_program_at_the_link() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-used-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        assert!(!has_session(&root));
        fs::create_dir_all(root.join(LINK)).unwrap();
        fs::write(root.join(LINK).join("link.lock"), "").unwrap();
        fs::create_dir_all(root.join(BOOT).parent().unwrap()).unwrap();
        fs::write(root.join(BOOT), "this-start\n").unwrap();
        let used = |text: &str| fs::write(root.join(LINK).join("used.71.0"), text).unwrap();
        used("this-start\n");
        assert!(!has_session(&root), "left by one that is gone");
        fs::create_dir_all(root.join("proc/71")).unwrap();
        assert!(has_session(&root));
        used("an-earlier-start\n");
        assert!(!has_session(&root), "the goggles were off since");
        // not to be told: it counts as one
        used("");
        assert!(has_session(&root), "an empty file");
        fs::write(root.join(LINK).join("used.71.0"), [0xff]).unwrap();
        assert!(has_session(&root), "a damaged file");
        used("an-earlier-start\n");
        fs::write(root.join(BOOT), "").unwrap();
        assert!(has_session(&root), "a start without a number");
        fs::remove_dir_all(root.join(LINK)).unwrap();
        assert!(!has_session(&root));
        fs::write(root.join(LINK), "").unwrap();
        assert!(has_session(&root), "a folder that cannot be read");
        fs::remove_dir_all(&root).unwrap();
    }
}
