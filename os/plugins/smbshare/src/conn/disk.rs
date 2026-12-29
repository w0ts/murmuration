//! The files, the folders and the pipe of one client. What changes something is in `write.rs`; without the User's leave it is
//! refused.

use std::time::Instant;

use super::request::*;
use super::{
    Conn, Handle, List, Share, HANDLES_MAX, LISTS_MAX, OPEN_MAX, OTHER_MAX, READ_MAX, TALK,
};
use crate::bytes::{int, len32, long, part, short, utf16, Out};
use crate::files::{self, Meta, Wanted};
use crate::litter::{is_litter, of_litter};
use crate::status::{self as st, Status};
use crate::{changes, info, rpc};

/// What an open says that it did.
const THERE: u32 = 1;

impl Conn {
    /// 3.3.5.9
    pub(super) fn open(&mut self, share: &mut Share, request: &Request) -> Done {
        const WRITES: u32 = 0x5000_0000 | 0x0100_0000 | 0x000d_0000 | 0x0000_0156;
        const DELETES: u32 = 0x1000;
        const OPEN: u32 = 1;
        const CREATE_NEW: u32 = 2;
        const OPEN_IF: u32 = 3;
        const OVERWRITE: u32 = 4;
        let (wants, way, options) = (request.int(24)?, request.int(36)?, request.int(40)?);
        let name = request.text(44)?;
        let name = name.strip_prefix('\\').unwrap_or(&name);
        if self.handles.len() >= HANDLES_MAX {
            return Err(st::TOO_MUCH);
        }
        if share.changes.is_some() {
            if let Some(answer) = self.open_to_change(share, request, name)? {
                return Ok(answer);
            }
        }
        let (path, meta) = match share.files.find(name) {
            Err(st::NOT_FOUND) if way != OPEN && way != OVERWRITE => return Err(st::READ_ONLY),
            found => found?,
        };
        match way {
            OPEN | OPEN_IF => {}
            CREATE_NEW => return Err(st::EXISTS),
            _ => return Err(st::READ_ONLY),
        }
        if share.changes.is_none() && (wants & WRITES != 0 || options & DELETES != 0) {
            return Err(st::DENIED);
        }
        match (options & 0x41, meta.is_folder) {
            (0x40, true) => return Err(st::IS_FOLDER),
            (0x01, false) => return Err(st::NO_FOLDER_HERE),
            _ => {}
        }
        if options & DELETES != 0 {
            share.changes()?.can_go(&share.files, &path)?;
        }
        let extras = extras(request, share.rights())?;
        let handle = if meta.is_folder {
            Handle::Folder {
                path,
                meta: meta.clone(),
                list: None,
            }
        } else {
            Handle::File {
                path,
                meta: meta.clone(),
                open: None,
            }
        };
        let answer = self.opened(handle, &meta, &extras, THERE);
        if options & DELETES != 0 {
            self.goes.extend(answer.handle);
        }
        Ok(answer)
    }

    /// `how`: it was there, or it is new.
    pub(super) fn opened(
        &mut self,
        handle: Handle,
        meta: &Meta,
        extras: &[u8],
        how: u32,
    ) -> Answer {
        let id = self.new_number();
        self.handles.insert(id, handle);
        let place = if extras.is_empty() {
            0
        } else {
            HEAD as u32 + 88
        };
        // no promise that nobody else changes it
        let out = Out::default()
            .short(89)
            .short(0)
            .int(how)
            .put(&info::times(meta));
        let out = out
            .long(meta.on_card)
            .long(meta.size)
            .int(info::attributes(meta))
            .int(0);
        let out = out
            .long(id)
            .long(id)
            .int(place)
            .int(len32(extras))
            .put(extras);
        Answer {
            handle: Some(id),
            ..out.into()
        }
    }

    pub(super) fn open_pipe(&mut self, request: &Request) -> Done {
        let name = request.text(44)?;
        if !name
            .trim_start_matches('\\')
            .eq_ignore_ascii_case(rpc::NAME)
        {
            return Err(st::NOT_FOUND);
        }
        if self.handles.len() >= HANDLES_MAX {
            return Err(st::TOO_MUCH);
        }
        let meta = Meta {
            is_folder: false,
            size: 0,
            on_card: 0,
            changed: 0,
            id: 1,
        };
        Ok(self.opened(Handle::Pipe(vec![]), &meta, &[], THERE))
    }

