//! What plays a recording ends first when the goggles run out of memory: see FIRST in home-ui's child.rs, which gives the
//! same place to what Home starts. HDZero's program has it from mods/home/ui/first_to_go.h.

use std::fs::OpenOptions;
use std::io::{self, Read};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use crate::text::{log, number};

/// Above DJI's (at most 0), and below 6 and 12, where the kernel ends programs while much is free
const FIRST: i64 = 1;

#[cfg(target_os = "android")]
fn score() -> Option<PathBuf> {
    Some("/proc/self/oom_score_adj".into())
}

/// Only the tests have one, a file
#[cfg(not(target_os = "android"))]
fn score() -> Option<PathBuf> {
    std::env::var_os("HOME_OOM").map(PathBuf::from)
}

/// Where it cannot be done it plays all the same
pub fn first_to_go() {
    let Some(Err(why)) = score().map(|file| raise(&file)) else { return };
    if why.kind() != io::ErrorKind::NotFound {
        log(&format!("oom_score_adj: {why}"));
    }
}

/// Only higher: whoever started it may have more already
fn raise(score: &Path) -> io::Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(score)?;
    let mut now = Vec::new();
    file.read_to_end(&mut now)?;
    if !now.is_empty() && number(&now) < FIRST {
        file.write_all_at(format!("{FIRST}\n").as_bytes(), 0)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn it_is_only_raised() {
        let folder = Folder::new("score");
        for (from, to) in [("-1000", "1"), ("-950", "1"), ("0", "1"), ("1", "1"), ("800", "800")] {
            let file = folder.put("score", format!("{from}\n").as_bytes());
            raise(&file).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap().lines().next(), Some(to), "{from}");
        }
        assert!(raise(&folder.path("none")).is_err());
        let header = concat!(env!("CARGO_MANIFEST_DIR"), "/../../mods/home/ui/first_to_go.h");
        assert!(std::fs::read_to_string(header).unwrap().contains(&format!("FIRST_TO_GO = {FIRST} ")));
    }
}
