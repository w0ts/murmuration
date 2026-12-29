//! DJI's video library, loaded while it runs: nothing of it is built in or shipped. It has no public header; the shapes
//! below are the ones that the original of the Screen share plugin found out.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::mem::transmute;
use std::sync::Mutex;

const LIBRARIES: [&CStr; 3] = [
    c"/system/lib64/libmdcbuffer.so",
    c"/system/lib64/libmdcclient.so",
    c"/system/lib64/libduml_hal.so",
];

/// `mdc_channel_attr_t`
#[repr(C)]
pub struct ChannelAttr {
    pub kind: i32,
    pub pad: i32,
    pub name: *const c_char,
    pub device: *const c_char,
    pub id: i32,
    pub priority: i32,
    pub periodic: i32,
    pub buffer_type: i32,
    pub buffer_size: u64,
    pub buffer_size2: u64,
    pub buffers: u64,
    pub receives_async: u8,
    pub flags: [u8; 7],
}
const _: () = assert!(size_of::<ChannelAttr>() == 0x48);

pub type OnBuffer = extern "C" fn(*mut c_void, *mut c_void, c_int, *mut c_void);
pub type OnChange = extern "C" fn(*mut c_void, *mut c_void, *mut c_void);
pub type OnStatus = extern "C" fn(c_int, *mut c_void);

/// `mdc_receiver_attr_t`
#[repr(C)]
pub struct ReceiverAttr {
    pub name: *const c_char,
    pub channel: *mut c_void,
    pub on_buffer: OnBuffer,
    pub unused: [*mut c_void; 2],
    pub on_change: OnChange,
    pub context: *mut c_void,
}
const _: () = assert!(size_of::<ReceiverAttr>() == 0x38);

type Connect = unsafe extern "C" fn(c_int, OnStatus, *mut c_void, *mut *mut c_void) -> c_int;
type WithOne = unsafe extern "C" fn(*mut c_void) -> c_int;
type FindChannel = unsafe extern "C" fn(*mut c_void, *mut ChannelAttr, *mut *mut c_void) -> c_int;
type CreateReceiver =
    unsafe extern "C" fn(*mut c_void, *mut ReceiverAttr, *mut *mut c_void) -> c_int;
type Describe = unsafe extern "C" fn(*mut c_void, *mut *mut c_void) -> c_int;
type Map = unsafe extern "C" fn(u64, *mut *mut c_void) -> c_int;
type Unmap = unsafe extern "C" fn(u64) -> c_int;

/// Its functions. Each says 0 when it worked.
#[derive(Clone, Copy)]
pub struct Functions {
    pub connect: Connect,
    pub disconnect: WithOne,
    pub channel: FindChannel,
    pub receive: CreateReceiver,
    pub release: WithOne,
    pub encoded: Describe,
    pub picture: Describe,
    pub map: Map,
    pub unmap: Unmap,
}

static LOADED: Mutex<Option<Functions>> = Mutex::new(None);

/// `None` until [`load`] worked.
pub fn loaded() -> Option<Functions> {
    *LOADED.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn load() -> Result<Functions, String> {
    if let Some(functions) = loaded() {
        return Ok(functions);
    }
    for library in LIBRARIES {
        // SAFETY: the path is a C string. The library's own start code runs, as in DJI's programs.
        if unsafe { libc::dlopen(library.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) }.is_null() {
            return Err(format!("Cannot load {}", library.to_string_lossy()));
        }
    }
    // SAFETY: each name is a function of the shape that its field has. The libraries are never unloaded.
    let functions = unsafe {
        Functions {
            connect: transmute::<*mut c_void, Connect>(find(c"mdc_connect")?),
            disconnect: transmute::<*mut c_void, WithOne>(find(c"mdc_service_disconnect")?),
            channel: transmute::<*mut c_void, FindChannel>(find(c"mdc_service_get_channel")?),
            receive: transmute::<*mut c_void, CreateReceiver>(find(
                c"mdc_service_create_receiver",
            )?),
            release: transmute::<*mut c_void, WithOne>(find(c"mdc_receiver_release")?),
            encoded: transmute::<*mut c_void, Describe>(find(c"mdc_buffer_get_dusssb")?),
            picture: transmute::<*mut c_void, Describe>(find(c"mdc_buffer_get_dussfb")?),
            map: transmute::<*mut c_void, Map>(find(c"duss_hal_mem_map")?),
            unmap: transmute::<*mut c_void, Unmap>(find(c"duss_hal_mem_unmap")?),
        }
    };
    *LOADED.lock().unwrap_or_else(|e| e.into_inner()) = Some(functions);
    Ok(functions)
}

/// Never null: a null function pointer would not be a valid one.
fn find(name: &CStr) -> Result<*mut c_void, String> {
    // SAFETY: the name is a C string; it only looks it up.
    let found = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if found.is_null() {
        return Err(format!(
            "{} is missing: is this another DJI firmware?",
            name.to_string_lossy()
        ));
    }
    Ok(found)
}
