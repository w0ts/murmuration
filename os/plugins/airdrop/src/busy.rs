//! Whether anything writes to the card, such as DJI's recorder. What cannot be told counts as writing.
//!
//! A file is on the card when it is on the card's filesystem. A view of the card that is a filesystem of its own would not
//! be seen; whether DJI's recorder uses one can only be found out on the goggles.

use std::fs::{self, Metadata};
use std::io::{ErrorKind, Result};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

/// The process may close a file, or open another one under its number, between two looks.
const LOOKS: usize = 3;
/// In the flags of an open file: how it is used. 0: only read (`open`, 2).
const ACCESS: u32 = 0o3;
/// In the flags of a process: it is a part of the kernel (PF_KTHREAD).
const KERNEL_THREAD: u32 = 0x0020_0000;

/// `card`: the number of its filesystem. `proc_`: where the system lists its processes. We do not count ourselves.
pub fn is_written(proc_: &Path, card: u64) -> bool {
    any(proc_, card, &|process, name| {
        file_is_written(process, name, card)
    })
}

/// Whether another process has a file of this card open that `which` means, to read or to write.
pub fn is_open(proc_: &Path, card: u64, which: &dyn Fn(&Metadata) -> bool) -> bool {
    any(
        proc_,
        card,
        &|process, name| match fs::metadata(process.join("fd").join(name)) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            file => file.map(|m| which(&m)),
        },
    )
}

/// Of a process, and the number of one of its open files.
type Asks<'a> = &'a dyn Fn(&Path, &Path) -> Result<bool>;

/// What cannot be told counts, but only of a process that can have a file of this card open.
fn any(proc_: &Path, card: u64, asks: Asks) -> bool {
    let Ok(all) = fs::read_dir(proc_) else {
        return true;
    };
    let own = std::process::id().to_string();
    for process in all {
        let Ok(process) = process else { return true };
        let name = process.file_name();
        if !is_number(&name) || name == *own {
            continue;
        }
        let process = process.path();
        // one that just ends gives odd errors: another look
        let found = (0..LOOKS).find_map(|_| has(&process, card, asks).ok());
        if found.unwrap_or_else(|| can_have(&process, card)) {
            return true;
        }
    }
    false
}

fn is_number(name: &std::ffi::OsStr) -> bool {
    !name.is_empty() && name.as_encoded_bytes().iter().all(u8::is_ascii_digit)
}

/// One that is gone meanwhile has nothing open.
fn has(process: &Path, card: u64, asks: Asks) -> Result<bool> {
    let files = match fs::read_dir(process.join("fd")) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        files => files?,
    };
    let mut unclear = None;
    for file in files {
        match file {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            file => {
                let name = file?.file_name();
                if !is_number(&name) {
                    continue;
                }
                let name = Path::new(&name);
                match asks(process, name) {
                    Ok(true) => return Ok(true),
                    Ok(false) => {}
                    Err(e) if !is_elsewhere(process, name, card) => unclear = Some(e),
                    Err(_) => {}
                }
            }
        }
    }
    unclear.map_or(Ok(false), Err)
}

/// Whether this open file is surely on another filesystem. The system tells this without asking that filesystem.
fn is_elsewhere(process: &Path, number: &Path, card: u64) -> bool {
    let info = fs::read_to_string(process.join("fdinfo").join(number)).unwrap_or_default();
    let of = info.lines().find_map(|l| l.strip_prefix("mnt_id:"));
    let Some(of) = of.map(str::trim) else {
        return false;
    };
    let all = mounts(process).unwrap_or_default();
    let on = all.iter().find(|(id, _)| id == of);
    on.is_some_and(|(_, device)| *device != device_of(card))
}

