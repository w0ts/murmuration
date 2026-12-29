//! What changes something on the card, for one client. Only with the User's leave.

use std::sync::Arc;

use super::disk::extras;
use super::request::*;
use super::{Conn, Handle, Share};
use crate::bytes::{int, long, part, text, Out};
use crate::changes::{hidden_ok, is_hidden, name_ok, time, Changes, Upload};
use crate::files::{id, Path};
use crate::litter::{is_litter, of_litter};
use crate::status::{self as st, Status};

/// What an open says that it did.
const NEW: u32 = 2;
const REPLACED: u32 = 3;
const THERE: u32 = 1;

impl Conn {
    /// 3.3.5.9, for what is new or takes the place of another one. `None`: it is there, and only opened.
    pub(super) fn open_to_change(
        &mut self,
        share: &mut Share,
        request: &Request,
        name: &str,
    ) -> Result<Option<Answer>, Status> {
        const OPEN: u32 = 1;
        const CREATE_NEW: u32 = 2;
        const OPEN_IF: u32 = 3;
        const OVERWRITE: u32 = 4;
        const IS_FOLDER: u32 = 1;
        const DELETES: u32 = 0x1000;
        let (way, options) = (request.int(36)?, request.int(40)?);
        let more = extras(request, share.rights())?;
        let folder = options & IS_FOLDER != 0;
        let changes = share.changes.as_mut().ok_or(st::READ_ONLY)?;
        let last = name.rsplit('\\').next().unwrap_or_default();
        let (handle, how) = if let Some(upload) = changes.pending(name) {
            match way {
                _ if folder => return Err(st::NO_FOLDER_HERE),
                CREATE_NEW => return Err(st::EXISTS),
                OPEN | OPEN_IF => {}
                _ => upload.set_size(0)?,
            }
            (Handle::Upload(upload), THERE)
        } else if is_litter(last) {
            share.files.place(name)?;
            let long = share.litter.get(name).map(<[u8]>::len);
            let how = match (way, long) {
                _ if folder => return Err(st::DENIED),
                (OPEN | OVERWRITE, None) => return Err(st::NOT_FOUND),
                (OPEN | OPEN_IF, Some(_)) => THERE,
                (_, there) => {
                    share.litter.make(name);
                    if there.is_some() {
                        REPLACED
                    } else {
                        NEW
                    }
                }
            };
            let long = if how == THERE {
                long.unwrap_or_default()
            } else {
                0
            };
            let meta = of_litter(long, &share.files.place(name)?);
            let path = name.into();
            (Handle::Litter { path, meta }, how)
        } else {
            let replaces = !matches!(way, OPEN | CREATE_NEW | OPEN_IF);
            match share.files.find(name) {
                Ok((_, meta)) if replaces && meta.is_folder => return Err(st::IS_FOLDER),
                Ok((path, _)) if replaces => {
                    let upload = changes.upload(&share.files, path, true)?;
                    (Handle::Upload(upload), REPLACED)
                }
                Err(st::NOT_FOUND) if way != OPEN && way != OVERWRITE => {
                    let path = share.files.place(name)?;
                    if !name_ok(last) && (folder || !hidden_ok(last)) {
                        return Err(st::BAD_NAME);
                    }
                    if folder {
                        let meta = changes.new_folder(&mut share.files, &path)?;
                        let list = None;
                        (Handle::Folder { path, meta, list }, NEW)
                    } else {
                        let upload = changes.upload(&share.files, path, false)?;
                        (Handle::Upload(upload), NEW)
                    }
                }
                Ok(_) => return Ok(None),
                Err(e) => return Err(e),
            }
        };
        let meta = handle.meta().ok_or(st::INVALID)?;
        let answer = self.opened(handle, &meta, &more, how);
        if options & DELETES != 0 {
            self.goes.extend(answer.handle);
        }
        Ok(Some(answer))
    }

