//! Writes the settings that change while something is drawn, so that a power cut leaves the old file or the new one: the new file is on the
//! storage before it gets the name. That can take a moment, so on the goggles a thread does it. Without it (tests, simulator) it is done at once.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use home_ui::tg;

/// The longest wait for a storage that hangs
const SETTLE: Duration = Duration::from_secs(2);

struct Job {
    path: PathBuf,
    text: String,
    /// The file's lock, until it is written
    _lock: Option<File>,
}

struct State {
    runs: bool,
    jobs: Vec<Job>,
    failed: Vec<(PathBuf, io::Error)>,
}

struct Keeper {
    state: Mutex<State>,
    changed: Condvar,
}

static KEEPER: Keeper = Keeper::new();

/// From now on a thread writes
pub fn begin() {
    KEEPER.begin();
}

/// `lock`: held until the file is written. With the thread, what fails later is told by `failed`
pub(crate) fn store(path: &Path, text: String, lock: Option<File>) -> io::Result<()> {
    KEEPER.store(path, text, lock)
}

/// What will be in this file in a moment
pub(crate) fn pending(path: &Path) -> Option<String> {
    KEEPER.pending(path)
}

/// Until all is written: another program reads it now, or the power goes. Whether it is
pub fn settle() -> bool {
    KEEPER.settle()
}

/// One that could not be written after all
pub fn failed() -> Option<(PathBuf, io::Error)> {
    KEEPER.state().failed.pop()
}

impl Keeper {
    const fn new() -> Self {
        Self { state: Mutex::new(State { runs: false, jobs: Vec::new(), failed: Vec::new() }), changed: Condvar::new() }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn begin(&'static self) {
        let mut state = self.state();
        if state.runs {
            return;
        }
        match thread::Builder::new().name("keeper".into()).spawn(|| self.run()) {
            Ok(_) => state.runs = true,
            Err(why) => tg::log('W', &format!("settings are saved without a thread: {why}")),
        }
    }

    fn run(&self) {
        let mut state = self.state();
        loop {
            let Some(job) = state.jobs.first() else {
                state = self.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
                continue;
            };
            let (path, text) = (job.path.clone(), job.text.clone());
            drop(state);
            let done = write(&path, &text, File::sync_all);
            state = self.state();
            // only this thread takes one away. With another text by now it is written once more
            if state.jobs.first().is_some_and(|job| job.text == text) {
                state.jobs.remove(0);
                state.failed.extend(done.err().map(|why| (path, why)));
            }
            self.changed.notify_all();
        }
    }

    fn store(&self, path: &Path, text: String, lock: Option<File>) -> io::Result<()> {
        let mut state = self.state();
        if !state.runs {
            drop(state);
            return write(path, &text, File::sync_all);
        }
        match state.jobs.iter_mut().find(|job| job.path == path) {
            Some(job) => job.text = text,
            None => state.jobs.push(Job { path: path.into(), text, _lock: lock }),
        }
        self.changed.notify_all();
        Ok(())
    }

    fn pending(&self, path: &Path) -> Option<String> {
        self.state().jobs.iter().find(|job| job.path == path).map(|job| job.text.clone())
    }

    fn settle(&self) -> bool {
        let waits = self.changed.wait_timeout_while(self.state(), SETTLE, |state| !state.jobs.is_empty());
        let is_written = !waits.unwrap_or_else(PoisonError::into_inner).1.timed_out();
        if !is_written {
            tg::log('W', "settings are not on the storage yet: it does not answer");
        }
        is_written
    }
}

/// `sync`: what was written so far is on the storage. The file before it stands when this fails
fn write(path: &Path, text: &str, sync: impl Fn(&File) -> io::Result<()>) -> io::Result<()> {
    let mut new = path.as_os_str().to_owned();
    new.push(".tmp");
    let whole = || {
        let mut file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(&new)?;
        file.write_all(text.as_bytes())?;
        sync(&file)?;
        fs::rename(&new, path)
    };
    tg::save(path, text.len(), whole).inspect_err(|_| {
        // it may not be there at all
        let _ = fs::remove_file(&new);
    })?;
    let name_is_safe = path.parent().map_or(Ok(()), |folder| sync(&File::open(folder)?));
    if let Err(why) = name_is_safe {
        tg::log('W', &format!("{} may not outlast a power cut: {why}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::testing::Folder;

    fn read(path: &Path) -> String {
        fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn the_new_file_is_on_the_storage_before_it_has_the_name() {
        let d = Folder::new("keeper-order");
        let (path, new) = (d.path("osd"), d.path("osd.tmp"));
        d.put("osd", "a=1\n", 1);
        let seen = RefCell::new(vec![]);
        let sync = |file: &File| {
            seen.borrow_mut().push((file.metadata()?.is_dir(), read(&path), read(&new)));
            Ok(())
        };
        write(&path, "a=2\n", sync).unwrap();
        let [file, folder] = [(false, "a=1\n", "a=2\n"), (true, "a=2\n", "")].map(|(d, a, b)| (d, a.to_owned(), b.to_owned()));
        assert_eq!(*seen.borrow(), [file, folder]);
    }

    #[test]
    fn what_cannot_be_synced_does_not_get_the_name() {
        let d = Folder::new("keeper-sync");
        let path = d.path("osd");
        d.put("osd", "a=1\n", 1);
        assert!(write(&path, "a=2\n", |_| Err(io::ErrorKind::Other.into())).is_err());
        assert_eq!((read(&path), d.path("osd.tmp").exists()), ("a=1\n".into(), false));
    }

    #[test]
    fn without_the_thread_at_once() {
        let d = Folder::new("keeper-here");
        let k = Keeper::new();
        k.store(&d.path("osd"), "a=1\n".into(), None).unwrap();
        assert_eq!((read(&d.path("osd")), k.pending(&d.path("osd"))), ("a=1\n".into(), None));
        assert!(k.store(&d.path("nowhere/osd"), "a=1\n".into(), None).is_err());
    }

    /// Whoever asks meanwhile hears the last one, and the lock is held until it is there
    #[test]
    fn with_it_the_last_one_counts() {
        let d = Folder::new("keeper-thread");
        let k: &'static Keeper = Box::leak(Box::new(Keeper::new()));
        k.begin();
        let (path, lock_path) = (d.path("osd"), d.path("lock"));
        let take = || File::create(&lock_path).ok().filter(tg::lock);
        // the thread cannot take a job as long as this is held
        let mut state = k.state();
        state.jobs.push(Job { path: path.clone(), text: "a=1\n".into(), _lock: take() });
        assert!(take().is_none());
        drop(state);
        for n in 2..50 {
            k.store(&path, format!("a={n}\n"), None).unwrap();
            assert!(k.pending(&path).is_none_or(|text| text == format!("a={n}\n")));
        }
        k.settle();
        assert_eq!((read(&path), k.pending(&path)), ("a=49\n".into(), None));
        assert!(take().is_some() && k.state().failed.is_empty());
        k.store(&d.path("nowhere/osd"), "a=1\n".into(), None).unwrap();
        k.settle();
        let failed: Vec<_> = k.state().failed.drain(..).map(|(path, why)| (path, why.kind())).collect();
        assert_eq!(failed, [(d.path("nowhere/osd"), io::ErrorKind::NotFound)]);
    }
}
