//! The part of DJI's libraries that decodes and shows pictures: its structures. Names, offsets and order of calls are those that
//! PC Display (hwdec.c, dispout.c) and fpvOS (video_out.c) use on the goggles: firmware 01.00.1600.

use std::ffi::{c_char, c_int, c_void};
use std::mem::offset_of;
use std::ptr::NonNull;

/// An encoded picture
pub mod strm {
    pub const SIZE: usize = 0x1c8;
    pub const MEM: usize = 0x20;
    pub const W: usize = 0x30;
    pub const H: usize = 0x34;
    pub const LEN: usize = 0x40;
    pub const PTS: usize = 0x1c0;
}

/// A decoded one
pub mod frm {
    pub const SIZE: usize = 0x330;
    pub const MEM: usize = 0x20;
    pub const FMT: usize = 0x28;
    pub const PTS: usize = 0x30;
    pub const W: usize = 0x38;
    pub const H: usize = 0x3c;
    pub const STRIDE: usize = 0x40;
    pub const LUMA_H: usize = 0x4c;
    pub const VALID_A: usize = 0x50;
    pub const UV_STRIDE: usize = 0x5c;
    pub const UV_OFF: usize = 0x60;
    pub const UV_H: usize = 0x68;
    pub const VALID_B: usize = 0x6c;
    pub const PLANES: usize = 0xb0;
}

pub const NV12: u32 = 2;
pub const PLANE_VIDEO0: i8 = 4;
pub const ACQUIRE_MODE: u8 = 6;
pub const STRIDE_ALIGN: i32 = 256;

/// The longest of the two, for 8 bytes at a time
#[repr(C, align(16))]
struct Room([u8; frm::SIZE]);

/// One of those, which DJI's libraries read and write too. It stays until the program ends: they may still use it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Desc(NonNull<c_void>);

impl Desc {
    /// All zero
    pub fn new() -> Self {
        const _: () = assert!(strm::SIZE <= frm::SIZE);
        Self(NonNull::from(Box::leak(Box::new(Room([0; frm::SIZE])))).cast())
    }

    /// One that DJI's libraries give back
    ///
    /// # Safety
    /// It must be from `new`.
    pub unsafe fn known(desc: NonNull<c_void>) -> Self {
        Self(desc)
    }

    pub fn as_ptr(self) -> *mut c_void {
        self.0.as_ptr()
    }

    pub fn address(self) -> usize {
        self.0.as_ptr() as usize
    }

    fn at<T>(self, offset: usize) -> *mut T {
        assert!(offset.is_multiple_of(size_of::<T>()) && offset + size_of::<T>() <= frm::SIZE);
        // SAFETY: inside of a `Room`, as the line before says
        unsafe { self.0.as_ptr().byte_add(offset).cast() }
    }

    pub fn u32(self, offset: usize) -> u32 {
        // SAFETY: aligned and inside of a `Room`, which is never freed. Who has a picture is agreed on behind a lock (Pool), and
        // only who has it reads or writes here
        unsafe { self.at::<u32>(offset).read() }
    }

    pub fn set(self, offset: usize, value: u32) {
        // SAFETY: as in `u32`
        unsafe { self.at::<u32>(offset).write(value) }
    }

    pub fn u64(self, offset: usize) -> u64 {
        // SAFETY: as in `u32`
        unsafe { self.at::<u64>(offset).read() }
    }

    pub fn set_u64(self, offset: usize, value: u64) {
        // SAFETY: as in `u32`
        unsafe { self.at::<u64>(offset).write(value) }
    }

    /// Where a pointer lies, for a function that fills it in
    pub fn pointer(self, offset: usize) -> *mut *mut c_void {
        self.at(offset)
    }
}

impl Default for Desc {
    fn default() -> Self {
        Self::new()
    }
}

#[repr(C)]
pub struct Device {
    pub name: *const c_char,
    pub attach: *mut c_void,
    pub detach: *mut c_void,
    pub unused: *mut c_void,
}

pub type OnPicture = extern "C" fn(*mut c_void, *mut c_void) -> c_int;
pub type OnError = extern "C" fn(*mut c_void, c_int) -> c_int;
pub type OnShown = extern "C" fn(*mut c_void, i8, *mut c_void, *mut c_void) -> c_int;

#[repr(C)]
pub struct DecoderOpen {
    /// 0 H.264, 1 H.265
    pub codec: u32,
    pub one: u32,
    pub input_empty: OnPicture,
    pub frame_start: OnPicture,
    pub frame_full: OnPicture,
    pub error: OnError,
    pub user: [*mut c_void; 4],
    pub unused: [u8; 8],
}

#[repr(C)]
pub struct DecoderPool {
    pub frames: *mut *mut c_void,
    pub inputs: *mut *mut c_void,
    pub frames_n: u32,
    pub inputs_n: u32,
}

#[repr(C)]
pub struct DecoderStart {
    pub zero: [u64; 2],
    pub pool: *mut DecoderPool,
    pub scale: [u32; 2],
    pub stride_align: u32,
    pub flag24: u32,
    pub no_reorder: u8,
    pub unused: [u8; 3],
    pub val2c: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct Blend {
    pub enable: u8,
    pub alpha_enable: u8,
    pub pre_blend: u8,
    pub unused: u8,
    pub alpha: u32,
    pub alg: u8,
    pub order: u8,
    pub unused2: [u8; 2],
    pub pos: u32,
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Rect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// One picture for the 2D engine
#[repr(C)]
#[derive(Clone, Copy)]
pub struct EnginePlane {
    /// 0: the whole picture
    pub cap: u32,
    pub crop: Rect,
    pub more: [u32; 7],
    pub frame: *mut c_void,
}

/// As duss_hal_2d_draw() reads it
#[repr(C)]
pub struct EngineJob {
    /// 0: one plane
    pub blending: u32,
    pub software: u8,
    pub enable: [u8; 2],
    pub unused: u8,
    pub plane: [EnginePlane; 2],
    pub cap: u32,
    pub window: Rect,
    pub format: u32,
    pub rotate: u32,
    pub more: [u32; 9],
    pub one: u32,
    pub unused2: u32,
    pub out: *mut c_void,
    pub result: u32,
    pub unused3: u32,
    pub unused4: u64,
}

const _: () = assert!(size_of::<DecoderOpen>() == 0x50 && size_of::<DecoderPool>() == 0x18 && size_of::<Device>() == 0x20);
const _: () = assert!(size_of::<DecoderStart>() == 0x30 && offset_of!(DecoderStart, no_reorder) == 0x28 && offset_of!(DecoderStart, val2c) == 0x2c);
const _: () = assert!(size_of::<Blend>() == 0x18 && offset_of!(Blend, x) == 0x10);
const _: () = assert!(size_of::<EngineJob>() == 0xd8 && offset_of!(EngineJob, plane) + offset_of!(EnginePlane, frame) == 0x38);
const _: () = assert!(offset_of!(EngineJob, cap) == 0x78 && offset_of!(EngineJob, window) == 0x7c && offset_of!(EngineJob, format) == 0x8c);
const _: () = assert!(offset_of!(EngineJob, one) == 0xb8 && offset_of!(EngineJob, out) == 0xc0 && offset_of!(EngineJob, result) == 0xc8);
