//! The part of DJI's libraries that decodes and shows pictures: its functions. Each says 0 when it worked.

use std::ffi::{c_char, c_int, c_void, CStr};
use std::mem::transmute;
use std::ptr::null_mut;

use home_player::text::log;

use crate::library::{why, Library};
use crate::shapes::{Blend, Device, OnShown};

type Pointer = *mut c_void;

pub struct Hal {
    pub initialize: unsafe extern "C" fn(*mut Device) -> c_int,
    /// Name, what it wants to know, and where the handle goes
    pub device_open: unsafe extern "C" fn(*const c_char, Pointer, *mut Pointer) -> c_int,
    pub device_start: unsafe extern "C" fn(Pointer, Pointer) -> c_int,
    pub device_close: unsafe extern "C" fn(Pointer) -> c_int,
    /// Whose, where the piece goes, bytes, alignment
    pub mem_alloc: unsafe extern "C" fn(Pointer, *mut Pointer, u32, u32, u32, u32) -> c_int,
    pub mem_map: unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int,
    /// A picture to write to, or an encoded one: two pointers, one of them null
    pub decode: unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int,
    pub display_open: unsafe extern "C" fn(Pointer, *mut Pointer, u8) -> c_int,
    pub display_close: unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int,
    pub acquire_plane: unsafe extern "C" fn(Pointer, u8, *mut i8) -> c_int,
    pub release_plane: unsafe extern "C" fn(Pointer, i8) -> c_int,
    pub on_shown: unsafe extern "C" fn(Pointer, i8, OnShown, Pointer) -> c_int,
    pub push_frame: unsafe extern "C" fn(Pointer, i8, Pointer) -> c_int,
    pub set_blending: unsafe extern "C" fn(Pointer, i8, *mut Blend) -> c_int,
}

/// None: it is missing, and the log says so
fn find(library: Library, name: &CStr) -> Option<Pointer> {
    let found = library.find(name).map(|f| f.as_ptr());
    if found.is_none() {
        log(&format!("player: missing {}", name.to_string_lossy()));
    }
    found
}

fn functions(hal: Library, codec: Library) -> Option<Hal> {
    let of = |name: &CStr| find(hal, name);
    let decode = || find(codec, c"duss_hal_vdec_decstrm");
    // SAFETY: none is null, and each has this shape in the firmware the shapes were read from (shapes.rs)
    unsafe {
        Some(Hal {
            initialize: transmute::<Pointer, unsafe extern "C" fn(*mut Device) -> c_int>(of(c"duss_hal_initialize")?),
            device_open: transmute::<Pointer, unsafe extern "C" fn(*const c_char, Pointer, *mut Pointer) -> c_int>(of(c"duss_hal_device_open")?),
            device_start: transmute::<Pointer, unsafe extern "C" fn(Pointer, Pointer) -> c_int>(of(c"duss_hal_device_start")?),
            device_close: transmute::<Pointer, unsafe extern "C" fn(Pointer) -> c_int>(of(c"duss_hal_device_close")?),
            mem_alloc: transmute::<Pointer, unsafe extern "C" fn(Pointer, *mut Pointer, u32, u32, u32, u32) -> c_int>(of(c"duss_hal_mem_alloc")?),
            mem_map: transmute::<Pointer, unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int>(of(c"duss_hal_mem_map")?),
            decode: transmute::<Pointer, unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int>(decode()?),
            display_open: transmute::<Pointer, unsafe extern "C" fn(Pointer, *mut Pointer, u8) -> c_int>(of(c"duss_hal_display_open")?),
            display_close: transmute::<Pointer, unsafe extern "C" fn(Pointer, *mut Pointer) -> c_int>(of(c"duss_hal_display_close")?),
            acquire_plane: transmute::<Pointer, unsafe extern "C" fn(Pointer, u8, *mut i8) -> c_int>(of(c"duss_hal_display_aquire_plane")?),
            release_plane: transmute::<Pointer, unsafe extern "C" fn(Pointer, i8) -> c_int>(of(c"duss_hal_display_release_plane")?),
            on_shown: transmute::<Pointer, unsafe extern "C" fn(Pointer, i8, OnShown, Pointer) -> c_int>(of(
                c"duss_hal_display_register_frame_cycle_callback",
            )?),
            push_frame: transmute::<Pointer, unsafe extern "C" fn(Pointer, i8, Pointer) -> c_int>(of(c"duss_hal_display_push_frame")?),
            set_blending: transmute::<Pointer, unsafe extern "C" fn(Pointer, i8, *mut Blend) -> c_int>(of(c"duss_hal_display_plane_blending_set")?),
        })
    }
}

fn device(name: &'static CStr, library: Library, attach: &CStr, detach: &CStr) -> Option<Device> {
    Some(Device { name: name.as_ptr(), attach: find(library, attach)?, detach: find(library, detach)?, unused: null_mut() })
}

/// None: a library or a function is missing, or it does not start, and the log says which
pub fn load() -> Option<Hal> {
    let flags = libc::RTLD_NOW | libc::RTLD_GLOBAL;
    // SAFETY: DJI's own two, which the goggles' other programs load too
    let (hal, codec) = unsafe { (Library::open(c"libduml_hal.so", flags), Library::open(c"libduml_vcodec.so", flags)) };
    let (Some(hal), Some(codec)) = (hal, codec) else {
        log(&format!("player: {}", why()));
        return None;
    };
    let functions = functions(hal, codec)?;
    let devices = [
        device(c"/dev/vdec0", codec, c"duss_hal_attach_vdec", c"duss_hal_detach_vdec")?,
        device(c"/dev/ion0", Library::LOADED, c"duss_hal_attach_ion_mem", c"duss_hal_detach_ion_mem")?,
        device(c"/dev/dji_display", hal, c"duss_hal_attach_disp", c"duss_hal_detach_disp")?,
        // the last one is empty
        Device { name: std::ptr::null(), attach: null_mut(), detach: null_mut(), unused: null_mut() },
    ];
    // the library keeps a pointer to it
    let table = Box::leak(Box::new(devices));
    // SAFETY: a table with an empty one at its end, which stays for as long as the program runs
    let r = unsafe { (functions.initialize)(table.as_mut_ptr()) };
    if r != 0 {
        log(&format!("player: duss_hal_initialize: {r}"));
    }
    (r == 0).then_some(functions)
}