    /// Which file a request means: the one it names, or that of the request before.
    pub(super) fn meant(&self, request: &Request) -> Result<u64, Status> {
        let at = match request.command {
            CLOSE | FLUSH | IOCTL | QUERY_DIRECTORY => 8,
            READ | WRITE | SET_INFO => 16,
            QUERY_INFO => 24,
            _ => return Err(st::INVALID),
        };
        let (kept, id) = (request.long(at)?, request.long(at + 8)?);
        match request.handle {
            Some(before) if (kept, id) == (u64::MAX, u64::MAX) => before,
            _ if kept == id => Ok(id),
            _ => Err(st::CLOSED),
        }
    }

    pub(super) fn handle(&mut self, request: &Request) -> Result<&mut Handle, Status> {
        let id = self.meant(request)?;
        self.handles.get_mut(&id).ok_or(st::CLOSED)
    }

    pub(super) fn close(&mut self, share: &mut Share, request: &Request) -> Done {
        let id = self.meant(request)?;
        let handle = self.handles.remove(&id).ok_or(st::CLOSED)?;
        let goes = self.goes.remove(&id);
        let meta = handle.meta();
        self.end_change(share, handle, goes)?;
        let out = Out::default().short(60);
        Ok(match meta {
            Some(meta) if request.short(2)? & 1 != 0 => {
                let out = out.short(1).int(0).put(&info::times(&meta));
                out.long(meta.on_card)
                    .long(meta.size)
                    .int(info::attributes(&meta))
                    .into()
            }
            _ => out.zeros(58).into(),
        })
    }

    pub(super) fn read(&mut self, share: &mut Share, request: &Request) -> Done {
        let (wanted, from) = (request.int(4)?, request.long(8)?);
        let least = request.int(32)?;
        self.make_room(self.meant(request)?);
        let bytes = match self.handle(request)? {
            Handle::Folder { .. } => return Err(st::NO_SUCH_REQUEST),
            Handle::Litter { path, .. } => {
                let all = share.litter.get(path).unwrap_or_default();
                let rest = usize::try_from(from).ok().and_then(|from| all.get(from..));
                let rest = rest.unwrap_or_default();
                rest[..rest.len().min(wanted as usize)].to_vec()
            }
            Handle::Upload(upload) => {
                let bytes = upload.read(from, wanted.min(READ_MAX) as usize)?;
                self.read += bytes.len();
                bytes
            }
            Handle::Pipe(waiting) => {
                let count = waiting.len().min(wanted as usize);
                waiting.drain(..count).collect()
            }
            Handle::File { path, meta, open } => {
                if wanted > READ_MAX {
                    return Err(st::INVALID);
                }
                let left = meta.size.saturating_sub(from);
                let count = left.min(wanted.into()) as usize;
                if open.is_none() {
                    *open = Some((share.files.open(path, meta)?, Instant::now()));
                }
                let (file, used) = open.as_mut().ok_or(st::CLOSED)?;
                *used = Instant::now();
                let bytes = files::read_at(file, from, count).map_err(|_| st::CARD)?;
                files::forget_behind(file, from);
                // also when the client does not get them
                self.read += bytes.len();
                bytes
            }
        };
        if (bytes.is_empty() && wanted != 0) || bytes.len() < least as usize {
            return Err(st::END_OF_FILE);
        }
        let out = Out::default().short(17).byte(HEAD as u8 + 16).byte(0);
        Ok(out.int(len32(&bytes)).int(0).int(0).put(&bytes).into())
    }

    /// For one more open file: the one that was not read for the longest time is closed until it is read again.
    fn make_room(&mut self, but: u64) {
        let open = |(id, h): (&u64, &Handle)| match h {
            Handle::File { open, .. } if *id != but => open.as_ref().map(|(_, used)| (*used, *id)),
            _ => None,
        };
        let mut all: Vec<_> = self.handles.iter().filter_map(open).collect();
        all.sort_unstable();
        for (_, id) in all.iter().take((all.len() + 1).saturating_sub(OPEN_MAX)) {
            if let Some(Handle::File { open, .. }) = self.handles.get_mut(id) {
                *open = None;
            }
        }
    }

    pub(super) fn write_pipe(&mut self, share: &Share, request: &Request) -> Done {
        let (at, count) = (request.short(2)?.into(), request.int(4)?);
        let message = request.field(at, count as usize)?;
        let Handle::Pipe(waiting) = self.handle(request)? else {
            return Err(st::NO_SUCH_REQUEST);
        };
        *waiting = rpc::answer(message, &share.host).ok_or(st::INVALID)?;
        Ok(Out::default()
            .short(17)
            .short(0)
            .int(count)
            .int(0)
            .int(0)
            .into())
    }

