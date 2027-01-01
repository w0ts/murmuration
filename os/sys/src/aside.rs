//! A damaged file of ours is put aside before a new one takes its place. The two newest are kept, for nobody but us to read: there may be
//! passwords in them.

use std::fs::{self, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Instead of the file's own ending, the newest first.
const ENDINGS: [&str; 2] = ["broken", "broken2"];

/// Itself, also a link that leads to nothing.
pub fn is_there(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn copy(path: &Path, n: usize) -> PathBuf {
    path.with_extension(ENDINGS[n])
}

/// Whether there is one. Without the file itself that means: it was damaged, and then the power went or there was no room for a new one.
pub fn has(path: &Path) -> bool {
    is_there(&copy(path, 0))
}

/// Also the older one alone.
pub fn has_any(path: &Path) -> bool {
    [0, 1].iter().any(|n| is_there(&copy(path, *n)))
}

/// Without room on the storage, too.
pub fn put(path: &Path) -> io::Result<()> {
    if !is_there(path) {
        return Ok(());
    }
    let newest = copy(path, 0);
    if is_there(&newest) {
        fs::rename(&newest, copy(path, 1))?;
    }
    fs::rename(path, &newest)?;
    if fs::symlink_metadata(&newest)?.is_symlink() {
        // what it leads to is not ours
        return Ok(());
    }
    fs::set_permissions(&newest, Permissions::from_mode(0o600))
}

/// Both are removed, or as many as can be. `Err`: why one is still there.
pub fn clear(path: &Path) -> io::Result<()> {
    let removed = [0, 1].map(|n| match fs::remove_file(copy(path, n)) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    });
    removed.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_newest_are_kept_for_us_alone() {
        let dir = std::env::temp_dir().join(format!("tg-aside-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("some.txt");
        put(&file).unwrap();
        assert!(!has(&file), "there was none");
        for text in ["1", "2", "3"] {
            fs::write(&file, text).unwrap();
            fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
            put(&file).unwrap();
            assert!(!is_there(&file) && has(&file));
        }
        let copies = [0, 1].map(|n| copy(&file, n));
        assert_eq!(
            copies.clone().map(|f| fs::read_to_string(f).unwrap()),
            ["3", "2"]
        );
        let modes = copies.map(|f| fs::metadata(f).unwrap().permissions().mode() & 0o777);
        assert_eq!(modes, [0o600; 2]);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        clear(&file).unwrap();
        clear(&file).unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        // one that stays does not keep the other
        fs::create_dir(copy(&file, 0)).unwrap();
        fs::write(copy(&file, 1), "1").unwrap();
        assert!(clear(&file).is_err() && has(&file) && !is_there(&copy(&file, 1)));
        fs::remove_dir(copy(&file, 0)).unwrap();
        // a link goes aside itself, and what it leads to stays as it is
        let other = dir.join("other");
        fs::write(&other, "x").unwrap();
        fs::set_permissions(&other, Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&other, &file).unwrap();
        put(&file).unwrap();
        assert_eq!(
            fs::metadata(&other).unwrap().permissions().mode() & 0o777,
            0o644
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