    /// 3.3.5.13
    pub(super) fn write(&mut self, share: &mut Share, request: &Request) -> Done {
        share.changes()?;
        let (at, count, from) = (request.short(2)?, request.int(4)?, request.long(8)?);
        let bytes = request.field(at.into(), count as usize)?;
        let end = from.checked_add(count.into()).ok_or(st::INVALID)?;
        match self.handle(request)? {
            Handle::Litter { path, meta } => {
                share.litter.write(path, from, bytes)?;
                meta.size = meta.size.max(end);
            }
            Handle::Upload(upload) => upload.write(from, bytes)?,
            Handle::File { .. } => self
                .written_anew(share, request, true)?
                .write(from, bytes)?,
            Handle::Folder { .. } | Handle::Pipe(_) => return Err(st::NO_SUCH_REQUEST),
        }
        self.read += bytes.len();
        Ok(Out::default()
            .short(17)
            .short(0)
            .int(count)
            .int(0)
            .int(0)
            .into())
    }

    pub(super) fn flush(&mut self, request: &Request) -> Done {
        if let Ok(Handle::Upload(upload)) = self.handle(request) {
            upload.flush()?;
        }
        Ok(Out::default().short(4).short(0).into())
    }

    /// The client changes a file that is there: the changed one takes its place when it is whole. `keeps`: what is in it.
    fn written_anew(
        &mut self,
        share: &mut Share,
        request: &Request,
        keeps: bool,
    ) -> Result<Arc<Upload>, Status> {
        let changes = share.changes.as_mut().ok_or(st::READ_ONLY)?;
        let handle = self.handle(request)?;
        let (path, meta) = match handle {
            Handle::Upload(upload) => return Ok(upload.clone()),
            Handle::File { path, meta, .. } => (path.clone(), meta.clone()),
            _ => return Err(st::INVALID),
        };
        let upload = match changes.pending(&path.join("\\")) {
            Some(upload) => upload,
            None if keeps => changes.edit(&share.files, path, &meta)?,
            None => changes.upload(&share.files, path, true)?,
        };
        *handle = Handle::Upload(upload.clone());
        Ok(upload)
    }

    /// 3.3.5.21
    pub(super) fn set(&mut self, share: &mut Share, request: &Request) -> Done {
        const FILE: u8 = 1;
        const TIMES: u8 = 4;
        const RENAME: u8 = 10;
        const DELETE: u8 = 13;
        const ROOM: u8 = 19;
        const SIZE: u8 = 20;
        const DELETE_NEW_WAY: u8 = 64;
        const RENAME_NEW_WAY: u8 = 65;
        share.changes()?;
        let (kind, class) = (request.byte(2)?, request.byte(3)?);
        let given = request.field(request.short(8)?.into(), request.int(4)? as usize)?;
        if kind != FILE {
            return Err(st::NOT_SUPPORTED);
        }
        match class {
            TIMES => {
                let changed = long(given, 16).or_invalid()?;
                self.set_time(share, request, changed)?;
            }
            // in both ways its lowest bit says whether to replace
            RENAME | RENAME_NEW_WAY => {
                let replace = given.first().or_invalid()? & 1 != 0;
                let count = int(given, 16).or_invalid()? as usize;
                let name = part(given, 20, count).and_then(text).ok_or(st::BAD_NAME)?;
                let name = name.strip_prefix('\\').unwrap_or(&name);
                self.rename(share, request, name, replace)?;
            }
            DELETE | DELETE_NEW_WAY => {
                let goes = given.first().or_invalid()? & 1 != 0;
                self.set_goes(share, request, goes)?;
            }
            ROOM => {
                let wanted = long(given, 0).or_invalid()?;
                if let Handle::Upload(upload) = self.handle(request)? {
                    upload.has_room(wanted)?;
                }
            }
            SIZE => {
                let size = long(given, 0).or_invalid()?;
                match self.handle(request)? {
                    Handle::Litter { path, meta } => {
                        share.litter.set_size(path, size)?;
                        meta.size = size;
                    }
                    Handle::Upload(upload) => upload.set_size(size)?,
                    Handle::File { meta, .. } if meta.size == size => {}
                    Handle::File { .. } => {
                        self.written_anew(share, request, size != 0)?
                            .set_size(size)?;
                    }
                    Handle::Folder { .. } | Handle::Pipe(_) => return Err(st::INVALID),
                }
            }
            _ => return Err(st::NOT_SUPPORTED),
        }
        Ok(Out::default().short(2).into())
    }