/// Of a process whose open files cannot be read. The kernel's own threads and one that has ended have none, and who does not
/// see the card cannot open anything on it.
fn can_have(process: &Path, card: u64) -> bool {
    if fs::metadata(process).is_err_and(|e| e.kind() == ErrorKind::NotFound) {
        return false;
    }
    let stat = fs::read_to_string(process.join("stat")).unwrap_or_default();
    // the name before it can have any letter in it (`proc`, 5)
    let mut stat = stat.rsplit(')').next().unwrap_or_default().split(' ');
    let state = stat.nth(1).unwrap_or_default();
    let flags = stat.nth(5).and_then(|f| f.parse::<u32>().ok());
    if matches!(state, "Z" | "X") || flags.is_some_and(|f| f & KERNEL_THREAD != 0) {
        return false;
    }
    let on = device_of(card);
    mounts(process).is_none_or(|all| all.iter().any(|(_, device)| *device == on))
}

/// What a process sees: the number of each mount and its device. `None`: this cannot be read.
fn mounts(process: &Path) -> Option<Vec<(String, String)>> {
    let text = fs::read_to_string(process.join("mountinfo")).ok()?;
    let mount = |line: &str| {
        let mut parts = line.split(' ');
        Some((parts.next()?.into(), parts.nth(1)?.into()))
    };
    let all: Vec<_> = text.lines().filter_map(mount).collect();
    (!all.is_empty()).then_some(all)
}

/// As `mountinfo` writes it. The numbers are put together as Linux does it (`makedev`, 3).
fn device_of(card: u64) -> String {
    let major = ((card >> 32) & 0xffff_f000) | ((card >> 8) & 0xfff);
    let minor = ((card >> 12) & 0xffff_ff00) | (card & 0xff);
    format!("{major}:{minor}")
}

fn file_is_written(process: &Path, number: &Path, card: u64) -> Result<bool> {
    for _ in 0..LOOKS {
        // this follows the entry to the open file itself
        match fs::metadata(process.join("fd").join(number)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
            Ok(file) if file.dev() != card => return Ok(false),
            Ok(_) => {}
        }
        if let Some(flags) = flags(&process.join("fdinfo").join(number)) {
            return Ok(flags & ACCESS != 0);
        }
    }
    Ok(true)
}

