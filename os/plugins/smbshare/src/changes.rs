//! What the user may change from a computer, when it is allowed: copy to the card, rename, delete, new folders. A copy has a
//! hidden name until it is whole and closed, so nobody ever sees half a video, and what it replaces stays until then. What
//! another program has open is not touched.

use std::ffi::OsStr;
use std::fs::{File, Metadata};
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use plugin_airdrop::busy;
use plugin_airdrop::path::{part_ok, FOLDER, LEVELS};
use rustix::fs::{
    fstat, fstatvfs, fsync, futimens, mkdirat, openat, renameat, renameat_with, statat, unlinkat,
    utimensat, AtFlags, Dir, FileType, Mode, OFlags, RenameFlags, Stat, Timespec, Timestamps,
    UTIME_OMIT,
};
use rustix::io::Errno;

use crate::files::{id, is_same_name, read_at, windows_time, Files, Meta, Path, TO_1970};
use crate::litter::is_litter;
use crate::status::{self as st, Status};

/// Hidden from everybody: Home and the lists leave out names with a dot.
const TEMPORARY: &str = ".tg-copy-";
/// The recorder needs room too.
pub const KEEPS_FREE: u64 = 500 * 1000 * 1000;
/// After so many bytes they go to the card, and it looks at the room again: so little memory is taken.
const AT_ONCE: u64 = 8 * 1024 * 1024;
/// Pieces may come in another order: macOS writes a large file in four places at once, 16 MB apart. A larger hole would be filled
/// with zeros, for a long time.
const HOLE_MAX: u64 = 64 * 1024 * 1024;
/// A client may leave out the zeros at the end. More than this is missing: the copy is not whole.
const MISSING_MAX: u64 = 16 * 1024 * 1024;
const UPLOADS_MAX: usize = 8;
/// A text or a picture, not a recording. It is in memory for a moment.
const EDITS_MAX: u64 = 1024 * 1024;
const NEW: OFlags = OFlags::RDWR
    .union(OFlags::CREATE)
    .union(OFlags::EXCL)
    .union(OFlags::NOFOLLOW)
    .union(OFlags::CLOEXEC);

pub struct Changes {
    /// Where the system lists its processes.
    processes: PathBuf,
    uploads: Vec<Weak<Upload>>,
    count: u32,
}

/// A file on its way to the card. Dropped before it is whole: nothing stays of it.
pub struct Upload(Mutex<State>);

struct State {
    folder: OwnedFd,
    temporary: String,
    file: File,
    /// What it will be.
    path: Path,
    /// The client asked for it to take the place of the file that is there.
    replaces: bool,
    end: u64,
    /// How long the client says that it will be.
    promised: u64,
    /// Not yet safely on the card.
    fresh: u64,
    /// So much may still be written before it looks at the room again.
    room: u64,
    changed: Option<u64>,
    /// It does not get its real name: its connection broke off, or it is not wanted any more.
    cut: bool,
    /// A piece of it did not get to the card. Its close says so too: not every client looks at each write.
    failed: Option<Status>,
    done: bool,
}

/// What an exFAT card can have as a name, and nothing hidden.
pub fn name_ok(name: &str) -> bool {
    part_ok(name.as_bytes())
        && !name.contains(['"', '*', ':', '<', '>', '?', '|'])
        && !name.ends_with(['.', ' '])
}

pub fn is_hidden(path: &Path) -> bool {
    path.last().is_some_and(|name| name.starts_with('.'))
}

/// The same as `name_ok`, for a hidden name. Only a copy can have one.
pub fn hidden_ok(name: &str) -> bool {
    let Some(rest) = name.strip_prefix('.') else {
        return false;
    };
    let is_ours = name.starts_with(TEMPORARY) || is_litter(name);
    !rest.is_empty() && !is_ours && name_ok(&format!("x{rest}"))
}

fn os(name: &str) -> &OsStr {
    OsStr::from_bytes(name.as_bytes())
}

fn why(e: Errno) -> Status {
    match e {
        Errno::NOSPC | Errno::DQUOT => st::DISK_FULL,
        Errno::FBIG => st::TOO_BIG,
        Errno::EXIST => st::EXISTS,
        Errno::NOTEMPTY => st::NOT_EMPTY,
        Errno::NOENT => st::NOT_FOUND,
        Errno::ACCESS | Errno::PERM | Errno::ROFS => st::DENIED,
        _ => st::CARD,
    }
}

fn why_io(e: &io::Error) -> Status {
    Errno::from_io_error(e).map_or(st::CARD, why)
}