    fn set_time(
        &mut self,
        share: &mut Share,
        request: &Request,
        changed: u64,
    ) -> Result<(), Status> {
        let Some(changed) = time(changed) else {
            return Ok(());
        };
        let of = match self.handle(request)? {
            Handle::Upload(upload) => {
                upload.set_time(changed);
                return Ok(());
            }
            Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } => {
                Changes::is_still(&mut share.files, path, meta)?;
                path.clone()
            }
            Handle::Litter { .. } | Handle::Pipe(_) => return Ok(()),
        };
        share.changes()?.set_time(&share.files, &of, changed)?;
        let (_, now) = share.files.find(&of.join("\\"))?;
        // it is still the same file for all that have it open here
        for handle in self.handles.values_mut() {
            if let Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } = handle {
                if *path == of {
                    meta.changed = now.changed;
                }
            }
        }
        Ok(())
    }

    fn set_goes(&mut self, share: &mut Share, request: &Request, goes: bool) -> Result<(), Status> {
        let id = self.meant(request)?;
        let handle = self.handle(request)?;
        if let Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } = handle {
            if goes {
                Changes::is_still(&mut share.files, path, meta)?;
                share.changes()?.can_go(&share.files, path)?;
            }
        }
        if goes {
            self.goes.insert(id);
        } else {
            self.goes.remove(&id);
        }
        Ok(())
    }

    fn rename(
        &mut self,
        share: &mut Share,
        request: &Request,
        name: &str,
        replace: bool,
    ) -> Result<(), Status> {
        let to = share.files.place(name)?;
        if let Handle::Litter { path, .. } = self.handle(request)? {
            if !to.last().is_some_and(|last| is_litter(last)) {
                return Err(st::DENIED);
            }
            share.litter.rename(path, name);
            *path = name.into();
            return Ok(());
        }
        // a copy with a hidden name may get another one. What has a real name keeps one
        let is_hidden = match self.handle(request)? {
            Handle::Upload(upload) => is_hidden(&upload.path()),
            Handle::File { path, .. } => is_hidden(path),
            _ => false,
        };
        let fits = |name: &str| name_ok(name) || (is_hidden && hidden_ok(name));
        if !to.last().is_some_and(|last| fits(last)) {
            return Err(st::BAD_NAME);
        }
        let changes = share.changes.as_ref().ok_or(st::READ_ONLY)?;
        let coming = changes.pending(name);
        let from = match self.handle(request)? {
            Handle::Upload(upload) => {
                if coming.is_some_and(|other| !Arc::ptr_eq(&other, upload)) {
                    return Err(st::IN_USE);
                }
                return changes.rename_upload(&share.files, upload, to, replace);
            }
            _ if coming.is_some() => return Err(st::IN_USE),
            Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } => {
                Changes::is_still(&mut share.files, path, meta)?;
                path.clone()
            }
            Handle::Litter { .. } | Handle::Pipe(_) => return Err(st::DENIED),
        };
        changes.rename(&mut share.files, &from, &to, replace)?;
        for handle in self.handles.values_mut() {
            if let Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } = handle {
                if let Some(below) = path.strip_prefix(&from[..]) {
                    let new: Path = to.iter().chain(below).cloned().collect();
                    (meta.id, *path) = (id(&new), new);
                }
            }
        }
        Ok(())
    }

    /// The last one that closes a copy gives it its real name.
    pub(super) fn end_change(
        &mut self,
        share: &mut Share,
        handle: Handle,
        goes: bool,
    ) -> Result<(), Status> {
        let Some(changes) = &share.changes else {
            return Ok(());
        };
        match handle {
            Handle::Litter { path, .. } if goes => share.litter.remove(&path),
            Handle::Upload(upload) => changes.close(&mut share.files, upload, goes)?,
            Handle::File { path, meta, .. } | Handle::Folder { path, meta, .. } if goes => {
                Changes::is_still(&mut share.files, &path, &meta)?;
                changes.delete(&mut share.files, &path)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// All of them, because the client is gone. A copy that it did not close is not whole.
    pub(super) fn let_go(&mut self) {
        for handle in self.handles.values() {
            if let Handle::Upload(upload) = handle {
                upload.broke_off();
            }
        }
        self.handles.clear();
        self.goes.clear();
    }
}
