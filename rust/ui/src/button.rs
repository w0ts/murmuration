//! Whether Back is down now, whoever got its press: core.display has it over a receiver's picture, a page of Home on the screen.
//! Only the state is read, never an event, so nobody loses one.

#[cfg(any(target_os = "android", target_os = "linux"))]
pub use device::Button;
#[cfg(not(any(target_os = "android", target_os = "linux")))]
pub use simulator::Button;

/// On the goggles and on the Motion 3 (TG_KEY_BACK_CODE, TG_MOTION_BACK_CODE)
pub const BACK: u16 = 158;

/// `motion`: its Back, and `there`: whether the Motion 3 itself is. Its Back exists without it, too, and may stay down when the link
/// is cut, so alone it says nothing. None: nobody can tell
fn either(goggles: Option<bool>, motion: Option<bool>, there: bool) -> Option<bool> {
    match (goggles, motion.filter(|_| there)) {
        (Some(a), Some(b)) => Some(a || b),
        (a, b) => a.or(b),
    }
}

#[cfg(any(target_os = "android", target_os = "linux"))]
mod device {
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{either, BACK};
    use crate::contract::PATH_INPUT_DIR;
    use crate::tg;

    /// TG_KEY_BACK_DEV
    const GOGGLES: &str = "event0";
    /// TG_MOTION_BACK_DEV: a name, its number changes
    const MOTION: &str = "ext_key";
    /// TG_MOTION_WHEEL_DEV: there only as long as the Motion 3 is, as in the toolkit's motion_scan()
    const WHEEL: &str = "wheel_keys";
    const DEVICES: usize = 32;
    const AGAIN_MS: i64 = 2000;
    /// All keys the kernel knows, a bit each
    const KEYS: usize = 0x300 / 8;

    /// They stay open: closing one takes the kernel 0.2 s
    #[derive(Default)]
    pub struct Button {
        goggles: Option<File>,
        motion: Option<File>,
        wheel: Option<File>,
        next: i64,
        warned: bool,
    }

    fn open(name: &str) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(format!("{PATH_INPUT_DIR}/{name}"))
    }

    fn named(name: &str) -> Option<String> {
        let is = |i: &usize| fs::read_to_string(format!("/sys/class/input/event{i}/device/name")).is_ok_and(|n| n.trim_end() == name);
        (0..DEVICES).find(is).map(|i| format!("event{i}"))
    }

    fn state(device: &File) -> io::Result<bool> {
        let mut keys = [0u8; KEYS];
        // EVIOCGKEY
        let ask = (2u32 << 30) | ((KEYS as u32) << 16) | (0x45 << 8) | 0x18;
        // SAFETY: an open file, and `keys` with the size that the request itself has in it
        if unsafe { libc::ioctl(device.as_raw_fd(), ask as _, keys.as_mut_ptr()) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(keys[usize::from(BACK / 8)] >> (BACK % 8) & 1 == 1)
    }

    impl Button {
        pub fn new(_: &Path) -> Self {
            Self::default()
        }

        fn find(&mut self, now: i64) {
            if now < self.next || (self.goggles.is_some() && self.motion.is_some() && self.wheel.is_some()) {
                return;
            }
            self.next = now + AGAIN_MS;
            if self.goggles.is_none() {
                self.goggles = open(GOGGLES).inspect_err(|why| self.warned = warn(self.warned, why)).ok();
            }
            for (device, name) in [(&mut self.motion, MOTION), (&mut self.wheel, WHEEL)] {
                if device.is_none() {
                    *device = named(name).and_then(|event| open(&event).ok()); // mostly there is none
                }
            }
        }

        /// None: nobody can tell
        pub fn is_down(&mut self, now: i64) -> Option<bool> {
            self.find(now);
            let [goggles, motion, wheel] = [&mut self.goggles, &mut self.motion, &mut self.wheel].map(|device| match device.as_ref().map(state) {
                Some(Err(why)) => {
                    *device = None;
                    Err(why)
                }
                is => Ok(is.and_then(Result::ok)),
            });
            if let Err(why) = &goggles {
                self.warned = warn(self.warned, why);
            }
            either(goggles.ok().flatten(), motion.ok().flatten(), matches!(wheel, Ok(Some(_))))
        }
    }

    fn warn(warned: bool, why: &io::Error) -> bool {
        if !warned {
            tg::log('W', &format!("Back held cannot be seen: {why}"));
        }
        true
    }
}

#[cfg(not(any(target_os = "android", target_os = "linux")))]
mod simulator {
    use std::path::{Path, PathBuf};

    use super::either;

    /// Down as long as the file is there (sim/run.sh, BACK_DOWN and BACK_UP)
    pub struct Button(PathBuf);

    impl Button {
        pub fn new(root: &Path) -> Self {
            Self(root.join("back_down"))
        }

        pub fn is_down(&mut self, _: i64) -> Option<bool> {
            either(Some(self.0.exists()), None, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::either;

    #[test]
    fn a_motion_that_is_gone_holds_nothing() {
        assert_eq!(either(Some(false), Some(true), true), Some(true));
        assert_eq!(either(Some(false), Some(true), false), Some(false));
        assert_eq!(either(None, Some(true), false), None);
        assert_eq!(either(Some(true), Some(false), true), Some(true));
        assert_eq!((either(Some(true), None, false), either(None, None, true)), (Some(true), None));
    }

    #[test]
    fn as_tinkerglass_has_it() {
        let header = concat!(env!("TG_SRC"), "/device/sdk/tg_contract.h");
        let header = std::fs::read_to_string(header).unwrap();
        for name in ["TG_KEY_BACK_CODE", "TG_MOTION_BACK_CODE"] {
            assert!(header.contains(&format!("#define {name} {}\n", super::BACK)), "{name}");
        }
    }
}