/// `None`: there is nothing with this name, also none that is hidden from the lists.
fn there(folder: &OwnedFd, name: &str) -> Result<Option<Stat>, Status> {
    match statat(folder, os(name), AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => Ok(Some(stat)),
        Err(Errno::NOENT) => Ok(None),
        Err(e) => Err(why(e)),
    }
}

fn is_file(stat: &Stat) -> bool {
    FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile
}

/// Without taking the place of another one, also where the card's file system cannot promise that itself.
fn move_new(from: &OwnedFd, name: &str, to: &OwnedFd, new: &str) -> Result<(), Status> {
    match renameat_with(from, os(name), to, os(new), RenameFlags::NOREPLACE) {
        Err(Errno::INVAL | Errno::NOSYS | Errno::NOTSUP) => match there(to, new)? {
            Some(_) => Err(st::EXISTS),
            None => renameat(from, os(name), to, os(new)).map_err(why),
        },
        done => done.map_err(why),
    }
}

/// `sent`: as Windows counts it. `None`: it shall stay.
pub fn time(sent: u64) -> Option<u64> {
    (sent != 0 && sent < u64::MAX - 1).then_some(sent)
}

fn timestamps(changed: u64) -> Timestamps {
    let since = i128::from(changed) - TO_1970;
    let at = Timespec {
        tv_sec: i64::try_from(since.div_euclid(10_000_000)).unwrap_or_default(),
        tv_nsec: i64::try_from(since.rem_euclid(10_000_000) * 100).unwrap_or_default(),
    };
    let stays = Timespec {
        tv_sec: 0,
        tv_nsec: UTIME_OMIT,
    };
    Timestamps {
        last_access: stays,
        last_modification: at,
    }
}

/// The room on the card for copies.
pub fn room(card: impl AsFd) -> Result<u64, Status> {
    let found = fstatvfs(card).map_err(why)?;
    let free = found.f_bavail.saturating_mul(found.f_frsize);
    Ok(free.saturating_sub(KEEPS_FREE))
}

impl Changes {
    pub fn new(processes: PathBuf) -> Self {
        Changes {
            processes,
            uploads: vec![],
            count: 0,
        }
    }

    /// A client is done with this copy. The last one gives it its name; `goes`: it wants it deleted.
    pub fn close(&self, files: &mut Files, upload: Arc<Upload>, goes: bool) -> Result<(), Status> {
        if goes {
            upload.cut();
            return Ok(());
        }
        // not only the last one hears it
        upload.is_well()?;
        if Arc::strong_count(&upload) > 1 {
            return Ok(());
        }
        self.finish(files, &upload)?;
        // `ditto` and other programs copy so, and rename it then
        let path = upload.path();
        if is_hidden(&path) {
            files.know(path);
        }
        Ok(())
    }

    /// Whether this is still the file that the client opened: another client may have put a new one in its place.
    pub fn is_still(files: &mut Files, path: &Path, known: &Meta) -> Result<(), Status> {
        let (_, now) = files.find(&path.join("\\"))?;
        let is_same = (now.size, now.changed) == (known.size, known.changed);
        if now.is_folder == known.is_folder && (now.is_folder || is_same) {
            Ok(())
        } else {
            Err(st::CLOSED)
        }
    }

