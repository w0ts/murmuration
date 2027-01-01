//! tinkerglass's files and reports (device/runtime/common/tgc.h). Only what Home uses.

use std::ffi::{c_char, c_int, CStr, CString};
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

extern "C" {
    fn tgc_path(out: *mut c_char, n: usize, abs: *const c_char) -> *mut c_char;
    fn tgc_dji_report(key: *const c_char, out: *mut c_char, n: usize) -> c_int;
    fn tgc_battery(soc: *mut c_int, charging: *mut c_int, temp_c10: *mut c_int) -> c_int;
    fn tgc_session_running() -> c_int;
    fn tgc_installed(out: *mut c_char, n: usize, rel: *const c_char) -> *mut c_char;
    fn tgc_modules_list(out: *mut c_char, n: usize, file: *const c_char) -> c_int;
    fn tgc_cfg_get_many(part: *const c_char, count: c_int, keys: *const *const c_char, out: *const *mut c_char, n: usize) -> c_int;
    fn tgc_cfg_set(
        part: *const c_char,
        count: c_int,
        keys: *const *const c_char,
        values: *const *const c_char,
        reload: *mut c_int,
        bad: *mut c_char,
        bad_n: usize,
    ) -> c_int;
    fn tgc_log(level: c_char, part: *const c_char, format: *const c_char, ...);
    fn tgc_power_request(off: c_int) -> c_int;
    fn tgc_spare_give(path: *const c_char, len: usize, was: *mut libc::off_t) -> c_int;
    fn tgc_spare_back(fd: c_int, was: libc::off_t);
    fn tgc_cfg_get(part: *const c_char, key: *const c_char, out: *mut c_char, n: usize) -> c_int;
}

/// TGC_PATH_MAX
const PATH: usize = 512;

/// TGC_CFG_VALUE
const VALUE: usize = 96;

/// What a C function wrote into `bytes`, up to its NUL
fn written(bytes: &[u8]) -> &[u8] {
    CStr::from_bytes_until_nul(bytes).map_or(&[], CStr::to_bytes)
}

/// Where a file of the goggles is: there it is itself, on a computer it is below the simulator's folder.
pub fn path(on_goggles: &str) -> PathBuf {
    let name = CString::new(on_goggles).unwrap_or_default();
    let mut out = [0u8; PATH];
    // SAFETY: a C string, and `out` with its size; the function keeps neither
    unsafe { tgc_path(out.as_mut_ptr().cast(), out.len(), name.as_ptr()) };
    Path::new(std::ffi::OsStr::from_bytes(written(&out))).to_owned()
}

/// An installed file: in the folder of its module on /data while that runs, else in the version. The menu and the settings: those of all.
pub fn installed(name: &str) -> PathBuf {
    let file = CString::new(name).unwrap_or_default();
    let mut out = [0u8; PATH];
    // SAFETY: a C string, and `out` with its size; neither function keeps them
    if unsafe { tgc_modules_list(out.as_mut_ptr().cast(), out.len(), file.as_ptr()) } == 1 {
        return Path::new(std::ffi::OsStr::from_bytes(written(&out))).to_owned();
    }
    // SAFETY: as above
    unsafe { tgc_installed(out.as_mut_ptr().cast(), out.len(), file.as_ptr()) };
    path(&String::from_utf8_lossy(written(&out)))
}

/// A module on /data that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    pub name: String,
    pub version: String,
    pub folder: PathBuf,
}

/// Those that run, as tgd wrote before it started anything (tgd/modules.h). None: the base alone, or a version with its parts inside.
pub fn modules() -> Vec<Module> {
    let report = path(&format!("{}/modules", crate::contract::PATH_RUN));
    let folders = path(&format!("{}/modules", crate::contract::PATH_DATA_ROOT));
    std::fs::read_to_string(report).unwrap_or_default().lines().filter_map(|line| Module::of(line, &folders)).collect()
}

