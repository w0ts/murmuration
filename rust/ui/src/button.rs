//! Whether Back is down now, whoever got its press: core.display has it over a receiver's picture, a page of Home on the screen.
//! And since when: the kernel notes the time of each press, so it counts in full also when a receiver takes all cores and Home comes to
//! look a second late. The events are read from a file of our own, so nobody loses one.

#[cfg(target_os = "android")]
pub use device::Button;
#[cfg(not(target_os = "android"))]
pub use simulator::Button;

#[cfg(any(target_os = "android", test))]
use crate::pad::{EV_KEY, EV_SYN, SYN_DROPPED};

/// On the goggles and on the Motion 3 (TG_KEY_BACK_CODE, TG_MOTION_BACK_CODE)
pub const BACK: u16 = 158;

/// Back, as the kernel has it
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Press {
    /// None: nobody can tell
    pub down: Option<bool>,
    /// When it went down. None: it is not down, or nobody has seen it
    pub since: Option<i64>,
    /// The longest one that was let go since the last look: from and until
    pub ended: Option<(i64, i64)>,
}

/// One that was let go longer ago was not seen in its time, and is none any more: Home looks each second at the latest
const OLD_MS: i64 = 3000;

impl Press {
    /// Without one that is over for long
    pub fn fresh(self, now: i64) -> Self {
        Self { ended: self.ended.filter(|(_, until)| now - until <= OLD_MS), ..self }
    }
}

impl From<bool> for Press {
    fn from(down: bool) -> Self {
        Self { down: Some(down), ..Self::default() }
    }
}

fn longest(a: Option<(i64, i64)>, b: Option<(i64, i64)>) -> Option<(i64, i64)> {
    a.into_iter().chain(b).max_by_key(|(from, until)| until - from)
}

/// What the events of one device say of its Back
#[cfg(any(target_os = "android", test))]
#[derive(Debug, Default)]
struct Times {
    down: bool,
    since: Option<i64>,
    ended: Option<(i64, i64)>,
}

#[cfg(any(target_os = "android", test))]
impl Times {
    fn event(&mut self, (kind, code, value): (u16, u16, i32), at: i64) {
        match (kind, code, value) {
            (EV_KEY, BACK, 1) => (self.down, self.since) = (true, Some(at)),
            (EV_KEY, BACK, 0) => {
                self.ended = longest(self.ended, self.since.map(|from| (from, at)));
                (self.down, self.since) = (false, None);
            }
            // some were lost: it may have been let go and pressed again
            (EV_SYN, SYN_DROPPED, _) => self.since = None,
            _ => {}
        }
    }

    /// The kernel says something else than the events: somebody has them for himself. Then only this counts
    fn is(&mut self, down: bool) {
        if self.down != down {
            *self = Self { down, ..Self::default() };
        }
    }

    fn take(&mut self) -> Press {
        Press { down: Some(self.down), since: self.since, ended: self.ended.take() }
    }
}

/// `motion`: its Back, and `there`: whether the Motion 3 itself is. Its Back exists without it, too, and may stay down when the link
/// is cut, so alone it says nothing. None: nobody can tell
fn either(goggles: Press, motion: Press, there: bool) -> Press {
    let motion = if there { motion } else { Press::default() };
    let down = match (goggles.down, motion.down) {
        (Some(a), Some(b)) => Some(a || b),
        (a, b) => a.or(b),
    };
    let since = goggles.since.into_iter().chain(motion.since).min();
    Press { down, since, ended: longest(goggles.ended, motion.ended) }
}

#[cfg(target_os = "android")]
mod device {
    use std::fs::{self, File, OpenOptions};
    use std::io::{self, Read};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;

    use super::{either, Press, Times, BACK};
    use crate::contract::PATH_INPUT_DIR;
    use crate::pad::{came, event, Devices, EVENT};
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
        goggles: Option<Device>,
        motion: Option<Device>,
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

    /// Asked for its state through one file, its events come through another: asking takes the events of that file away
    struct Device {
        state: File,
        /// None: they have not our clock
        events: Option<File>,
        times: Times,
    }

    impl Device {
        fn open(name: &str) -> io::Result<Self> {
            let events = open(name)?;
            let clock = Devices::default().has_our_clock(&events).inspect_err(|why| tg::log('W', &format!("Back held, without its times: {why}")));
            Ok(Self { state: open(name)?, events: clock.is_ok().then_some(events), times: Times::default() })
        }

        fn read(&mut self) -> io::Result<()> {
            let Some(events) = &mut self.events else { return Ok(()) };
            let mut one = [0; EVENT];
            loop {
                match events.read(&mut one) {
                    Ok(EVENT) => self.times.event(event(&one), came(&one)),
                    Ok(_) => return Ok(()),
                    Err(why) if why.kind() == io::ErrorKind::WouldBlock => return Ok(()),
                    Err(why) if why.kind() == io::ErrorKind::Interrupted => {}
                    Err(why) => return Err(why),
                }
            }
        }

