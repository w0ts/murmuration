//! What the goggles have for their Wi-Fi, in the test's folder.

use std::fs;
use std::path::Path;

use crate::bench;

pub fn goggles(dir: &Path) {
    for folder in [
        "system/bin",
        "system/xbin",
        "sys/class/net/wlan0/wireless",
        "sys/class/net/usb0",
        "proc/net",
        "proc/5",
        "proc/sys/kernel/random",
        "run/radio",
        "fake",
    ] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for program in [
        "bin/ip",
        "bin/iw",
        "bin/getprop",
        "bin/insmod",
        "bin/hostapd",
        "bin/dnsmasq",
        "bin/wpa_supplicant",
        "xbin/busybox",
    ] {
        std::os::unix::fs::symlink(bench::PACK, dir.join("system").join(program)).unwrap();
    }
    for (file, text) in [
        ("STATUS", "ssid[0]=x\nstate=ENABLED\nfreq=2437\n"),
        ("lease", "192.168.1.50 24 3600"),
    ] {
        fs::write(dir.join("fake").join(file), text).unwrap();
    }
    fs::write(dir.join("proc/sys/kernel/random/boot_id"), "abc\n").unwrap();
    fs::write(dir.join("proc/uptime"), "100.00 1.00\n").unwrap();
    fs::write(dir.join("log"), "").unwrap();
}