/// How it was opened. The system writes it in octal.
fn flags(info: &Path) -> Option<u32> {
    let text = fs::read_to_string(info).ok()?;
    let flags = text.lines().find_map(|line| line.strip_prefix("flags:"))?;
    u32::from_str_radix(flags.trim(), 8).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::os::unix::fs::symlink;

    const READ: Option<&str> = Some("0100000");
    const WRITE: Option<&str> = Some("0100001");
    const BOTH: Option<&str> = Some("0100002");

    /// An open file of a made-up process. Without flags it has no `fdinfo`.
    fn opens(all: &Folder, process: &str, number: u32, file: &Path, flags: Option<&str>) {
        let fd = all.path(&format!("proc/{process}/fd"));
        fs::create_dir_all(&fd).unwrap();
        symlink(file, fd.join(number.to_string())).unwrap();
        if let Some(flags) = flags {
            let text = format!("pos:\t0\nflags:\t{flags}\nmnt_id:\t29\n");
            all.write(&format!("proc/{process}/fdinfo/{number}"), text.as_bytes());
        }
    }
    fn busy(all: &Folder, card: &Path) -> bool {
        is_written(&all.path("proc"), fs::metadata(card).unwrap().dev())
    }
    fn setup(name: &str) -> (Folder, std::path::PathBuf) {
        let all = Folder::new(name);
        fs::create_dir(all.path("proc")).unwrap();
        all.write("card/clip.MP4", b"x");
        let card = all.path("card");
        (all, card)
    }

    #[test]
    fn a_file_open_for_writing_counts() {
        for (flags, written) in [
            (READ, false),
            (WRITE, true),
            (BOTH, true),
            (None, true),
            (Some("x"), true),
        ] {
            let (all, card) = setup("busy-flags");
            assert!(!busy(&all, &card), "no processes");
            opens(&all, "100", 3, &card, Some("0200000"));
            opens(&all, "200", 7, &card.join("clip.MP4"), flags);
            assert_eq!(busy(&all, &card), written, "{flags:?}");
        }
    }

    #[test]
    fn only_files_on_the_card_count() {
        let (all, card) = setup("busy-other");
        opens(&all, "100", 3, Path::new("/dev/null"), WRITE);
        assert!(!busy(&all, &card));
    }

    #[test]
    fn what_is_gone_or_no_process_does_not_count() {
        let (all, card) = setup("busy-gone");
        opens(&all, "100", 3, &card.join("deleted.MP4"), WRITE);
        opens(&all, "self", 3, &card.join("clip.MP4"), WRITE);
        fs::create_dir(all.path("proc/300")).unwrap();
        all.write("proc/uptime", b"1 1");
        assert!(!busy(&all, &card));
    }

    #[test]
    fn what_cannot_be_read_counts() {
        let (all, card) = setup("busy-closed");
        opens(&all, "100", 3, &card.join("clip.MP4"), READ);
        assert!(!busy(&all, &card), "only read");
        // no list of files: this cannot be read by root either, which we are on the goggles
        fs::remove_dir_all(all.path("proc/100/fd")).unwrap();
        all.write("proc/100/fd", b"");
        assert!(busy(&all, &card));
        assert!(is_written(&all.path("none"), 0), "no list of processes");
    }

    /// Its list of files is not to be read. `sees`: the mounts it has.
    fn closed(all: &Folder, state: &str, flags: u32, sees: Option<&str>) {
        let _ = fs::remove_dir_all(all.path("proc/100"));
        all.write("proc/100/fd", b"");
        let stat = format!("100 (a) b) {state} 1 1 0 0 -1 {flags} 5 0\n");
        all.write("proc/100/stat", stat.as_bytes());
        if let Some(device) = sees {
            let line =
                format!("20 1 0:19 / / rw - x x rw\n29 20 {device} / /mnt/card rw - vfat x rw\n");
            all.write("proc/100/mountinfo", line.as_bytes());
        }
    }

    #[test]
    fn one_that_cannot_have_the_card_does_not_block() {
        let (all, card) = setup("busy-cannot");
        let on = fs::metadata(&card).unwrap().dev();
        let own = device_of(on);
        for (state, flags, sees, counts) in [
            ("S", 0x40_0100, Some(&*own), true),
            ("S", 0x40_0100, None, true),
            ("S", 0x40_0100, Some("99999:1"), false),
            ("I", 0x20_8040, Some(&own), false),
            ("Z", 0x40_0100, Some(&own), false),
        ] {
            closed(&all, state, flags, sees);
            assert_eq!(busy(&all, &card), counts, "{state} {flags:x} {sees:?}");
            let is_open = is_open(&all.path("proc"), on, &|_| false);
            assert_eq!(is_open, counts, "{state} {flags:x} {sees:?}");
        }
    }

    /// Such as a file on a filesystem whose program does not answer any more.
    #[test]
    fn a_file_that_cannot_be_asked_counts_only_on_the_card() {
        let (all, card) = setup("busy-odd");
        let on = fs::metadata(&card).unwrap().dev();
        opens(&all, "100", 3, Path::new("3"), None);
        assert!(busy(&all, &card), "a link to itself");
        let line = |device: &str| format!("29 20 {device} / /mnt/x rw - x x rw\n");
        all.write(
            "proc/100/fdinfo/3",
            b"pos:\t0\nflags:\t0100001\nmnt_id:\t29\n",
        );
        all.write("proc/100/mountinfo", line("99999:1").as_bytes());
        assert!(!busy(&all, &card));
        all.write("proc/100/mountinfo", line(&device_of(on)).as_bytes());
        assert!(busy(&all, &card));
    }

    #[test]
    fn the_numbers_of_a_device() {
        assert_eq!(device_of(0xb319), "179:25");
        assert_eq!(device_of(0x1234_5000_0010_0001), "305418240:257");
    }
}
