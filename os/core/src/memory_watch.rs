//! How the goggles' memory goes: a line a minute in a file in memory (`/tmp/tinkerglass_memory.log`), so that nothing is worn out,
//! and a line in our log only when something is new: the first look, a program that the kernel ended, [`STEP_KB`] more or less, and
//! one every [`QUIET`] looks, because the file in memory is gone after a crash.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;

use crate::FAILED;

const MEMINFO: &str = "proc/meminfo";
/// The kernel's log, a line with each read. From the oldest that it still has
const KERNEL: &str = "dev/kmsg";
const FILE: &str = "tmp/tinkerglass_memory.log";
/// Then it becomes `.1`: with both 5 to 10 hours, at most 64 KB
const FULL: u64 = 32 * 1024;
const STEP_KB: u64 = 8 * 1024;
const QUIET: u32 = 10;
/// The most the kernel gives with one read
const RECORD: usize = 8192;
/// In one look, more than its log holds: it cannot keep us for ever
const RECORDS: usize = 20_000;
const KILL: &str = "lowmemorykiller: Killing '";

/// In kB
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Numbers {
    free: u64,
    available: u64,
    cache: u64,
    shmem: u64,
    swap_free: u64,
}

pub struct MemoryWatch {
    meminfo: PathBuf,
    file: PathBuf,
    uptime: PathBuf,
    kernel: Option<File>,
    kills: u32,
    logged: Option<(Numbers, u32)>,
    looks: u32,
    file_failed: bool,
}

impl MemoryWatch {
    pub fn new(root: &Path) -> Self {
        let kernel = root.join(KERNEL);
        // never waits for a new line
        let open = OpenOptions::new()
            .read(true)
            .custom_flags(OFlags::NONBLOCK.bits().cast_signed())
            .open(&kernel);
        MemoryWatch {
            meminfo: root.join(MEMINFO),
            file: root.join(FILE),
            uptime: root.join("proc/uptime"),
            kernel: open
                .map_err(|e| eprintln!("memory: kills are not counted: {}: {e}", kernel.display()))
                .ok(),
            kills: 0,
            logged: None,
            looks: 0,
            file_failed: false,
        }
    }

    /// Once a minute. What is to be in our log now.
    pub fn look(&mut self) -> Vec<String> {
        let ended = self.ended();
        let mut say = Vec::new();
        if let (0, Some(first)) = (self.kills, ended.first()) {
            say.push(format!(
                "memory: {FAILED}the kernel ended {first}, the first one since the goggles started"
            ));
        }
        self.kills = self
            .kills
            .saturating_add(u32::try_from(ended.len()).unwrap_or(u32::MAX));
        let Some(now) = fs::read_to_string(&self.meminfo)
            .ok()
            .as_deref()
            .and_then(numbers)
        else {
            return say;
        };
        let line = self.line(now);
        if let Err(e) = self.keep(&line) {
            if !std::mem::replace(&mut self.file_failed, true) {
                say.push(format!("memory: {}: {e}", self.file.display()));
            }
        }
        self.looks += 1;
        if self.is_news(now) {
            (self.logged, self.looks) = (Some((now, self.kills)), 0);
            say.push(format!("memory: {line}"));
        }
        say
    }

    fn is_news(&self, now: Numbers) -> bool {
        let Some((was, kills)) = self.logged else {
            return true;
        };
        kills != self.kills
            || self.looks >= QUIET
            || was.available.abs_diff(now.available) >= STEP_KB
            || was.cache.abs_diff(now.cache) >= STEP_KB
    }

    fn line(&self, n: Numbers) -> String {
        let kills = self
            .kernel
            .as_ref()
            .map_or("?".into(), |_| self.kills.to_string());
        let up = fs::read_to_string(&self.uptime).unwrap_or_default();
        let up = up.split('.').next().unwrap_or_default();
        format!(
            "up {up} s, free {}, available {}, cache {}, shmem {}, swap free {} kB, kills {kills}",
            n.free, n.available, n.cache, n.shmem, n.swap_free
        )
    }

    fn keep(&self, line: &str) -> io::Result<()> {
        if fs::symlink_metadata(&self.file).is_ok_and(|m| m.len() >= FULL) {
            fs::rename(&self.file, self.file.with_extension("log.1"))?;
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true).mode(0o600);
        options.custom_flags(OFlags::NOFOLLOW.bits().cast_signed());
        options
            .open(&self.file)?
            .write_all(format!("{line}\n").as_bytes())
    }

    /// The names of those that the kernel ended since the last look.
    fn ended(&mut self) -> Vec<String> {
        let Some(kernel) = &mut self.kernel else {
            return Vec::new();
        };
        let mut record = [0; RECORD];
        let mut names = Vec::new();
        for _ in 0..RECORDS {
            match kernel.read(&mut record) {
                Ok(0) => break,
                Ok(n) => names.extend(killed(&String::from_utf8_lossy(&record[..n]))),
                // some were overwritten before we came: it goes on with the oldest
                Err(e) if matches!(e.kind(), ErrorKind::BrokenPipe | ErrorKind::Interrupted) => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => {
                    eprintln!("memory: kills are not counted any more: {e}");
                    self.kernel = None;
                    break;
                }
            }
        }
        names
    }
}