    fn all(&self) -> impl Iterator<Item = Arc<Upload>> + '_ {
        self.uploads.iter().filter_map(Weak::upgrade)
    }

    /// The one that will have this name. `sent`: with `\` between its parts.
    pub fn pending(&self, sent: &str) -> Option<Arc<Upload>> {
        self.all()
            .filter(|u| !u.state().cut)
            .find(|u| is_same_name(&u.state().path.join("\\"), sent))
    }

    /// Those that will be in this folder.
    pub fn pending_in(&self, folder: &Path) -> Vec<(Box<str>, Meta)> {
        let inside = |u: Arc<Upload>| {
            let path = u.state().path.clone();
            let (name, parent) = path.split_last()?;
            (parent == &folder[..]).then(|| (name.clone(), u.meta()))
        };
        let wanted = self.all().filter(|u| !u.state().cut);
        wanted.filter_map(inside).collect()
    }

    /// `replaces`: the file of this name that is there goes when the new one is whole.
    pub fn upload(
        &mut self,
        files: &Files,
        path: Path,
        replaces: bool,
    ) -> Result<Arc<Upload>, Status> {
        self.uploads.retain(|u| u.strong_count() > 0);
        if self.uploads.len() >= UPLOADS_MAX {
            return Err(st::TOO_MUCH);
        }
        let (name, parent) = path.split_last().ok_or(st::DENIED)?;
        let folder = files.go(&parent.to_vec())?;
        match there(&folder, name)? {
            Some(old) if replaces && is_file(&old) => self.is_free(&old)?,
            Some(_) => return Err(st::EXISTS),
            None => {}
        }
        let room = room(&folder)?;
        if room == 0 {
            return Err(st::DISK_FULL);
        }
        self.count = self.count.wrapping_add(1);
        let temporary = format!("{TEMPORARY}{}-{}", std::process::id(), self.count);
        let file = openat(&folder, os(&temporary), NEW, Mode::from_raw_mode(0o666)).map_err(why)?;
        let upload = Arc::new(Upload(Mutex::new(State {
            folder,
            temporary,
            file: file.into(),
            path,
            replaces,
            end: 0,
            promised: 0,
            fresh: 0,
            room,
            changed: None,
            cut: false,
            failed: None,
            done: false,
        })));
        self.uploads.push(Arc::downgrade(&upload));
        Ok(upload)
    }

    /// For a small change in a file that is there: the new one begins as a copy of it.
    pub fn edit(&mut self, files: &Files, path: Path, known: &Meta) -> Result<Arc<Upload>, Status> {
        // a recording is replaced as a whole, or not at all
        if known.size > EDITS_MAX {
            return Err(st::DENIED);
        }
        let old = files.open(&path, known)?;
        let bytes = read_at(&old, 0, known.size as usize).map_err(|e| why_io(&e))?;
        let upload = self.upload(files, path, true)?;
        upload.write(0, &bytes)?;
        Ok(upload)
    }

    pub fn new_folder(&self, files: &mut Files, path: &Path) -> Result<Meta, Status> {
        let (name, parent) = path.split_last().ok_or(st::DENIED)?;
        // one that is deeper would not be shown
        if parent.len() >= LEVELS {
            return Err(st::DENIED);
        }
        let folder = files.go(&parent.to_vec())?;
        if there(&folder, name)?.is_some() {
            return Err(st::EXISTS);
        }
        mkdirat(&folder, os(name), Mode::from_raw_mode(0o777)).map_err(why)?;
        fsync(&folder).map_err(why)?;
        files.forget();
        crate::files::below(&folder, name, path).ok_or(st::CARD)
    }

    /// Whether it can go. A client asks first, and deletes when it closes.
    pub fn can_go(&self, files: &Files, path: &Path) -> Result<(), Status> {
        let (name, parent) = path.split_last().ok_or(st::DENIED)?;
        let folder = files.go(&parent.to_vec())?;
        let stat = there(&folder, name)?.ok_or(st::NOT_FOUND)?;
        if is_file(&stat) {
            return self.is_free(&stat);
        }
        let inside = openat(&folder, os(name), FOLDER, Mode::empty()).map_err(why)?;
        for item in Dir::read_from(&inside).map_err(why)? {
            let item = item.map_err(why)?;
            if !matches!(item.file_name().to_bytes(), b"." | b"..") {
                return Err(st::NOT_EMPTY);
            }
        }
        Ok(())
    }

    pub fn delete(&self, files: &mut Files, path: &Path) -> Result<(), Status> {
        self.can_go(files, path)?;
        let (name, parent) = path.split_last().ok_or(st::DENIED)?;
        let folder = files.go(&parent.to_vec())?;
        let stat = there(&folder, name)?.ok_or(st::NOT_FOUND)?;
        let how = if is_file(&stat) {
            AtFlags::empty()
        } else {
            AtFlags::REMOVEDIR
        };
        unlinkat(&folder, os(name), how).map_err(why)?;
        files.forget();
        fsync(&folder).map_err(why)
    }

    /// `replace`: the client asked for it to take the place of the file that is there.
    pub fn rename(
        &self,
        files: &mut Files,
        from: &Path,
        to: &Path,
        replace: bool,
    ) -> Result<(), Status> {
        let (name, parent) = from.split_last().ok_or(st::DENIED)?;
        let (new, new_parent) = to.split_last().ok_or(st::DENIED)?;
        let (folder, new_folder) = (files.go(&parent.to_vec())?, files.go(&new_parent.to_vec())?);
        let stat = there(&folder, name)?.ok_or(st::NOT_FOUND)?;
        if is_file(&stat) {
            self.is_free(&stat)?;
        } else {
            // not into itself, and not deeper, where a part of it would not be shown any more
            if to.len() > from.len() {
                return Err(st::DENIED);
            }
            let is_inside = |u: Arc<Upload>| u.state().path.starts_with(from);
            if self.all().any(is_inside)
                || self.others_open(card(&stat), &|m| m.is_file() && m.dev() == card(&stat))
            {
                return Err(st::IN_USE);
            }
        }
        match there(&new_folder, new)? {
            None => move_new(&folder, name, &new_folder, new)?,
            Some(old) => {
                // other letter case, the same file
                let is_same = (old.st_dev, old.st_ino) == (stat.st_dev, stat.st_ino);
                if !is_same {
                    if !replace {
                        return Err(st::EXISTS);
                    }
                    if !is_file(&old) || !is_file(&stat) {
                        return Err(st::DENIED);
                    }
                    self.is_free(&old)?;
                }
                renameat(&folder, os(name), &new_folder, os(new)).map_err(why)?;
            }
        }
        files.forget();
        if is_hidden(to) {
            files.know(to.clone());
        }
        fsync(&folder).map_err(why)?;
        fsync(&new_folder).map_err(why)
    }

    /// The same for one that is still on its way.
    pub fn rename_upload(
        &self,
        files: &Files,
        upload: &Upload,
        to: Path,
        replace: bool,
    ) -> Result<(), Status> {
        let (name, parent) = to.split_last().ok_or(st::DENIED)?;
        let folder = files.go(&parent.to_vec())?;
        let old = there(&folder, name)?;
        match old {
            Some(old) if replace && is_file(&old) => self.is_free(&old)?,
            Some(_) => return Err(st::EXISTS),
            None => {}
        }
        let mut state = upload.state();
        let temporary = state.temporary.clone();
        match move_new(&state.folder, &temporary, &folder, &temporary) {
            // nobody else has such a name: it is in this folder already
            Ok(()) | Err(st::EXISTS) => {}
            Err(e) => return Err(e),
        }
        (state.folder, state.path, state.replaces) = (folder, to, old.is_some());
        Ok(())
    }

    pub fn set_time(&self, files: &Files, path: &Path, changed: u64) -> Result<(), Status> {
        let (name, parent) = path.split_last().ok_or(st::DENIED)?;
        let folder = files.go(&parent.to_vec())?;
        let stat = there(&folder, name)?.ok_or(st::NOT_FOUND)?;
        if is_file(&stat) {
            self.is_free(&stat)?;
        }
        let times = timestamps(changed);
        utimensat(&folder, os(name), &times, AtFlags::SYMLINK_NOFOLLOW).map_err(why)
    }

    /// It gets its real name.
    fn finish(&self, files: &mut Files, upload: &Upload) -> Result<(), Status> {
        let mut state = upload.state();
        if let Some(status) = state.failed {
            return Err(status);
        }
        if state.cut || state.done {
            return Ok(());
        }
        if state.promised > state.end {
            if state.promised - state.end > MISSING_MAX {
                state.cut = true;
                return Err(st::CARD);
            }
            state.file.set_len(state.promised).map_err(|e| why_io(&e))?;
        }
        if let Some(changed) = state.changed {
            futimens(&state.file, &timestamps(changed)).map_err(why)?;
        }
        fsync(&state.file).map_err(why)?;
        let name = state.path.last().ok_or(st::DENIED)?.clone();
        let old = there(&state.folder, &name)?;
        match old {
            Some(old) if state.replaces && is_file(&old) => {
                self.is_free(&old)?;
                renameat(
                    &state.folder,
                    os(&state.temporary),
                    &state.folder,
                    os(&name),
                )
                .map_err(why)?;
            }
            _ => move_new(&state.folder, &state.temporary, &state.folder, &name)?,
        }
        state.done = true;
        files.forget();
        fsync(&state.folder).map_err(why)
    }

    /// An error: another program has this file open, such as the player.
    fn is_free(&self, stat: &Stat) -> Result<(), Status> {
        let this = (card(stat), number(stat));
        if self.others_open(card(stat), &|m| (m.dev(), m.ino()) == this) {
            Err(st::IN_USE)
        } else {
            Ok(())
        }
    }

    fn others_open(&self, on: u64, which: &dyn Fn(&Metadata) -> bool) -> bool {
        busy::is_open(&self.processes, on, which)
    }
}

