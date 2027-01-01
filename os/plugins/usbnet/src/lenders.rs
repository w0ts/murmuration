//! Whether somebody else lends addresses on DJI's interface. Two that do confuse the computer, and DJI was there first.

use std::ffi::OsStr;
use std::fs;
use std::path::Path;

/// 67, as the kernel's list has it.
const LENDS: &str = ":0043";
/// The hotspot's dnsmasq is ours, and has its files here.
const OURS: &str = "/tinkerglass/";

/// `interface`: the one it is asked for. When nobody can tell where it lends: yes.
pub fn is_there(root: &Path, interface: &str) -> bool {
    let Ok(list) = fs::read_to_string(root.join("proc/net/udp")) else {
        return true;
    };
    let ours = sockets(&root.join("proc/self/fd"));
    let mut others = lending(&list);
    others.retain(|socket| !ours.contains(socket));
    if others.is_empty() {
        return false;
    }
    let elsewhere = elsewhere(root, interface);
    for one in fs::read_dir(root.join("proc"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let is_program = one.file_name().as_encoded_bytes()[0].is_ascii_digit();
        if !is_program
            || !sockets(&one.path().join("fd"))
                .iter()
                .any(|s| others.contains(s))
        {
            continue;
        }
        let line = fs::read(one.path().join("cmdline")).unwrap_or_default();
        let line = String::from_utf8_lossy(&line).replace('\0', " ");
        let is_apart = line.contains(OURS) || elsewhere.iter().any(|name| line.contains(name));
        if is_apart && !line.contains(interface) {
            let its = sockets(&one.path().join("fd"));
            others.retain(|socket| !its.contains(socket));
        }
    }
    !others.is_empty()
}

/// The numbers of the sockets.
fn lending(list: &str) -> Vec<String> {
    let all = list.lines().filter_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let is_one = words.get(1)?.ends_with(LENDS);
        is_one.then(|| format!("socket:[{}]", words.get(9).unwrap_or(&"")))
    });
    all.collect()
}

fn sockets(folder: &Path) -> Vec<String> {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter_map(|one| {
        fs::read_link(one.path())
            .ok()?
            .into_os_string()
            .into_string()
            .ok()
    })
    .filter(|to| to.starts_with("socket:"))
    .collect()
}

fn elsewhere(root: &Path, interface: &str) -> Vec<String> {
    let all = fs::read_dir(root.join("sys/class/net"))
        .into_iter()
        .flatten()
        .flatten();
    all.map(|one| one.file_name())
        .filter(|name| name != interface && name != OsStr::new("lo"))
        .filter_map(|name| name.into_string().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn who_was_there_first() {
        let root = std::env::temp_dir().join(format!("tg-usbnet-lenders-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for folder in [
            "proc/net",
            "proc/self/fd",
            "proc/7/fd",
            "sys/class/net/rndis0",
            "sys/class/net/wlan0",
        ] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let list = |all: &[u32]| {
            let line = |n: &u32| {
                format!("  5: 00000000:0043 00000000:0000 07 00000000:00000000 00:00000000 00000000 0 0 {n} 2 0 0\n")
            };
            let text: String = all.iter().map(line).collect();
            let other = "  6: 00000000:14E9 00000000:0000 07 00000000:00000000 00:00000000 00000000 0 0 99 2 0 0\n";
            fs::write(
                root.join("proc/net/udp"),
                format!("  sl  local_address\n{text}{other}"),
            )
            .unwrap();
        };
        let is = || is_there(&root, "rndis0");
        list(&[]);
        assert!(!is());
        list(&[11]);
        assert!(is(), "nobody knows whose it is");
        symlink("socket:[11]", root.join("proc/self/fd/3")).unwrap();
        assert!(!is(), "our own");
        list(&[11, 12]);
        symlink("socket:[12]", root.join("proc/7/fd/4")).unwrap();
        for (line, other) in [
            ("udhcpd\0/etc/udhcpd.conf\0", true),
            (
                "dnsmasq\0--interface=rndis0\0--except-interface=wlan0\0",
                true,
            ),
            ("dnsmasq\0--interface=wlan0\0", false),
            (
                "dnsmasq\0-C\0/data/tinkerglass/run/network/dnsmasq.conf\0",
                false,
            ),
        ] {
            fs::write(root.join("proc/7/cmdline"), line).unwrap();
            assert_eq!(is(), other, "{line}");
        }
        fs::remove_file(root.join("proc/net/udp")).unwrap();
        assert!(is(), "no list to read");
        fs::remove_dir_all(&root).unwrap();
    }
}