impl Module {
    /// `module <name> v<version>-<id> runs`; another end: why it does not
    fn of(line: &str, folders: &Path) -> Option<Self> {
        let words: Vec<_> = line.split_ascii_whitespace().collect();
        let ["module", name, folder, "runs"] = words[..] else { return None };
        let fine = |c: char| c.is_ascii_alphanumeric() || "._-+".contains(c);
        if [name, folder].iter().any(|w| w.starts_with('.') || !w.chars().all(fine)) {
            return None;
        }
        let version = folder.strip_prefix('v')?.rsplit_once('-')?.0;
        Some(Self { name: name.to_owned(), version: version.to_owned(), folder: folders.join(name).join(folder) })
    }
}

/// A file whose place another program chose: a pipe or a device there must not hold us up.
pub fn open(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path)?;
    if file.metadata()?.is_file() {
        Ok(file)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

/// The last whole line of DJI's log with `key` in it, from there on.
pub fn dji_report(key: &CStr) -> Option<String> {
    let mut out = [0u8; 256];
    // SAFETY: a C string, and `out` with its size; the function keeps neither
    let found = unsafe { tgc_dji_report(key.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    (found != 0).then(|| String::from_utf8_lossy(written(&out)).into_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub percent: i32,
    pub charging: bool,
    /// Tenths of a degree
    pub heat: Option<i32>,
}

/// The goggles' own battery, as DJI last logged it.
pub fn battery() -> Option<Battery> {
    let (mut percent, mut charging, mut heat) = (0, 0, 0);
    // SAFETY: three living numbers; the function does not keep them
    let found = unsafe { tgc_battery(&mut percent, &mut charging, &mut heat) };
    (found != 0).then_some(Battery { percent, charging: charging != 0, heat: (found == 2).then_some(heat) })
}

/// Bytes of a storage
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Room {
    pub left: f64,
    pub used: f64,
    pub all: f64,
}

pub fn room(path: &Path) -> Option<Room> {
    let path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut v = MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: a C string and room for the answer; the function keeps neither
    if unsafe { libc::statvfs(path.as_ptr(), v.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: filled in, as its answer says
    let v = unsafe { v.assume_init() };
    let block = if v.f_frsize == 0 { v.f_bsize } else { v.f_frsize } as f64;
    let (all, free, left) = (v.f_blocks as f64, v.f_bfree as f64, v.f_bavail as f64);
    (all > 0.0).then_some(Room { left: left * block, used: (all - free) * block, all: all * block })
}

/// `write` makes the file `path` of about `bytes`, whole or not at all. When the storage is full it runs once more, with room that
/// the core keeps back for this
pub fn save<T>(path: &Path, bytes: usize, mut write: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let full = match write() {
        Err(e) if matches!(e.kind(), io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => e,
        done => return done,
    };
    let name = CString::new(path.as_os_str().as_bytes())?;
    let mut was = 0;
    // SAFETY: a C string and a living number; the function keeps neither
    let given = unsafe { tgc_spare_give(name.as_ptr(), bytes, &mut was) };
    if given < 0 {
        return Err(full);
    }
    let done = write();
    // SAFETY: what give answered, once
    unsafe { tgc_spare_back(given, was) };
    done
}

/// tinkerglass itself runs: what it started is ours to look at
pub fn session_runs() -> bool {
    // SAFETY: it takes nothing
    unsafe { tgc_session_running() != 0 }
}

/// What is kept for a part's setting; `None`: nothing
pub fn setting(part: &str, key: &str) -> Option<String> {
    let (part, key) = (CString::new(part).ok()?, CString::new(key).ok()?);
    let mut out = [0u8; VALUE];
    // SAFETY: two C strings, and `out` with its size; the function keeps none of them
    let n = unsafe { tgc_cfg_get(part.as_ptr(), key.as_ptr(), out.as_mut_ptr().cast(), out.len()) };
    (n > 0).then(|| String::from_utf8_lossy(written(&out)).into_owned())
}

/// Into the log that all parts share. `level`: I, W or E
pub fn log(level: char, text: &str) {
    let text = CString::new(text).unwrap_or_default();
    // SAFETY: C strings, and one text for the one %s; the function keeps none of them
    unsafe { tgc_log(level as c_char, c"home".as_ptr(), c"%s".as_ptr(), text.as_ptr()) }
}

/// Restarts the goggles, or switches them off. Whether that is on its way
pub fn power(off: bool) -> bool {
    // SAFETY: a number
    unsafe { tgc_power_request(off.into()) == 0 }
}

/// Whether the file's lock is ours now, until it is closed
pub fn lock(file: &File) -> bool {
    // SAFETY: an open file
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) == 0 }
}

/// How this thread stands behind others: -20 first, 0 as usual. What it starts meanwhile, a thread or a program, begins with 0
pub fn nice(is: i32) -> std::io::Result<()> {
    // on the Mac, as whoever started it, nobody may
    if cfg!(target_os = "android") {
        #[cfg(target_os = "android")]
        if is < 0 {
            // SAFETY: only numbers, all zero is one of its values
            let none: libc::sched_param = unsafe { std::mem::zeroed() };
            // SAFETY: `none` is there until it returns
            if unsafe { libc::sched_setscheduler(0, libc::SCHED_NORMAL | libc::SCHED_RESET_ON_FORK, &none) } != 0 {
                return Err(std::io::Error::last_os_error());
            }
        }
        // SAFETY: only numbers
        if unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, is) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
    }
    Ok(())
}

/// Since the goggles were started, ms. The receivers' files have times of this clock
pub fn now() -> i64 {
    now_us() / 1000
}

/// The same clock, in microseconds
pub fn now_us() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: room for the answer; this clock is always there
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec * 1_000_000 + t.tv_nsec / 1000
}

#[cfg(any(target_os = "linux", target_os = "android"))]
const SINCE_ON: libc::clockid_t = libc::CLOCK_BOOTTIME;
/// A computer's simulator, which writes with the same
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SINCE_ON: libc::clockid_t = libc::CLOCK_MONOTONIC;

/// The same, also while they sleep, ms. The time in run/radio/dji is of this clock (sdk/tg_dji.h)
pub fn since_power_on() -> i64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: as above
    unsafe { libc::clock_gettime(SINCE_ON, &mut t) };
    t.tv_sec * 1000 + t.tv_nsec / 1_000_000
}

pub fn ticks_a_second() -> i64 {
    // SAFETY: it takes a number and gives one
    unsafe { libc::sysconf(libc::_SC_CLK_TCK) }
}

/// tgc_cfg_get_many takes no more at once
const SETTINGS_AT_ONCE: usize = 32;

/// What is kept for these, or their defaults. `None`: tinkerglass does not know one of them
pub fn settings(part: &str, keys: &[&str]) -> Option<Vec<String>> {
    let part = CString::new(part).ok()?;
    let mut all = Vec::with_capacity(keys.len());
    for keys in keys.chunks(SETTINGS_AT_ONCE) {
        let keys: Vec<CString> = keys.iter().map(|k| CString::new(*k)).collect::<Result<_, _>>().ok()?;
        let names: Vec<*const c_char> = keys.iter().map(|k| k.as_ptr()).collect();
        let mut out = vec![[0u8; VALUE]; keys.len()];
        let rooms: Vec<*mut c_char> = out.iter_mut().map(|o| o.as_mut_ptr().cast()).collect();
        // SAFETY: as many C strings and rooms of this size as it is told; the function keeps none of them
        if unsafe { tgc_cfg_get_many(part.as_ptr(), names.len() as c_int, names.as_ptr(), rooms.as_ptr(), VALUE) } < 0 {
            return None;
        }
        all.extend(out.iter().map(|o| String::from_utf8_lossy(written(o)).into_owned()));
    }
    Some(all)
}

/// Keeps it, as far as the setting can be that
pub fn set(part: &str, key: &str, value: &str) -> io::Result<()> {
    let [part, key, value] = [CString::new(part)?, CString::new(key)?, CString::new(value)?];
    let none = std::ptr::null_mut();
    // SAFETY: one key and one value, C strings; it writes no answer where it is given no room, and keeps nothing
    let n = unsafe { tgc_cfg_set(part.as_ptr(), 1, &key.as_ptr(), &value.as_ptr(), none, std::ptr::null_mut(), 0) };
    if n < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// The process that says this of itself still runs. `start`: when it began, in the kernel's ticks, so that another one with its
/// number does not count; 0: not said
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn lives(pid: i32, start: u64) -> bool {
    let stat = || std::fs::read(format!("/proc/{pid}/stat")).ok();
    pid > 1 && stat().is_some_and(|text| is_it(&String::from_utf8_lossy(&text), start))
}

/// The simulator on a Mac has no /proc
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn lives(pid: i32, _: u64) -> bool {
    // SAFETY: signal 0 is sent to nobody
    pid > 1 && unsafe { libc::kill(pid, 0) } == 0
}

/// `stat`: /proc/<pid>/stat
#[cfg(any(target_os = "linux", target_os = "android", test))]
fn is_it(stat: &str, start: u64) -> bool {
    // the name before it may have anything in it
    let Some((_, rest)) = stat.rsplit_once(") ") else { return false };
    let began = || rest.split(' ').nth(19).and_then(|t| t.trim_end().parse().ok());
    !rest.is_empty() && !rest.starts_with('Z') && (start == 0 || began() == Some(start))
}

/// A program holds the lock of this file, as long as it runs
pub fn is_held(on_goggles: &str) -> bool {
    let Ok(file) = File::open(path(on_goggles)) else { return false };
    // SAFETY: an open file; the lock, if we get it, goes with it
    unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_SH | libc::LOCK_NB) != 0 }
}

/// What is installed is in RAM only
#[cfg(target_os = "android")]
pub fn is_in_memory() -> bool {
    const TMPFS: i64 = 0x0102_1994;
    let Ok(path) = CString::new(path(crate::contract::PATH_VENDOR_ROOT).as_os_str().as_bytes()) else { return false };
    let mut v = MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: a C string and room for the answer; the function keeps neither
    if unsafe { libc::statfs(path.as_ptr(), v.as_mut_ptr()) } != 0 {
        return false;
    }
    // SAFETY: filled in, as its answer says
    unsafe { v.assume_init() }.f_type as i64 == TMPFS
}

/// The simulator says it with a file
#[cfg(not(target_os = "android"))]
pub fn is_in_memory() -> bool {
    path(crate::contract::PATH_VENDOR_ROOT).join("in-memory").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_by_its_start() {
        let stat = |state: &str| format!("77 (a) b) {state} 1{} 4711 99 0\n", " 0".repeat(17));
        assert!(is_it(&stat("S"), 0) && is_it(&stat("R"), 4711));
        assert!(!is_it(&stat("S"), 4712) && !is_it(&stat("Z"), 4711) && !is_it("77 (a", 0) && !is_it("", 0) && !is_it("77 (a) S 1", 5));
    }

    #[test]
    fn only_a_module_that_runs_is_one() {
        let of = |line: &str| Module::of(line, Path::new("/m")).map(|m| (m.name, m.version, m.folder));
        let home = ("home".to_owned(), "1.0-rc".to_owned(), PathBuf::from("/m/home/v1.0-rc-ab12"));
        assert_eq!(of("module home v1.0-rc-ab12 runs"), Some(home));
        for no in [
            "module home v1-ab needs start 8",
            "ran set",
            "module ../x v1-ab runs",
            "module home ../v1-ab runs",
            "module home 1-ab runs",
            "module home v1 runs",
            "",
        ] {
            assert_eq!(of(no), None, "{no}");
        }
    }

    #[test]
    fn who_lives() {
        let us = std::process::id() as i32;
        assert!(lives(us, 0) && !lives(0, 0) && !lives(1, 0) && !lives(-1, 0) && !lives(99_999_999, 0));
    }
}
