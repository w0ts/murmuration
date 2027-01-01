//! The joystick over a receiver's picture, where Home has no window that gets its buttons.

use crate::Key;

#[cfg(target_os = "android")]
pub use device::Arrows;
#[cfg(not(target_os = "android"))]
pub use simulator::Arrows;

/// As the kernel numbers them on the goggles (TG_KEY_*_CODE in tinkerglass's contract)
pub const UP: u16 = 108;
pub const DOWN: u16 = 103;
pub const RIGHT: u16 = 105;

#[cfg(target_os = "android")]
mod device {
    use std::fs::{File, OpenOptions};
    use std::io;
    use std::mem::{size_of, MaybeUninit};
    use std::os::fd::{AsRawFd, RawFd};
    use std::os::unix::fs::OpenOptionsExt;
    use std::thread::sleep;
    use std::time::Duration;

    use super::{Key, DOWN, RIGHT, UP};
    use crate::contract::PATH_INPUT_DIR;
    use crate::tg;

    const NAME: &[u8] = b"omc_keys";
    /// Where it was on every goggles so far
    const USUAL: &str = "event3";
    const DEVICES: usize = 16;
    /// A device that cannot be opened is tried again then
    const AGAIN_MS: i64 = 2000;
    const EV_KEY: u16 = 1;

    #[derive(Default)]
    pub struct Arrows {
        /// Stays open: closing one takes the kernel 0.2 s
        device: Option<File>,
        forgets: bool,
        next: i64,
    }

    fn open(name: &str) -> io::Result<File> {
        OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(format!("{PATH_INPUT_DIR}/{name}"))
    }

    fn is_joystick(device: &File) -> bool {
        let mut name = [0u8; 64];
        // EVIOCGNAME, one less than there is room for: the name has its NUL
        let ask = (2u32 << 30) | ((name.len() as u32 - 1) << 16) | (0x45 << 8) | 6;
        // SAFETY: an open file, and `name` with a size that the request itself has in it
        let n = unsafe { libc::ioctl(device.as_raw_fd(), ask as _, name.as_mut_ptr()) };
        n > 0 && name.split(|b| *b == 0).next() == Some(NAME)
    }

    impl Arrows {
        pub fn new() -> Self {
            Self::default()
        }

        /// By its name: a restart of DJI's UI gives it another number
        fn find(&mut self, now: i64) {
            if self.device.is_some() || now < self.next {
                return;
            }
            self.next = now + AGAIN_MS;
            let named = (0..DEVICES).filter_map(|i| open(&format!("event{i}")).ok()).find(is_joystick);
            self.device = named.map_or_else(|| open(USUAL), Ok).inspect_err(|why| tg::log('W', &format!("no arrows over the picture: {why}"))).ok();
        }

        /// What was pressed until now does not count
        pub fn forget(&mut self) {
            self.forgets = true;
        }

        fn next_key(&mut self, ours: &dyn Fn(u16) -> bool) -> Option<Key> {
            let device = self.device.as_ref()?;
            loop {
                let mut event = MaybeUninit::<libc::input_event>::uninit();
                // SAFETY: an open file, and room for one event
                let n = unsafe { libc::read(device.as_raw_fd(), event.as_mut_ptr().cast(), size_of::<libc::input_event>()) };
                if usize::try_from(n) != Ok(size_of::<libc::input_event>()) {
                    let why = io::Error::last_os_error();
                    if n < 0 && !matches!(why.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted) {
                        self.device = None; // DJI's UI was started again, and the joystick with it
                    }
                    self.forgets = false;
                    return None;
                }
                // SAFETY: the kernel has filled it in
                let event = unsafe { event.assume_init() };
                let key = [(UP, Key::Up), (DOWN, Key::Down), (RIGHT, Key::Right)].into_iter().find(|(code, _)| *code == event.code);
                if let Some((code, key)) = key.filter(|_| event.type_ == EV_KEY && event.value == 1 && !self.forgets) {
                    if ours(code) {
                        return Some(key);
                    }
                }
            }
        }

        /// The next press, waited for as long as `ms`, or until there is something to read from `bell`. `ours`: whether this one is for
        /// Home now
        pub fn wait(&mut self, ms: i32, now: i64, ours: &dyn Fn(u16) -> bool, bell: Option<RawFd>) -> Option<Key> {
            self.find(now);
            if self.forgets {
                self.next_key(ours);
            }
            let Some(device) = &self.device else {
                sleep(Duration::from_millis(u64::try_from(ms).unwrap_or(0)));
                return None;
            };
            // one that is less than 0 is not looked at
            let mut all = [device.as_raw_fd(), bell.unwrap_or(-1)].map(|fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 });
            // SAFETY: two living pollfds
            if unsafe { libc::poll(all.as_mut_ptr(), 2, ms) } <= 0 || all[0].revents == 0 {
                return None;
            }
            if all[0].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                self.device = None;
                return None;
            }
            self.next_key(ours)
        }
    }
}

#[cfg(not(target_os = "android"))]
mod simulator {
    use std::os::fd::RawFd;
    use std::path::PathBuf;
    use std::thread::sleep;
    use std::time::Duration;

    use super::Key;

    /// The name of a key in <root>/press (sim/run.sh, PUSH_UP)
    #[derive(Default)]
    pub struct Arrows;

    fn pressed() -> Option<Key> {
        let file = PathBuf::from(std::env::var_os("HOME_ROOT").unwrap_or_default()).join("press");
        let name = std::fs::read_to_string(&file).ok()?;
        std::fs::remove_file(file).ok()?;
        match name.trim() {
            "UP" => Some(Key::Up),
            "DOWN" => Some(Key::Down),
            "RIGHT" => Some(Key::Right),
            _ => None,
        }
    }

    impl Arrows {
        pub fn new() -> Self {
            Self
        }

        pub fn forget(&mut self) {
            pressed();
        }

        pub fn wait(&mut self, ms: i32, _: i64, _: &dyn Fn(u16) -> bool, _: Option<RawFd>) -> Option<Key> {
            pressed().or_else(|| {
                sleep(Duration::from_millis(u64::try_from(ms).unwrap_or(0)));
                None
            })
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn as_tinkerglass_has_them() {
        let header = concat!(env!("TG_SRC"), "/device/sdk/tg_contract.h");
        let header = std::fs::read_to_string(header).unwrap();
        for (name, code) in [("UP", super::UP), ("DOWN", super::DOWN), ("RIGHT", super::RIGHT)] {
            assert!(header.lines().any(|l| l == format!("#define TG_KEY_{name}_CODE {code}")), "{name}");
        }
    }
}
