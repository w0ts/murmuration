//! When a recording must not have the screen.

use std::borrow::Cow;
use std::path::{Path, PathBuf};

use crate::text::{after, log, number, read};

/// What must stay for the others while a recording plays
pub const LEAVE_MB: i64 = 40;
const SPARE_MB: i64 = 20;
/// The player itself: a guess with room; `say_used` tells what it really is
const OWN_MB: i64 = 10;
/// The pictures lie in the video memory (carveout_heap1), which is not part of the ordinary memory: seen on the goggles,
/// 2026-12-28: fpvOS's 48 MB of pictures are listed there, and nothing of any program in the ordinary system_heap. So each is
/// asked for on its own. fpvOS is the largest that may start next
const VIDEO_LEAVE_MB: i64 = 64;
/// So little is missing that it is worth asking again
const CLOSE_MB: i64 = 12;
const MB: i64 = 1024;

/// Why not, for the screen
pub type Why = Cow<'static, str>;

/// Where the goggles say how they are
struct Places {
    root: PathBuf,
    boot: Option<PathBuf>,
    memory: Option<PathBuf>,
    video: Option<PathBuf>,
}

impl Places {
    #[cfg(target_os = "android")]
    fn new() -> Self {
        let place = |path: &str| Some(PathBuf::from(path));
        Self {
            root: "/data/tinkerglass".into(),
            boot: place("/proc/sys/kernel/random/boot_id"),
            memory: place("/proc/meminfo"),
            video: place("/sys/kernel/debug/ion/heaps/carveout_heap1"),
        }
    }

    #[cfg(not(target_os = "android"))]
    fn new() -> Self {
        let place = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Self { root: place("HOME_ROOT").unwrap_or_else(|| "/".into()), boot: place("HOME_BOOT"), memory: place("PLAYER_MEMINFO"), video: place("PLAYER_HEAP") }
    }
}

pub struct Guard {
    places: Places,
    /// The aircraft that was lost before; 0: none that may be in the air. Home has asked about it
    lost: Option<i64>,
}

/// More would do: a little, or much
pub struct Short {
    pub why: Why,
    pub is_close: bool,
}

impl Default for Guard {
    fn default() -> Self {
        Self::new()
    }
}

fn kb(file: Option<&Path>, key: &[u8]) -> Option<i64> {
    after(&read(file?, 8192)?, key)
}

fn look(of: &str, left: i64, need_kb: i64, leave_mb: i64) -> Option<Why> {
    let (left_mb, need_mb) = (left / MB, need_kb / MB);
    log(&format!("player: {left_mb} MB of {of} free, {need_mb} needed, {leave_mb} to be left"));
    let is_short = left < need_kb + leave_mb * MB;
    is_short.then(|| format!("Not enough {of}: {left_mb} MB are free, {} are needed", need_mb + leave_mb).into())
}

impl Guard {
    pub fn new() -> Self {
        Self { places: Places::new(), lost: None }
    }

    fn available_kb(&self) -> Option<i64> {
        kb(self.places.memory.as_deref(), b"MemAvailable:")
    }

    /// Of the video memory. None: nobody can tell
    fn video_kb(&self) -> Option<i64> {
        kb(self.places.video.as_deref(), b"free size:").map(|bytes| bytes / 1024)
    }

    /// So much for pictures, and room to spare: for what is only nice to have. When nobody can tell what is free of the video
    /// memory the pictures count as ordinary memory, which is too careful
    pub fn has(&self, need_kb: i64) -> bool {
        match self.video_kb() {
            Some(video) => video >= need_kb + VIDEO_LEAVE_MB * MB,
            None => self.available_kb().is_some_and(|left| left >= need_kb + (LEAVE_MB + SPARE_MB) * MB),
        }
    }

    /// Of the ordinary memory. None: enough is free
    pub fn memory_but(&self, need_kb: i64, leave_mb: i64) -> Option<Why> {
        match self.available_kb() {
            Some(left) => look("memory", left, need_kb, leave_mb),
            None => Some("Free memory not known".into()),
        }
    }

    /// For the pictures, and the player itself. None: enough is free
    pub fn memory(&self, need_kb: i64) -> Option<Short> {
        let (video, left) = (self.video_kb(), self.available_kb().unwrap_or(-1));
        let own_kb = if video.is_some() { OWN_MB * MB } else { need_kb };
        if let Some(video) = video {
            if let Some(why) = look("picture memory", video, need_kb, VIDEO_LEAVE_MB) {
                return Some(Short { why, is_close: video >= need_kb + (VIDEO_LEAVE_MB - CLOSE_MB) * MB });
            }
        }
        let is_close = left >= own_kb + (LEAVE_MB - CLOSE_MB) * MB;
        self.memory_but(own_kb, LEAVE_MB).map(|why| Short { why, is_close })
    }

    /// What this program takes of the ordinary memory, into the log. RssAnon, VmSwap: its own. RssFile: programs and libraries,
    /// which the kernel may take back and other programs use too
    pub fn say_used(&self, when: &str) {
        let Some(status) = read(Path::new("/proc/self/status"), 4096) else { return };
        let used = ["RssAnon:", "RssFile:", "RssShmem:", "VmSwap:"].map(|key| match after(&status, key.as_bytes()) {
            Some(kb) => format!(" {key} {kb} kB"),
            None => String::new(),
        });
        let free = [self.available_kb(), self.video_kb()].map(|kb| kb.unwrap_or(-1) / MB);
        log(&format!("player: {when}:{}. {} MB of memory, {} MB of picture memory free", used.concat(), free[0], free[1]));
    }

