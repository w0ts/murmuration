//! The goggles' video, from DJI's media data channels: DJI's video service hands every frame to whoever receives a
//! channel. It only listens, DJI's own receivers go on.
//!
//! The traits stand for the real thing, [`Dji`], and for what tests put in its place.

use std::ffi::{c_int, c_void, CStr};
use std::ptr::{null_mut, read_unaligned};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::libraries::{self, ChannelAttr, Functions, ReceiverAttr};

pub struct Channel {
    pub name: &'static CStr,
    pub id: i32,
    pub kind: Kind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Encoded,
    Picture,
}

/// The library's description of a buffer. Nothing in it is checked.
#[derive(Clone, Copy, Debug)]
pub enum What {
    /// H.264: `len` bytes from the start. A key frame has its parameters (SPS, PPS) at `extra_at`.
    Encoded {
        len: u32,
        extra_at: u32,
        extra_len: u32,
    },
    Picture(Picture),
}

/// A decoded picture: the brightness from the start, then the colours at `uv_at`, with this many bytes from row to row.
#[derive(Clone, Copy, Debug)]
pub struct Picture {
    pub format: u32,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub uv_stride: u32,
    pub uv_at: u32,
}

pub trait Memory {
    /// `false`, and nothing copied: that is not all inside the buffer.
    fn read(&self, at: usize, into: &mut [u8]) -> bool;
}

/// A buffer that came. It is gone when [`Receive::came`] returns.
pub trait Buffer {
    fn what(&self) -> What;
    /// `false`: its memory cannot be reached, `read` was not called.
    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool;
    /// Login data may be in it, or in one that it needs. DJI's service does not say it: `plugins/share` does.
    fn is_secret(&self) -> bool {
        false
    }
}

/// Called on threads of the library, also at the same time.
pub trait Receive: Send + Sync {
    fn came(&self, buffer: &dyn Buffer);
    /// DJI's video service ended: nothing comes any more.
    fn died(&self);
}

pub trait Media: Send + Sync {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String>;
}

/// Dropping it ends it.
pub trait Service {
    /// In place of the channel before.
    fn receive(&mut self, channel: &Channel) -> Result<(), String>;
    /// Why it ended by itself, for the user. `None`: it does not say.
    fn why(&self) -> Option<String> {
        None
    }
}

/// DJI's own service. One at a time in a process. With our name there: each plugin needs its own.
pub struct Dji(pub &'static CStr);

const DEVICE: &CStr = c"local_mdc";
const PRIORITY: i32 = 2;
const PERIODIC: i32 = 10;
const BUFFER_SIZE: u64 = 816;
const BUFFER_SIZE2: u64 = 16384;
const BUFFERS: u64 = 4;
const SERVICE_DIED: c_int = 1;

/// Who gets what comes. Not handed to the library as its context: a call can still run after its receiver is released.
static RECEIVING: Mutex<Option<Receiving>> = Mutex::new(None);

#[derive(Clone)]
struct Receiving {
    functions: Functions,
    to: Arc<dyn Receive>,
    /// `None`: between two channels.
    kind: Option<Kind>,
}

fn receiving() -> MutexGuard<'static, Option<Receiving>> {
    RECEIVING.lock().unwrap_or_else(|e| e.into_inner())
}

struct Connection {
    functions: Functions,
    name: &'static CStr,
    service: *mut c_void,
    receiver: *mut c_void,
}

impl Media for Dji {
    fn connect(&self, to: Arc<dyn Receive>) -> Result<Box<dyn Service>, String> {
        Ok(Box::new(Connection::new(libraries::load()?, self.0, to)?))
    }
}

impl Connection {
    fn new(
        functions: Functions,
        name: &'static CStr,
        to: Arc<dyn Receive>,
    ) -> Result<Self, String> {
        let mut now = receiving();
        if now.is_some() {
            return Err("The video is in use already".into());
        }
        *now = Some(Receiving {
            functions,
            to,
            kind: None,
        });
        drop(now);
        let mut service = null_mut();
        // SAFETY: the shape is the library's; `on_status` needs no context, and `service` is there for the answer.
        if unsafe { (functions.connect)(0, on_status, null_mut(), &mut service) } != 0
            || service.is_null()
        {
            *receiving() = None;
            return Err("Cannot reach DJI's video service".into());
        }
        Ok(Connection {
            functions,
            name,
            service,
            receiver: null_mut(),
        })
    }

    fn set_kind(kind: Option<Kind>) {
        if let Some(now) = receiving().as_mut() {
            now.kind = kind;
        }
    }

    fn release(&mut self) {
        Self::set_kind(None);
        if !self.receiver.is_null() {
            // SAFETY: the library gave this receiver, and it is released once: it is forgotten below.
            unsafe { (self.functions.release)(self.receiver) };
            self.receiver = null_mut();
        }
    }
}

impl Service for Connection {
    fn receive(&mut self, channel: &Channel) -> Result<(), String> {
        self.release();
        let name = channel.name.to_string_lossy();
        let mut attr = ChannelAttr {
            kind: 0,
            pad: 0,
            name: channel.name.as_ptr(),
            device: DEVICE.as_ptr(),
            id: channel.id,
            priority: PRIORITY,
            periodic: PERIODIC,
            buffer_type: i32::from(channel.kind == Kind::Encoded),
            buffer_size: BUFFER_SIZE,
            buffer_size2: BUFFER_SIZE2,
            buffers: BUFFERS,
            receives_async: 1,
            flags: [0; 7],
        };
        let mut found = null_mut();
        // SAFETY: the service is connected; the attributes and the answer live through the call, the names forever.
        if unsafe { (self.functions.channel)(self.service, &mut attr, &mut found) } != 0
            || found.is_null()
        {
            return Err(format!("The channel {name} is not available"));
        }
        let on_buffer = match channel.kind {
            Kind::Encoded => on_encoded,
            Kind::Picture => on_picture,
        };
        let mut attr = ReceiverAttr {
            name: self.name.as_ptr(),
            channel: found,
            on_buffer,
            unused: [null_mut(); 2],
            on_change,
            context: null_mut(),
        };
        Self::set_kind(Some(channel.kind));
        // SAFETY: as above; the functions it will call are always there and need no context.
        if unsafe { (self.functions.receive)(self.service, &mut attr, &mut self.receiver) } != 0 {
            self.receiver = null_mut();
            Self::set_kind(None);
            return Err(format!("The channel {name} cannot be received"));
        }
        Ok(())
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.release();
        // SAFETY: the library gave this service, it has no receiver any more, and nobody can use it after this.
        unsafe { (self.functions.disconnect)(self.service) };
        *receiving() = None;
    }
}