// the types differ between systems
fn card(stat: &Stat) -> u64 {
    crate::files::unsigned(i128::from(stat.st_dev))
}

fn number(stat: &Stat) -> u64 {
    crate::files::unsigned(i128::from(stat.st_ino))
}

/// What an earlier copy left behind goes: the goggles may have lost their power in the middle of it.
pub fn sweep(files: &Files) {
    if let Ok(root) = files.root() {
        sweep_below(&root, 0);
    }
}

fn sweep_below(folder: &OwnedFd, level: usize) {
    let Ok(items) = Dir::read_from(folder) else {
        return;
    };
    for item in items.flatten() {
        let Ok(name) = item.file_name().to_str() else {
            continue;
        };
        if name.starts_with(TEMPORARY) {
            // the next start tries again
            let _ = unlinkat(folder, os(name), AtFlags::empty());
        } else if level < LEVELS && part_ok(name.as_bytes()) {
            if let Ok(below) = openat(folder, os(name), FOLDER, Mode::empty()) {
                sweep_below(&below, level + 1);
            }
        }
    }
}

impl Upload {
    /// One that panicked while it had it is the end of the server anyway.
    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What it will be.
    pub fn path(&self) -> Path {
        self.state().path.clone()
    }

    fn is_well(&self) -> Result<(), Status> {
        self.state().failed.map_or(Ok(()), Err)
    }