        fn look(&mut self) -> io::Result<Press> {
            self.read()?;
            let mut down = state(&self.state)?;
            if down != self.times.down {
                // it may have changed just now
                self.read()?;
                down = state(&self.state)?;
            }
            self.times.is(down);
            Ok(self.times.take())
        }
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
                self.goggles = Device::open(GOGGLES).inspect_err(|why| self.warned = warn(self.warned, why)).ok();
            }
            // mostly there is none
            if self.motion.is_none() {
                self.motion = named(MOTION).and_then(|event| Device::open(&event).ok());
            }
            if self.wheel.is_none() {
                self.wheel = named(WHEEL).and_then(|event| open(&event).ok());
            }
        }

        pub fn look(&mut self, now: i64) -> Press {
            self.find(now);
            let goggles = said(&mut self.goggles, Device::look);
            let motion = said(&mut self.motion, Device::look);
            let wheel = said(&mut self.wheel, |wheel| state(wheel));
            if let Err(why) = &goggles {
                self.warned = warn(self.warned, why);
            }
            either(goggles.ok().flatten().unwrap_or_default(), motion.ok().flatten().unwrap_or_default(), matches!(wheel, Ok(Some(_))))
        }
    }

    /// One that says nothing any more is opened again
    fn said<D, S>(device: &mut Option<D>, look: impl FnOnce(&mut D) -> io::Result<S>) -> io::Result<Option<S>> {
        let said = device.as_mut().map(look).transpose();
        if said.is_err() {
            *device = None;
        }
        said
    }

    fn warn(warned: bool, why: &io::Error) -> bool {
        if !warned {
            tg::log('W', &format!("Back held cannot be seen: {why}"));
        }
        true
    }
}

#[cfg(not(target_os = "android"))]
mod simulator {
    use std::path::{Path, PathBuf};

    use super::{either, Press};

    /// Down as long as the file is there (sim/run.sh, BACK_DOWN and BACK_UP). It may have the time in it, and `back_was` from and until
    pub struct Button(PathBuf);

    impl Button {
        pub fn new(root: &Path) -> Self {
            Self(root.join("back_down"))
        }

        pub fn look(&mut self, _: i64) -> Press {
            let was = self.0.with_file_name("back_was");
            let ended = std::fs::read_to_string(&was).ok().and_then(|text| {
                let _ = std::fs::remove_file(&was);
                let (from, until) = text.split_once(' ')?;
                Some((from.parse().ok()?, until.parse().ok()?))
            });
            let down = std::fs::read_to_string(&self.0).ok();
            either(Press { down: Some(down.is_some()), since: down.and_then(|at| at.parse().ok()), ended }, Press::default(), false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Press, Times, BACK, EV_KEY, EV_SYN, SYN_DROPPED};

    fn either(goggles: Option<bool>, motion: Option<bool>, there: bool) -> Option<bool> {
        let of = |down| Press { down, ..Press::default() };
        super::either(of(goggles), of(motion), there).down
    }

    #[test]
    fn a_motion_that_is_gone_holds_nothing() {
        assert_eq!(either(Some(false), Some(true), true), Some(true));
        assert_eq!(either(Some(false), Some(true), false), Some(false));
        assert_eq!(either(None, Some(true), false), None);
        assert_eq!(either(Some(true), Some(false), true), Some(true));
        assert_eq!((either(Some(true), None, false), either(None, None, true)), (Some(true), None));
        let motion = Press { down: Some(true), since: Some(5), ended: Some((1, 4)) };
        assert_eq!(super::either(false.into(), motion, true), motion);
        assert_eq!(super::either(false.into(), motion, false), false.into());
    }

    #[test]
    fn when_it_was_pressed() {
        let mut times = Times::default();
        times.event((EV_KEY, 28, 1), 50); // OK
        assert_eq!(times.take(), false.into());
        times.event((EV_KEY, BACK, 1), 100);
        times.event((EV_KEY, BACK, 2), 600); // the kernel repeats it
        times.is(true);
        assert_eq!(times.take(), Press { down: Some(true), since: Some(100), ended: None });
        // all of this between two looks
        for (value, at) in [(0, 3100), (1, 3200), (0, 3250), (1, 3300)] {
            times.event((EV_KEY, BACK, value), at);
        }
        times.is(true);
        assert_eq!(times.take(), Press { down: Some(true), since: Some(3300), ended: Some((100, 3100)) });
        assert_eq!(times.take().ended, None, "once");
    }

    #[test]
    fn one_of_long_ago_is_none() {
        let press = Press { down: Some(true), since: Some(100), ended: Some((20, 90)) };
        assert_eq!((press.fresh(3090), press.fresh(3091)), (press, Press { ended: None, ..press }));
    }

    #[test]
    fn events_that_do_not_come() {
        let mut times = Times::default();
        times.is(true);
        assert_eq!(times.take(), true.into());
        times.event((EV_KEY, BACK, 0), 900); // nobody knows since when
        assert_eq!(times.take(), false.into());
        times.event((EV_KEY, BACK, 1), 1000);
        times.event((EV_SYN, SYN_DROPPED, 0), 1100);
        assert_eq!(times.take(), true.into());
        times.event((EV_KEY, BACK, 1), 1200);
        times.is(false);
        assert_eq!(times.take(), false.into());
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
