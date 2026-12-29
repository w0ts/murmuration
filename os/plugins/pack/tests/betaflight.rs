//! Betaflight setup in a real core. Its own tests have a made-up flight controller; here is what the core sees of it.

mod bench;

use std::fs;
use std::path::Path;
use std::process::Command;

use bench::Bench;
use tg_core::Phase;
use tg_plugin::Tone;

fn usb(dir: &Path, port: &str, maker: &str, product: &str) {
    let device = dir.join("sys/bus/usb/devices").join(port);
    fs::create_dir_all(&device).unwrap();
    fs::write(device.join("idVendor"), maker).unwrap();
    fs::write(device.join("idProduct"), product).unwrap();
}

fn note(b: &Bench) -> String {
    let all: Vec<_> = b.core.view().filter(|p| p.id == "betaflight").collect();
    all[0].page.note.clone()
}

#[test]
fn it_says_what_is_missing_and_ends() {
    let mut b = Bench::new("betaflight", &["betaflight"], |dir| {
        // DJI's radio is no flight controller
        usb(dir, "2-1", "2ca3", "1020");
    });
    assert_eq!(b.phase("betaflight"), Phase::Off);
    b.on("betaflight");
    b.until("alone", |b| b.status("betaflight").text == "Not connected");
    assert!(note(&b).starts_with("Connect flight controller"));

    usb(&b.dir, "3-1", "0483", "5740");
    b.until("no driver", |b| {
        note(b).contains("serial chip not supported")
    });
    assert_eq!(b.status("betaflight").tone, Tone::Warning);

    usb(&b.dir, "3-1", "0483", "df11");
    b.until("update mode", |b| note(b).contains("Update mode (DFU)"));
    b.off("betaflight");

    b.on("betaflight");
    end(&only_child());
    b.fails("betaflight", "Crashed");
}

/// The plugin: this test starts nothing else.
fn only_child() -> String {
    let me = std::process::id().to_string();
    let found = Command::new("pgrep")
        .args(["-P", &me, "test-pack"])
        .output();
    let children = String::from_utf8(found.unwrap().stdout).unwrap();
    assert_eq!(children.lines().count(), 1, "{children}");
    children.trim().into()
}

fn end(pid: &str) {
    let ended = Command::new("kill").args(["-9", pid]).status().unwrap();
    assert!(ended.success());
}