extern "C" fn on_status(status: c_int, _: *mut c_void) {
    let now = receiving().clone();
    if let Some(now) = now.filter(|_| status == SERVICE_DIED) {
        now.to.died();
    }
}

extern "C" fn on_change(_: *mut c_void, _: *mut c_void, _: *mut c_void) {}

extern "C" fn on_encoded(_: *mut c_void, buffer: *mut c_void, _: c_int, _: *mut c_void) {
    came(Kind::Encoded, buffer);
}

extern "C" fn on_picture(_: *mut c_void, buffer: *mut c_void, _: c_int, _: *mut c_void) {
    came(Kind::Picture, buffer);
}

fn came(kind: Kind, buffer: *mut c_void) {
    let now = receiving().clone();
    let Some(now) = now.filter(|now| now.kind == Some(kind)) else {
        return;
    };
    let functions = now.functions;
    let describe = if kind == Kind::Encoded {
        functions.encoded
    } else {
        functions.picture
    };
    let mut description = null_mut();
    // SAFETY: the library just handed over this buffer, and it is of this kind: each kind has its own callback.
    if unsafe { describe(buffer, &mut description) } != 0 || description.is_null() {
        return;
    }
    // SAFETY: a description of this kind has all the fields that `new` reads, and lives until the callback returns.
    now.to
        .came(&unsafe { Came::new(functions, kind, description.cast()) });
}

struct Came {
    functions: Functions,
    handle: u64,
    what: What,
    /// The bytes that the description covers. The library does not tell how much memory there really is.
    size: usize,
}

const HANDLE: usize = 0x20;

impl Came {
    /// # Safety
    /// `description` is a `duss_stream_buffer` or a `duss_frame_buffer`, as `kind` says.
    unsafe fn new(functions: Functions, kind: Kind, description: *const u8) -> Self {
        // SAFETY: the caller's promise; the fields lie within both structures and need no alignment here.
        let field = |at: usize| unsafe { read_unaligned(description.add(at).cast::<u32>()) };
        // SAFETY: the same.
        let handle = unsafe { read_unaligned(description.add(HANDLE).cast::<u64>()) };
        let end = |at: u32, len: u32| at as usize + len as usize;
        let (what, size) = match kind {
            Kind::Encoded => {
                let (len, extra_at, extra_len) = (field(0x40), field(0x54), field(0x58));
                let extra_end = if extra_len == 0 {
                    0
                } else {
                    end(extra_at, extra_len)
                };
                (
                    What::Encoded {
                        len,
                        extra_at,
                        extra_len,
                    },
                    extra_end.max(len as usize),
                )
            }
            Kind::Picture => {
                let picture = Picture {
                    format: field(0x28),
                    width: field(0x38),
                    height: field(0x3c),
                    stride: field(0x40),
                    uv_stride: field(0x5c),
                    uv_at: field(0x60),
                };
                (What::Picture(picture), picture.size())
            }
        };
        Came {
            functions,
            handle,
            what,
            size,
        }
    }
}

impl Picture {
    /// Up to the last pixel of the last row of the colours.
    fn size(&self) -> usize {
        let rows = (self.height / 2).saturating_sub(1) as usize;
        self.uv_at as usize + rows * self.uv_stride as usize + self.width as usize
    }
}

impl Buffer for Came {
    fn what(&self) -> What {
        self.what
    }

    fn open(&self, read: &mut dyn FnMut(&dyn Memory)) -> bool {
        let mut start = null_mut();
        // SAFETY: the handle is this buffer's, and the buffer is there until the callback returns.
        if unsafe { (self.functions.map)(self.handle, &mut start) } != 0 || start.is_null() {
            return false;
        }
        read(&Mapped {
            start: start.cast(),
            size: self.size,
        });
        // SAFETY: mapped above; `Mapped` was only lent out, so nobody reads it any more.
        unsafe { (self.functions.unmap)(self.handle) };
        true
    }
}

struct Mapped {
    start: *const u8,
    size: usize,
}

impl Memory for Mapped {
    fn read(&self, at: usize, into: &mut [u8]) -> bool {
        if at.checked_add(into.len()).is_none_or(|end| end > self.size) {
            return false;
        }
        // SAFETY: within what the library described, which is all there is to go by; it is mapped while `self` is there,
        // and `into` is memory of ours, so the two do not overlap.
        unsafe {
            self.start
                .add(at)
                .copy_to_nonoverlapping(into.as_mut_ptr(), into.len())
        };
        true
    }
}

/// Ends this process at once if it ever used DJI's library: the library's threads go on after everything is closed, and
/// would run into the memory that a usual exit clears up.
pub fn leave() {
    if libraries::loaded().is_some() {
        // SAFETY: it does not return, and runs nothing of this process.
        unsafe { libc::_exit(0) };
    }
}

#[cfg(test)]
#[path = "mdc_tests.rs"]
mod tests;
