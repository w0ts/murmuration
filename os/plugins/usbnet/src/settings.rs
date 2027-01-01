//! What the kernel is told about one interface (`/proc/sys/net`).

use std::fs;
use std::path::{Path, PathBuf};

/// For each interface of the cable: no address of another one is given away, and only version 4 is spoken. The kernel only refuses to be led
/// elsewhere when the setting for all interfaces says so too; ours has the wall for that, and at DJI's there is no way out to change.
pub const QUIET: [(&str, &str, &str); 3] = [
    ("ipv4", "arp_ignore", "1"),
    ("ipv4", "accept_redirects", "0"),
    ("ipv6", "disable_ipv6", "1"),
];
/// For ours also: nothing passes through, only its own network is heard, and the wall counts.
pub const CLOSED: [(&str, &str, &str); 4] = [
    ("ipv4", "forwarding", "0"),
    ("ipv4", "send_redirects", "0"),
    ("ipv4", "rp_filter", "1"),
    ("ipv4", "disable_policy", "0"),
];

/// Which interfaces pass on what is not for the goggles, also those to come (`all`, `default`). When nobody can tell: that.
pub fn forwards(root: &Path) -> Option<String> {
    let all = root.join("proc/sys/net/ipv4/conf");
    let Ok(all) = fs::read_dir(all) else {
        return Some("not known".into());
    };
    let is_off = |one: &fs::DirEntry| {
        let is = fs::read_to_string(one.path().join("forwarding"));
        is.is_ok_and(|is| is.trim() == "0")
    };
    let on = all.flatten().filter(|one| !is_off(one));
    let mut on: Vec<_> = on
        .map(|one| one.file_name().to_string_lossy().into_owned())
        .collect();
    on.sort();
    Some(on.join(", ")).filter(|on| !on.is_empty())
}

pub struct Settings {
    root: PathBuf,
    /// As it was, of interfaces that are not ours. Also in `kept`: who comes after an end by force would take ours for theirs.
    was: Vec<(PathBuf, String)>,
    kept: PathBuf,
    boot: String,
}

/// Its first line is the start of the goggles that it is about: each has DJI's own values again.
const FILE: &str = "lent";
const BOOT: &str = "proc/sys/kernel/random/boot_id";

impl Settings {
    pub fn new(root: &Path, kept: &Path) -> Self {
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        let (boot, kept) = (boot.trim().to_string(), kept.join(FILE));
        let text = fs::read_to_string(&kept).unwrap_or_default();
        let mut lines = text.lines();
        let is_now = lines.next() == Some(&*boot);
        let was = lines.filter(|_| is_now).filter_map(|line| {
            let (value, file) = line.split_once(' ')?;
            Some((PathBuf::from(file), value.to_string()))
        });
        Settings {
            root: root.into(),
            was: was.collect(),
            kept,
            boot,
        }
    }

    fn keep(&self) -> Result<(), String> {
        let all = self.was.iter();
        let all = all.map(|(file, value)| format!("{value} {}\n", file.display()));
        let text = format!("{}\n{}", self.boot, all.collect::<String>());
        let folder = self.kept.parent().map_or(Ok(()), fs::create_dir_all);
        let kept = folder.and_then(|()| fs::write(&self.kept, text));
        kept.map_err(|e| format!("{}: {e}", self.kept.display()))
    }

    pub fn file(&self, family: &str, interface: &str, key: &str) -> PathBuf {
        let all = self.root.join("proc/sys/net").join(family);
        all.join("conf").join(interface).join(key)
    }

    /// `is_lent`: it is DJI's, and gets back what it had.
    pub fn set(
        &mut self,
        interface: &str,
        all: &[(&str, &str, &str)],
        is_lent: bool,
    ) -> Result<(), String> {
        for (family, key, value) in all {
            let file = self.file(family, interface, key);
            if !file.exists() && *family == "ipv6" {
                // a kernel without version 6 has nothing to switch off
                continue;
            }
            let failed = |e| format!("{}: {e}", file.display());
            let now = fs::read_to_string(&file).map_err(failed)?;
            if now.trim() == *value {
                continue;
            }
            if is_lent && self.was.iter().all(|(known, _)| *known != file) {
                self.was.push((file.clone(), now.trim().into()));
                self.keep()?;
            }
            fs::write(&file, value).map_err(failed)?;
        }
        Ok(())
    }

    pub fn give_back(&mut self) {
        for (file, was) in std::mem::take(&mut self.was) {
            if let Err(e) = fs::write(&file, was) {
                eprintln!("{}: {e}", file.display());
            }
        }
        // there is none when nothing was changed
        let _ = fs::remove_file(&self.kept);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn djis_interface_gets_back_what_it_had() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let boot = |id: &str| {
            fs::create_dir_all(root.join(BOOT).parent().unwrap()).unwrap();
            fs::write(root.join(BOOT), id).unwrap();
            Settings::new(&root, &root.join("kept"))
        };
        let mut settings = boot("a\n");
        let file = |key| root.join("proc/sys/net/ipv4/conf/rndis0").join(key);
        fs::create_dir_all(file("x").parent().unwrap()).unwrap();
        assert!(settings.set("rndis0", &QUIET, true).is_err());
        fs::write(file("arp_ignore"), "0\n").unwrap();
        fs::write(file("accept_redirects"), "0\n").unwrap();
        for _ in 0..2 {
            settings.set("rndis0", &QUIET, true).unwrap();
            assert_eq!(fs::read_to_string(file("arp_ignore")).unwrap(), "1");
        }
        // it ended by force: the next one knows what was DJI's
        let mut settings = boot("a\n");
        settings.set("rndis0", &QUIET, true).unwrap();
        settings.give_back();
        assert_eq!(fs::read_to_string(file("arp_ignore")).unwrap(), "0");
        assert!(!root.join("kept").join(FILE).exists());
        // after another start of the goggles they are what the kernel has
        settings.set("rndis0", &QUIET, true).unwrap();
        fs::write(file("arp_ignore"), "2\n").unwrap();
        boot("b\n").give_back();
        assert_eq!(fs::read_to_string(file("arp_ignore")).unwrap(), "2\n");
        fs::remove_dir_all(&root).unwrap();
    }
}