    /// None: no DJI aircraft is on, or nobody knows: then Home has asked the user
    pub fn aircraft(&mut self) -> Option<&'static str> {
        let boot = read(self.places.boot.as_deref()?, 63)?;
        let text = read(&self.places.root.join("run/radio/dji"), 511)?;
        let said = Said::parse(&text, boot.split(|b| *b == b'\n').next()?)?;
        if said.on {
            return Some("A DJI drone is on, and comes first");
        }
        let lost = said.lost?;
        let before = *self.lost.get_or_insert(lost);
        (lost != 0 && lost != before).then_some("A DJI drone was lost while armed")
    }
}

/// What DJI's own link has (preload/dji.c), as far as it matters here
#[derive(Debug, PartialEq, Eq)]
struct Said {
    /// Linked, or armed
    on: bool,
    /// The open loss of one that was surely armed, 0: none. Any other locks nothing
    lost: Option<i64>,
}

impl Said {
    /// None: of another start of the goggles
    fn parse(text: &[u8], boot: &[u8]) -> Option<Self> {
        let of = |key: &'static [u8]| text.split(|b| *b == b'\n').rev().filter_map(move |l| l.strip_prefix(key));
        let has_number = |v: &&[u8]| v.trim_ascii_start().iter().find(|b| !matches!(b, b'-' | b'+')).is_some_and(u8::is_ascii_digit);
        let last = |key, can_be: fn(i64) -> bool| of(key).filter(has_number).map(number).find(|n| can_be(*n));
        if boot.is_empty() || of(b"boot=").next() != Some(boot) {
            return None;
        }
        let yes = |key| last(key, |n| n == 0 || n == 1) == Some(1);
        Some(Self { on: yes(b"linked=") || yes(b"armed="), lost: last(b"aloft=", |n| n >= 0) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    fn guard(folder: &Folder) -> Guard {
        let place = |name: &str| Some(folder.path(name));
        std::fs::create_dir_all(folder.path("run/radio")).unwrap();
        folder.put("boot", b"abc\n");
        Guard { places: Places { root: folder.0.clone(), boot: place("boot"), memory: place("memory"), video: place("video") }, lost: None }
    }

    #[test]
    fn an_aircraft() {
        let folder = Folder::new("aircraft");
        let mut g = guard(&folder);
        assert_eq!(g.aircraft(), None, "nobody says anything");
        let mut says = |text: &str| {
            folder.put("run/radio/dji", text.as_bytes());
            g.aircraft().map(|why| &why[12..])
        };
        let (on, lost) = (Some("is on, and comes first"), Some("was lost while armed"));
        assert_eq!(says("boot=other\nlinked=1\n"), None);
        assert_eq!(says("linked=1\n"), None);
        assert_eq!(says("boot=abc\nlinked=1\nlost=0\n"), on);
        assert_eq!(says("boot=abc\nlinked=0\narmed=1\n"), on);
        assert_eq!(says("boot=abc\nlinked=1\nlinked=x\nlinked=7\n"), on, "only what can be counts");
        assert_eq!(says("boot=abc\nlinked=0\narmed=-1\nlost=-1\naloft=-1\n"), None);
        assert_eq!(says("boot=abc\nlinked=0\nlost=2\naloft=2\n"), None, "Home has asked about it");
        assert_eq!(says("boot=abc\nlinked=0\nlost=0\naloft=0\n"), None);
        assert_eq!(says("boot=abc\nlinked=0\nlost=2\naloft=2\n"), None);
        assert_eq!(says("boot=abc\nlinked=0\narmed=-1\nlost=3\naloft=0\nlosses=3\n"), None, "nobody knows whether it was armed");
        assert_eq!(says("boot=abc\nlinked=0\nlost=3\naloft=3\nlosses=9\n"), lost);
    }

    #[test]
    fn memory() {
        let folder = Folder::new("memory");
        let g = guard(&folder);
        let free = |kb: i64| folder.put("memory", format!("MemTotal: 1 kB\nMemAvailable:   {kb} kB\n").as_bytes());
        let video = |mb: i64| folder.put("video", format!("  free size:   {}\n", mb << 20).as_bytes());
        let short = |need_mb: i64| g.memory(need_mb * MB).map(|s| (s.why.into_owned(), s.is_close));
        assert_eq!(short(1), Some(("Free memory not known".into(), false)));
        assert!(!g.has(1));
        // nobody knows of the video memory: the pictures count as ordinary memory
        free(70 * MB);
        assert_eq!((short(30), g.has(10 * MB), g.has(11 * MB)), (None, true, false));
        assert_eq!(short(31), Some(("Not enough memory: 70 MB are free, 71 are needed".into(), true)));
        video(100);
        assert_eq!((short(36), g.has(36 * MB), g.has(37 * MB)), (None, true, false));
        assert_eq!(short(48), Some(("Not enough picture memory: 100 MB are free, 112 are needed".into(), true)));
        assert!(!short(49).unwrap().1);
        free(50 * MB - 1);
        assert_eq!(short(36), Some(("Not enough memory: 49 MB are free, 50 are needed".into(), true)));
        free(37 * MB);
        assert!(!short(36).unwrap().1);
    }
}