    pub fn meta(&self) -> Meta {
        let state = self.state();
        let now = fstat(&state.file).map_or(0, |s| {
            windows_time(i128::from(s.st_mtime), i128::from(s.st_mtime_nsec))
        });
        let size = state.end.max(state.promised);
        Meta {
            is_folder: false,
            size,
            on_card: size,
            changed: state.changed.unwrap_or(now),
            id: id(&state.path),
        }
    }

    /// After an error it is not whole, whatever the client does then.
    pub fn write(&self, at: u64, bytes: &[u8]) -> Result<(), Status> {
        let mut state = self.state();
        let done = state.write(at, bytes);
        state.failed = state.failed.or(done.err());
        done
    }

    pub fn read(&self, at: u64, count: usize) -> Result<Vec<u8>, Status> {
        let state = self.state();
        let left = usize::try_from(state.end.saturating_sub(at)).unwrap_or(usize::MAX);
        read_at(&state.file, at, count.min(left)).map_err(|e| why_io(&e))
    }

    pub fn flush(&self) -> Result<(), Status> {
        self.state().file.sync_data().map_err(|e| why_io(&e))
    }

    /// The client says how long it will be. Nothing is written yet; but it hears now when there is no room.
    pub fn set_size(&self, size: u64) -> Result<(), Status> {
        let mut state = self.state();
        if size < state.end {
            state.file.set_len(size).map_err(|e| why_io(&e))?;
            state.end = size;
        } else if size - state.end > room(&state.file)? {
            return Err(st::DISK_FULL);
        }
        state.promised = size;
        Ok(())
    }

    pub fn has_room(&self, size: u64) -> Result<(), Status> {
        let state = self.state();
        if size.saturating_sub(state.end) > room(&state.file)? {
            return Err(st::DISK_FULL);
        }
        Ok(())
    }

    pub fn set_time(&self, changed: u64) {
        self.state().changed = Some(changed);
    }

    /// The client wants it deleted.
    pub fn cut(&self) {
        self.state().cut = true;
    }

    /// A connection that had it open is gone. Another one may still have it, and must not hear that all is well.
    pub fn broke_off(&self) {
        let mut state = self.state();
        state.cut = true;
        state.failed = state.failed.or(Some(st::CARD));
    }
}

impl State {
    fn write(&mut self, at: u64, bytes: &[u8]) -> Result<(), Status> {
        if let Some(status) = self.failed {
            return Err(status);
        }
        let long = bytes.len() as u64;
        let end = at.checked_add(long).ok_or(st::INVALID)?;
        if at > self.end.saturating_add(HOLE_MAX) {
            return Err(st::NOT_SUPPORTED);
        }
        let more = end.saturating_sub(self.end);
        if more > self.room {
            self.room = room(&self.file)?;
            if more > self.room {
                return Err(st::DISK_FULL);
            }
        }
        self.file.write_all_at(bytes, at).map_err(|e| why_io(&e))?;
        self.room -= more;
        self.end = self.end.max(end);
        self.fresh += long;
        if self.fresh >= AT_ONCE {
            self.fresh = 0;
            self.file.sync_data().map_err(|e| why_io(&e))?;
            crate::files::forget_all(&self.file);
            self.room = room(&self.file)?;
        }
        Ok(())
    }
}

impl Drop for State {
    fn drop(&mut self) {
        if !self.done {
            // it stays when the card is gone: the next start removes it
            let _ = unlinkat(&self.folder, os(&self.temporary), AtFlags::empty());
        }
    }
}