    /// 3.3.5.18
    pub(super) fn list(&mut self, share: &mut Share, request: &Request) -> Done {
        const RESTART: u8 = 1;
        const ONE: u8 = 2;
        const REOPEN: u8 = 0x10;
        let (class, flags) = (request.byte(2)?, request.byte(3)?);
        let name_at = info::name_at(class).ok_or(st::NOT_A_CLASS)?;
        let room = request.int(28)?.min(OTHER_MAX) as usize;
        let wanted = request.text(24)?;
        let litter = is_litter(&wanted).then(|| wanted.clone());
        let wanted = Wanted::new(&wanted).ok_or(st::BAD_NAME)?;
        let lists = self
            .handles
            .values()
            .filter(|h| matches!(h, Handle::Folder { list: Some(_), .. }))
            .count();
        let Handle::Folder { path, meta, list } = self.handle(request)? else {
            return Err(st::INVALID);
        };
        // on their way to the card
        let changes = share.changes.as_ref();
        let mut coming = changes.map_or(vec![], |c| c.pending_in(path));
        // only for who asks for just this one
        if let Some(name) = litter {
            let mut whole = path.clone();
            whole.push(name.as_str().into());
            if let Some(bytes) = share.litter.get(&whole.join("\\")) {
                coming.push((name.into(), of_litter(bytes.len(), &whole)));
            }
        }
        if list.is_none() && lists >= LISTS_MAX {
            return Err(st::TOO_MUCH);
        }
        let is_new = list.is_none() || flags & (RESTART | REOPEN) != 0;
        if is_new {
            let mut names = share.files.list(path)?;
            if !coming.is_empty() {
                let new = coming.iter().map(|(name, _)| name);
                let new = new.filter(|name| !names.contains(name)).cloned();
                names = names.iter().cloned().chain(new).collect();
            }
            *list = Some(List {
                names,
                wanted,
                at: 0,
            });
        }
        let list = list.as_mut().ok_or(st::INVALID)?;
        let folder = share.files.go(path)?;
        let (mut out, mut last): (Vec<u8>, usize) = (vec![], 0);
        while let Some(name) = list.name() {
            let is_dots = list.at < 2;
            if !files::fits(name, &list.wanted) {
                list.at += 1;
                continue;
            }
            let found = if is_dots {
                Some(meta.clone())
            } else if let Some((_, meta)) = coming.iter().find(|(n, _)| **n == *name) {
                Some(meta.clone())
            } else {
                let mut whole = path.clone();
                whole.push(name.into());
                files::below(&folder, name, &whole)
            };
            // gone meanwhile
            let Some(found) = found else {
                list.at += 1;
                continue;
            };
            let entry = info::entry(class, name, &found);
            let begins = out.len().next_multiple_of(8);
            if begins + entry.len() > room {
                if out.is_empty() {
                    return Err(if room < name_at {
                        st::WRONG_LENGTH
                    } else {
                        st::TOO_SMALL
                    });
                }
                break;
            }
            if !out.is_empty() {
                let far = u32::try_from(begins - last).unwrap_or_default();
                out[last..last + 4].copy_from_slice(&far.to_le_bytes());
            }
            out.resize(begins, 0);
            out.extend(entry);
            last = begins;
            list.at += 1;
            if flags & ONE != 0 {
                break;
            }
        }
        if out.is_empty() {
            return Err(if is_new {
                st::NO_SUCH_FILE
            } else {
                st::NO_MORE_FILES
            });
        }
        Ok(with_buffer(&out))
    }

    /// 3.3.5.20
    pub(super) fn tell(&mut self, share: &Share, request: &Request) -> Done {
        const FILE: u8 = 1;
        const CARD: u8 = 2;
        const RIGHTS: u8 = 3;
        let (kind, class, room) = (request.byte(2)?, request.byte(3)?, request.int(4)? as usize);
        let pipe = Meta {
            is_folder: false,
            size: 0,
            on_card: 0,
            changed: 0,
            id: 1,
        };
        let found = self.handle(request)?.meta();
        let (meta, is_pipe) = found.map_or((pipe, true), |meta| (meta, false));
        let told = match kind {
            FILE => info::of_file(class, &meta, share.rights()),
            CARD if !is_pipe => info::of_card(
                class,
                room_on(share),
                share.started,
                share.changes.is_none(),
            ),
            RIGHTS if !is_pipe => {
                let rights = info::rights(share.rights());
                // it asks again with that much room
                if room < rights.len() {
                    return Err(st::TOO_SMALL);
                }
                Some(rights)
            }
            _ => return Err(st::NOT_SUPPORTED),
        };
        let mut told = told.ok_or(st::NOT_A_CLASS)?;
        let is_cut = told.len() > room;
        if is_cut && room < 8 {
            return Err(st::WRONG_LENGTH);
        }
        told.truncate(room);
        let status = if is_cut { st::CUT } else { st::OK };
        Ok(Answer {
            status,
            ..with_buffer(&told)
        })
    }

