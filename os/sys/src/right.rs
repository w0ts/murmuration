//! How much right to the processor one thread of ours has. The kernel is asked afterwards: what it says counts.

use std::io;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Right {
    /// As the goggles' other programs. Behind every thread of a receiver that makes its picture: those have real-time priority.
    Usual,
    /// The least of the usual class (nice 19).
    Low,
    /// Only what nobody else wants: the idle class, also for the storage.
    Idle,
}

/// Every thread of this process. DJI's libraries make their own.
pub fn threads() -> io::Result<Vec<i32>> {
    let mut all = vec![];
    for one in std::fs::read_dir("/proc/self/task")? {
        all.extend(
            one?.file_name()
                .to_str()
                .and_then(|n| n.parse::<i32>().ok()),
        );
    }
    Ok(all)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
mod kernel {
    use super::{io, Right};

    const NICE: i32 = 19;
    /// Android's names have it as SCHED_NORMAL only.
    const SCHED_OTHER: i32 = 0;
    /// The idle class for the storage, of a single thread.
    const STORAGE_IDLE: i32 = 3 << 13;
    const ONE_THREAD: i32 = 1;

    /// This thread's number.
    pub fn own() -> i32 {
        // SAFETY: it only answers.
        unsafe { libc::gettid() }
    }

    /// The core that this thread runs on.
    pub fn core() -> Option<usize> {
        // SAFETY: it only answers.
        usize::try_from(unsafe { libc::sched_getcpu() }).ok()
    }

    /// This thread runs on that core only. `None`: on all again.
    pub fn keep_to(core: Option<usize>) -> io::Result<()> {
        const MOST: usize = std::mem::size_of::<libc::cpu_set_t>() * 8;
        if core.is_some_and(|c| c >= MOST) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        // SAFETY: all zero is an empty set.
        let mut cores: libc::cpu_set_t = unsafe { std::mem::zeroed() };
        for one in core.map_or(0..MOST, |c| c..c + 1) {
            // SAFETY: smaller than the set.
            unsafe { libc::CPU_SET(one, &mut cores) };
        }
        // SAFETY: a set that lives through the call, and its size. 0: this thread.
        done(unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&cores), &cores) })
    }

    pub fn set(thread: i32, right: Right) -> io::Result<()> {
        if has(thread, right)? {
            return Ok(());
        }
        let (class, nice) = wanted(right);
        // SAFETY: all zero is a valid one, with priority 0 as these classes want it.
        let none: libc::sched_param = unsafe { std::mem::zeroed() };
        // SAFETY: numbers, and a structure that lives through the call.
        done(unsafe { libc::sched_setscheduler(thread, class, &none) })?;
        // SAFETY: numbers only.
        done(unsafe { libc::setpriority(libc::PRIO_PROCESS as _, thread as libc::id_t, nice) })?;
        if right == Right::Idle {
            // SAFETY: numbers only.
            unsafe { libc::syscall(libc::SYS_ioprio_set, ONE_THREAD, thread, STORAGE_IDLE) };
        }
        let is_so = has(thread, right)?;
        is_so
            .then_some(())
            .ok_or(io::Error::other("priority not taken"))
    }

    fn wanted(right: Right) -> (i32, i32) {
        match right {
            Right::Usual => (SCHED_OTHER, 0),
            Right::Low => (SCHED_OTHER, NICE),
            Right::Idle => (libc::SCHED_IDLE, NICE),
        }
    }

    fn has(thread: i32, right: Right) -> io::Result<bool> {
        // SAFETY: numbers only.
        let class = unsafe { libc::sched_getscheduler(thread) };
        done(class)?;
        // SAFETY: numbers only. The kernel's own call: 20 less the nice value, never below 1.
        let nice = unsafe { libc::syscall(libc::SYS_getpriority, libc::PRIO_PROCESS, thread) };
        if nice < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((class & 0xff, 20 - nice as i32) == wanted(right))
    }

    fn done(answer: i32) -> io::Result<()> {
        if answer < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

/// On another computer there is nothing to protect.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
mod kernel {
    use super::{io, Right};

    pub fn own() -> i32 {
        0
    }
    pub fn core() -> Option<usize> {
        None
    }
    pub fn keep_to(_: Option<usize>) -> io::Result<()> {
        Ok(())
    }
    pub fn set(_: i32, _: Right) -> io::Result<()> {
        Ok(())
    }
}

pub use kernel::{core, keep_to, own, set};

/// Every thread but `ours` gets `right`; one that ends meanwhile does not count.
pub fn set_others(ours: &[i32], right: Right) -> io::Result<()> {
    if cfg!(not(any(target_os = "linux", target_os = "android"))) {
        return Ok(());
    }
    for thread in threads()?.into_iter().filter(|t| !ours.contains(t)) {
        match set(thread, right) {
            Err(e) if e.raw_os_error() != Some(libc::ESRCH) => return Err(e),
            _ => {}
        }
    }
    Ok(())
}
