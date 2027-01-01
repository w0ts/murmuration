//! Whether a button is pressed: the goggles' own, or one of the Motion 3. Who presses wants to see the menu at once. Every program that has
//! a button's device open hears all of it, so nobody loses one. Which button it was is not looked at.

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Back and OK, the joystick, and the two of the Motion 3 (`rust/ui/src/pad.rs`).
const NAMES: [&str; 4] = ["gpio_keys", "omc_keys", "ext_key", "wheel_keys"];
const DEVICES: usize = 32;
/// `struct input_event` of a program with 64 bits: the time, the kind, the code and the value.
const EVENT: usize = 24;
const KIND: usize = 16;
const EV_KEY: u16 = 1;
/// A Motion 3 may be switched on later, and DJI's program makes its devices anew when it starts again.
const AGAIN: Duration = Duration::from_secs(10);

pub struct Keys {
    root: PathBuf,
    /// With their numbers.
    devices: Vec<(usize, File)>,
    looked: Instant,
}

impl Keys {
    /// Those that are there now. A device that is missing or cannot be read only means that its presses are not known.
    pub fn open(root: &Path) -> Self {
        let mut this = Keys {
            root: root.into(),
            devices: vec![],
            looked: Instant::now(),
        };
        this.find();
        this
    }

    /// For those that have come since, now and then.
    pub fn look_again(&mut self, now: Instant) {
        if now.saturating_duration_since(self.looked) >= AGAIN {
            self.looked = now;
            self.find();
        }
    }

    /// What is open already stays so: closing one takes time.
    fn find(&mut self) {
        let is_new = |i: &usize| self.devices.iter().all(|(has, _)| has != i);
        let is_ours = |i: &usize| {
            let name = self
                .root
                .join(format!("sys/class/input/event{i}/device/name"));
            fs::read_to_string(name).is_ok_and(|name| NAMES.contains(&name.trim_end()))
        };
        let open = |i: usize| {
            let device = OpenOptions::new()
                .read(true)
                .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
                .open(self.root.join(format!("dev/input/event{i}")));
            Some((i, device.ok()?))
        };
        let all = (0..DEVICES).filter(is_new).filter(is_ours);
        let new: Vec<_> = all.filter_map(open).collect();
        self.devices.extend(new);
    }

    /// Since it was asked before.
    pub fn is_pressed(&mut self) -> bool {
        let mut is_any = false;
        self.devices.retain_mut(|(_, device)| {
            let mut bytes = [0; EVENT * 32];
            loop {
                match device.read(&mut bytes) {
                    // a made-up one has an end
                    Ok(0) => return true,
                    Ok(n) => is_any |= bytes[..n].as_chunks().0.iter().any(is_key),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    // it is gone, as the Motion 3 when it is switched off
                    Err(_) => return false,
                }
            }
        });
        is_any
    }
}

impl Drop for Keys {
    /// Closing one takes the kernel 0.2 s: nobody waits for that.
    fn drop(&mut self) {
        let files = std::mem::take(&mut self.devices);
        if !files.is_empty() {
            std::thread::spawn(move || drop(files));
        }
    }
}

fn is_key(event: &[u8; EVENT]) -> bool {
    u16::from_ne_bytes([event[KIND], event[KIND + 1]]) == EV_KEY
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::io::Write;

    #[test]
    fn a_press_is_heard_once_and_other_devices_do_not_count() {
        let root = Folder::new("keys");
        for (i, name) in ["gpio_keys\n", "motion\n", "omc_keys\n"].iter().enumerate() {
            root.write(
                &format!("sys/class/input/event{i}/device/name"),
                name.as_bytes(),
            );
            root.write(&format!("dev/input/event{i}"), b"");
        }
        let press = |i: usize, kind: u16| {
            let mut event = [0; EVENT];
            event[KIND..KIND + 2].copy_from_slice(&kind.to_ne_bytes());
            let file = root.path(&format!("dev/input/event{i}"));
            let mut file = OpenOptions::new().append(true).open(file).unwrap();
            file.write_all(&event).unwrap();
        };
        let mut keys = Keys::open(&root.path(""));
        assert!(!keys.is_pressed());
        for i in [0, 2] {
            press(i, EV_KEY);
            assert!(keys.is_pressed(), "{i}");
            assert!(!keys.is_pressed(), "{i}");
        }
        // what only says that the others are complete, and the head's movements
        press(0, 0);
        press(1, EV_KEY);
        assert!(!keys.is_pressed());
        assert!(!Keys::open(&root.path("nowhere")).is_pressed());
    }

    /// The Motion 3 is switched on while somebody watches, and off and on again.
    #[test]
    fn a_device_that_comes_later_is_heard() {
        let root = Folder::new("later");
        let name = "sys/class/input/event5/device/name";
        let mut keys = Keys::open(&root.path(""));
        root.write(name, b"ext_key\n");
        let mut event = [0; EVENT];
        event[KIND..KIND + 2].copy_from_slice(&EV_KEY.to_ne_bytes());
        root.write("dev/input/event5", &event);
        assert!(!keys.is_pressed());
        let at = Instant::now();
        keys.look_again(at + AGAIN / 2);
        assert!(!keys.is_pressed(), "not looked yet");
        keys.look_again(at + AGAIN * 2);
        assert!(keys.is_pressed());
        // it is there already, and not opened twice
        keys.look_again(at + AGAIN * 4);
        assert!(!keys.is_pressed() && keys.devices.len() == 1);
    }
}
