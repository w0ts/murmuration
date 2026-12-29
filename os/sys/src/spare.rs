//! A little room kept back on the goggles' own storage: `state/spare`, 1 MB of nothing. With a full storage the settings can
//! still be saved: [`save`] gives as much of it as the file needs, and takes back what is left. The same in C, for tgd, Home and
//! the settings: `tgc_spare_give` in tinkerglass's `device/runtime/common/tgc.c`.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

/// Under the folder of tinkerglass.
const FILE: &str = "state/spare";
pub const BYTES: u64 = 1 << 20;
/// More than the file itself: folders and their names need room, too.
const STEP: u64 = 64 << 10;
const BLOCK: u64 = 4096;
/// With less left nothing is taken from the storage: Home calls it full below 4 MB.
const LEAST: u64 = 8 << 20;
const TRIES: u32 = 50;
const TURN: Duration = Duration::from_millis(10);

/// `write` makes the file `path` of about `bytes`, whole or not at all. When the storage is full it runs once more, with room
/// from what is kept back.
pub fn save<T>(
    path: &Path,
    bytes: usize,
    mut write: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let full = match write() {
        Err(e) if matches!(e.kind(), ErrorKind::StorageFull | ErrorKind::QuotaExceeded) => e,
        done => return done,
    };
    match Given::to(path, bytes) {
        Ok(Some(_until_written)) => write(),
        Ok(None) => Err(full),
        Err(e) => {
            eprintln!("{FILE}: {e}");
            Err(full)
        }
    }
}

/// Fills it up, when there is room enough. `home`: the folder of tinkerglass.
pub fn keep(home: &Path) -> io::Result<()> {
    let path = home.join(FILE);
    let has = path.symlink_metadata().map_or(0, |m| m.len());
    if has >= BYTES || crate::left(home)? < LEAST {
        return Ok(());
    }
    let mut options = OpenOptions::new();
    let file = options
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if lock(&file)? {
        fill(&file, BYTES)?;
    }
    Ok(())
}

/// What is given goes back in the end, as far as there is room.
struct Given {
    file: File,
    was: u64,
}

impl Given {
    /// `None`: there is nothing, or not on the same storage.
    fn to(path: &Path, bytes: usize) -> io::Result<Option<Self>> {
        let mut own = path.ancestors().skip(1).map(|above| above.join(FILE));
        let Some(spare) = own.find(|f| f.is_file()) else {
            return Ok(None);
        };
        let mut options = OpenOptions::new();
        let options = options.write(true).custom_flags(libc::O_NOFOLLOW);
        let file = options.open(spare)?;
        // a folder that is still to be made lies where the one above it does
        let there = path.ancestors().skip(1).find_map(|a| a.metadata().ok());
        if there.map(|m| m.dev()) != Some(file.metadata()?.dev()) || !lock(&file)? {
            return Ok(None);
        }
        let was = file.metadata()?.len();
        if was == 0 {
            return Ok(None);
        }
        let need = (bytes as u64).next_multiple_of(BLOCK) + STEP;
        file.set_len(was.saturating_sub(need))?;
        let given = Given { file, was };
        // a journal gives freed blocks to nobody before it is written
        given.file.sync_all()?;
        Ok(Some(given))
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        match fill(&self.file, self.was) {
            // `keep` takes the rest when there is room
            Err(e) if e.kind() != ErrorKind::StorageFull => eprintln!("{FILE}: {e}"),
            _ => {}
        }
    }
}

/// Two that need room at once get it one after the other.
fn lock(file: &File) -> io::Result<bool> {
    for turn in 0..TRIES {
        if turn > 0 {
            sleep(TURN);
        }
        match file.try_lock() {
            Ok(()) => return Ok(true),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(e)) => return Err(e),
        }
    }
    Ok(false)
}

/// Written, not only made longer: a hole keeps nothing.
fn fill(file: &File, to: u64) -> io::Result<()> {
    let mut at = file.metadata()?.len();
    while at < to {
        let some = (to - at).min(BLOCK) as usize;
        at += file.write_at(&[0; BLOCK as usize][..some], at)? as u64;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn home(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tg-spare-{name}-{}", std::process::id()));
        fs::create_dir_all(dir.join("state")).unwrap();
        dir
    }

    /// Writes only when so much is gone from the spare.
    fn only_with(home: &Path, bytes: u64) -> impl FnMut() -> io::Result<u32> {
        let spare = home.join(FILE);
        let mut runs = 0;
        move || {
            runs += 1;
            let gone = BYTES - spare.metadata().map_or(BYTES, |m| m.len());
            if gone >= bytes {
                Ok(runs)
            } else {
                Err(ErrorKind::StorageFull.into())
            }
        }
    }

    #[test]
    fn it_is_given_and_taken_back() {
        let home = home("given");
        let file = home.join("data/x/file");
        let size = || home.join(FILE).metadata().unwrap().len();
        assert!(
            save(&file, 10, only_with(&home, STEP)).is_err(),
            "there is none"
        );
        keep(&home).unwrap();
        assert_eq!(size(), BYTES);
        let blocks = home.join(FILE).metadata().unwrap().blocks();
        assert!(blocks * 512 >= BYTES, "no hole");
        assert_eq!(save(&file, 10, only_with(&home, STEP + BLOCK)).unwrap(), 2);
        assert_eq!(size(), BYTES);
        let all = save(&file, 9 << 20, only_with(&home, BYTES));
        assert_eq!(all.unwrap(), 2);
        assert_eq!(save(&file, 10, || Ok(5)).unwrap(), 5);
        let other = save(&file, 10, || Err::<(), _>(ErrorKind::NotFound.into()));
        assert_eq!(
            (other.unwrap_err().kind(), size()),
            (ErrorKind::NotFound, BYTES)
        );
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn what_is_short_is_filled_up() {
        let home = home("short");
        fs::write(home.join(FILE), [0; 5000]).unwrap();
        keep(&home).unwrap();
        assert_eq!(home.join(FILE).metadata().unwrap().len(), BYTES);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_link_is_not_followed() {
        let home = home("link");
        std::os::unix::fs::symlink(home.join("else"), home.join(FILE)).unwrap();
        // a link's own length is that of its text
        assert!(keep(&home).is_err());
        assert!(!home.join("else").exists());
        fs::remove_dir_all(home).unwrap();
    }
}