    /// Writes to the pipe and fetches the answer.
    pub(super) fn talk(&mut self, share: &Share, request: &Request) -> Done {
        let id = self.meant(request)?;
        let Handle::Pipe(waiting) = self.handle(request)? else {
            return Err(st::NO_SUCH_REQUEST);
        };
        waiting.clear();
        let mut answer = rpc::answer(given(request)?, &share.host).ok_or(st::INVALID)?;
        let room = request.int(44)?.min(OTHER_MAX) as usize;
        let status = if answer.len() > room {
            *waiting = answer.split_off(room);
            st::CUT
        } else {
            st::OK
        };
        Ok(Answer {
            status,
            ..controlled(TALK, id, &answer)
        })
    }
}

pub(super) fn given<'a>(request: &'a Request) -> Result<&'a [u8], Status> {
    request.field(request.int(24)? as usize, request.int(28)? as usize)
}

pub(super) fn controlled(what: u32, handle: u64, out: &[u8]) -> Answer {
    let place = HEAD as u32 + 48;
    let body = Out::default()
        .short(49)
        .short(0)
        .int(what)
        .long(handle)
        .long(handle)
        .int(place)
        .int(0);
    body.int(place)
        .int(len32(out))
        .int(0)
        .int(0)
        .put(out)
        .into()
}

fn with_buffer(bytes: &[u8]) -> Answer {
    Out::default()
        .short(9)
        .short(HEAD as u16 + 8)
        .int(len32(bytes))
        .put(bytes)
        .into()
}
/// What some clients ask along with opening a file: Apple's question what we are, and which rights they have.
pub(super) fn extras(request: &Request, rights: u32) -> Result<Vec<u8>, Status> {
    let mut rest = request.field(request.int(48)? as usize, request.int(52)? as usize)?;
    let mut all: Vec<u8> = vec![];
    let mut last = 0;
    for _ in 0..16 {
        if rest.is_empty() {
            break;
        }
        let next = int(rest, 0).or_invalid()? as usize;
        let (name_at, name_long) = (short(rest, 4).or_invalid()?, short(rest, 6).or_invalid()?);
        let (data_at, data_long) = (short(rest, 10).or_invalid()?, int(rest, 12).or_invalid()?);
        let name = part(rest, name_at.into(), name_long.into()).or_invalid()?;
        let data = part(rest, data_at.into(), data_long as usize).or_invalid()?;
        let answer = match name {
            b"AAPL" => apple(data),
            b"MxAc" => Some(Out::default().int(0).int(rights).0),
            _ => None,
        };
        if let Some(answer) = answer {
            let begins = all.len().next_multiple_of(8);
            if !all.is_empty() {
                let far = u32::try_from(begins - last).unwrap_or_default();
                all[last..last + 4].copy_from_slice(&far.to_le_bytes());
            }
            all.resize(begins, 0);
            let one = Out::default()
                .int(0)
                .short(16)
                .short(4)
                .short(0)
                .short(24)
                .int(len32(&answer));
            all.extend(one.put(name).zeros(4).put(&answer).0);
            last = begins;
        }
        if next == 0 {
            break;
        }
        rest = rest.get(next..).or_invalid()?;
    }
    Ok(all)
}

/// Which of Apple's extras we have: none, only a name for what we are.
fn apple(asked: &[u8]) -> Option<Vec<u8>> {
    const SERVER: u64 = 1;
    const VOLUME: u64 = 2;
    const MODEL: u64 = 4;
    if int(asked, 0)? != 1 {
        return None;
    }
    let wants = long(asked, 8)? & (SERVER | VOLUME | MODEL);
    let mut out = Out::default().int(1).int(0).long(wants);
    if wants & SERVER != 0 {
        out = out.long(0);
    }
    if wants & VOLUME != 0 {
        out = out.long(0);
    }
    if wants & MODEL != 0 {
        let model = utf16(crate::SHARE);
        out = out.int(0).int(len32(&model)).put(&model);
    }
    Some(out.0)
}

fn room_on(share: &Share) -> info::Room {
    let Ok(root) = share.files.root() else {
        return info::Room::default();
    };
    let found = rustix::fs::fstatvfs(&root);
    let mut room = found.map_or(info::Room::default(), |f| info::Room {
        all: f.f_blocks.saturating_mul(f.f_frsize),
        free: f.f_bavail.saturating_mul(f.f_frsize),
    });
    if share.changes.is_some() {
        // what we keep free is not for copies
        room.free = changes::room(&root).unwrap_or_default();
    }
    room
}