/// Of `... lowmemorykiller: Killing 'home_over' (11288) (tgid 11288), adj 1000,`, as many as there are
fn killed(text: &str) -> Vec<String> {
    let parts = text.split(KILL).skip(1);
    parts
        .filter_map(|rest| rest.split_once('\''))
        .map(|(name, _)| name.chars().filter(|c| !c.is_control()).take(16).collect())
        .collect()
}

fn numbers(meminfo: &str) -> Option<Numbers> {
    let of = |name: &str| {
        let line = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
        line.strip_prefix(':')?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    };
    Some(Numbers {
        free: of("MemFree")?,
        available: of("MemAvailable")?,
        cache: of("Cached")?,
        shmem: of("Shmem")?,
        swap_free: of("SwapFree")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As the goggles printed it on 2026-12-29
    const REPORT: &str = "6,4100,4387637978,-;000: (kswapd0) lowmemorykiller: Killing 'home_over' (11288) (tgid 11288), adj 1000,\n";

    struct Goggles(PathBuf);

    impl Goggles {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("memory-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            for folder in ["proc", "dev", "tmp"] {
                fs::create_dir_all(root.join(folder)).unwrap();
            }
            fs::write(root.join("proc/uptime"), "3598.08 6080.50\n").unwrap();
            fs::write(root.join(KERNEL), "6,1,0,-;Booting Linux\n").unwrap();
            Goggles(root)
        }
        fn has(&self, available: u64) {
            let text = format!("MemTotal: 460436 kB\nMemFree: 53040 kB\nMemAvailable: {available} kB\nCached: 87660 kB\nSwapCached: 7 kB\nShmem: 18184 kB\nShmemHugePages: 9 kB\nSwapFree: 28 kB\n");
            fs::write(self.0.join(MEMINFO), text).unwrap();
        }
        fn kernel_says(&self, text: &str) {
            let mut log = OpenOptions::new()
                .append(true)
                .open(self.0.join(KERNEL))
                .unwrap();
            log.write_all(text.as_bytes()).unwrap();
        }
        fn kept(&self) -> usize {
            fs::read_to_string(self.0.join(FILE))
                .unwrap()
                .lines()
                .count()
        }
    }

    impl Drop for Goggles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_line_a_minute_in_memory_and_in_the_log_only_what_is_new() {
        let goggles = Goggles::new("news");
        goggles.has(55_896);
        let mut watch = MemoryWatch::new(&goggles.0);
        assert_eq!(watch.look(), ["memory: up 3598 s, free 53040, available 55896, cache 87660, shmem 18184, swap free 28 kB, kills 0"]);
        goggles.has(55_896 - STEP_KB + 1);
        assert_eq!(watch.look(), [""; 0]);
        goggles.has(55_896 - STEP_KB);
        assert_eq!(watch.look().len(), 1);
        // nothing new: every tenth
        let said = (0..2 * QUIET).map(|_| watch.look().len()).sum::<usize>();
        assert_eq!((said, goggles.kept()), (2, 3 + 2 * QUIET as usize));
    }

    #[test]
    fn the_first_that_the_kernel_ends_is_a_warning() {
        let goggles = Goggles::new("kills");
        goggles.has(55_896);
        let mut watch = MemoryWatch::new(&goggles.0);
        watch.look();
        goggles.kernel_says(&REPORT.repeat(2));
        let said = watch.look();
        assert_eq!(
            said[0],
            "memory: failed: the kernel ended home_over, the first one since the goggles started"
        );
        assert!(said[1].ends_with("kills 2") && said.len() == 2);
        assert_eq!(watch.look(), [""; 0]);
        goggles.kernel_says(REPORT);
        let said = watch.look();
        assert!(said.len() == 1 && said[0].ends_with("kills 3"));
    }

    #[test]
    fn the_file_stays_small_and_nothing_stops_it() {
        let goggles = Goggles::new("small");
        goggles.has(55_896);
        let mut watch = MemoryWatch::new(&goggles.0);
        (0..1500).for_each(|_| drop(watch.look()));
        let size = |name: &str| fs::metadata(goggles.0.join(name)).unwrap().len();
        assert!(size(FILE) < FULL + 200 && size("tmp/tinkerglass_memory.log.1") < FULL + 200);

        // without the kernel's log, and without a place for the file: said once
        fs::remove_file(goggles.0.join(KERNEL)).unwrap();
        fs::remove_dir_all(goggles.0.join("tmp")).unwrap();
        let mut watch = MemoryWatch::new(&goggles.0);
        let said = watch.look();
        assert!(said.len() == 2 && said[1].ends_with("kills ?"));
        assert_eq!(watch.look(), [""; 0]);
        fs::remove_file(goggles.0.join(MEMINFO)).unwrap();
        assert_eq!(watch.look(), [""; 0]);
    }
}
