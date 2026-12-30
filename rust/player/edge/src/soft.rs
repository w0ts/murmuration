//! One picture by the processor, with the libavcodec that DJI's firmware has (01.00.1600: FFmpeg 2.x, H.264 and H.265). DJI
//! changed its AVPacket: the length is at 0x2c, not at 0x20. So only the library itself writes a packet's length here, and of
//! all structures only fields are used whose place is the same in the disassembly of DJI's and in FFmpeg's own headers.
//! avcodec_version() must not be called: in DJI's it ends the program.

use std::ffi::{c_char, c_int, c_void, CStr, CString, OsString};
use std::mem::transmute;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{copy_nonoverlapping, null_mut};
use std::slice;

use home_player::known::is_known;
use home_player::preview::{Decoded, Decoder, Made, Plane};
use home_player::source::Codec;
use home_player::text::log;

use crate::library::Library;
use crate::signals;

type Pointer = *mut c_void;

const PACKET_DATA: usize = 0x18;
const FRAME_LINES: usize = 0x40;
const FRAME_LINES_UV: usize = 0x44;
const FRAME_W: usize = 0x68;
const FRAME_H: usize = 0x6c;
const FRAME_FORMAT: usize = 0x74;
const YUV420P: c_int = 0;
const YUVJ420P: c_int = 12;
/// So often it is asked for what it still has
const ASKS: usize = 4;

/// It has 0x88 bytes
#[repr(C, align(16))]
struct Packet([u8; 512]);

impl Packet {
    fn new() -> Self {
        Self([0; 512])
    }

    fn as_ptr(&mut self) -> Pointer {
        self.0.as_mut_ptr().cast()
    }
}

struct Functions {
    register_all: unsafe extern "C" fn(),
    find: unsafe extern "C" fn(*const c_char) -> Pointer,
    context: unsafe extern "C" fn(Pointer) -> Pointer,
    open: unsafe extern "C" fn(Pointer, Pointer, *mut Pointer) -> c_int,
    frame: unsafe extern "C" fn() -> Pointer,
    init_packet: unsafe extern "C" fn(Pointer),
    new_packet: unsafe extern "C" fn(Pointer, c_int) -> c_int,
    free_packet: unsafe extern "C" fn(Pointer),
    flush: unsafe extern "C" fn(Pointer),
    decode: unsafe extern "C" fn(Pointer, Pointer, *mut c_int, Pointer) -> c_int,
}

#[cfg(target_os = "android")]
fn library() -> Option<OsString> {
    Some("/system/lib64/libavcodec.so".into())
}

/// The tests' stand-in
#[cfg(not(target_os = "android"))]
fn library() -> Option<OsString> {
    std::env::var_os("PLAYER_AVCODEC")
}

impl Functions {
    fn load() -> Option<Self> {
        let path = library()?;
        // before it is loaded: that runs code of it too
        if !is_known(Path::new(&path)) {
            return None;
        }
        let path = CString::new(path.as_bytes()).ok()?;
        // SAFETY: the very file this was written for, and the one of the firmware that belongs to it
        let (codec, util) = unsafe { (Library::open(&path, libc::RTLD_NOW), Library::open(c"libavutil.so", libc::RTLD_NOW)) };
        let find = |library: Option<Library>, name: &CStr| {
            let found = library.and_then(|l| l.find(name)).map(|f| f.as_ptr());
            if found.is_none() {
                log(&format!("picture: missing {}", name.to_string_lossy()));
            }
            found
        };
        let of = |name| find(codec, name);
        // SAFETY: none is null, and each has this shape in FFmpeg 2.x and in the disassembly of DJI's
        unsafe {
            Some(Self {
                register_all: transmute::<Pointer, unsafe extern "C" fn()>(of(c"avcodec_register_all")?),
                find: transmute::<Pointer, unsafe extern "C" fn(*const c_char) -> Pointer>(of(c"avcodec_find_decoder_by_name")?),
                context: transmute::<Pointer, unsafe extern "C" fn(Pointer) -> Pointer>(of(c"avcodec_alloc_context3")?),
                open: transmute::<Pointer, unsafe extern "C" fn(Pointer, Pointer, *mut Pointer) -> c_int>(of(c"avcodec_open2")?),
                frame: transmute::<Pointer, unsafe extern "C" fn() -> Pointer>(find(util, c"av_frame_alloc")?),
                init_packet: transmute::<Pointer, unsafe extern "C" fn(Pointer)>(of(c"av_init_packet")?),
                new_packet: transmute::<Pointer, unsafe extern "C" fn(Pointer, c_int) -> c_int>(of(c"av_new_packet")?),
                free_packet: transmute::<Pointer, unsafe extern "C" fn(Pointer)>(of(c"av_free_packet")?),
                flush: transmute::<Pointer, unsafe extern "C" fn(Pointer)>(of(c"avcodec_flush_buffers")?),
                decode: transmute::<Pointer, unsafe extern "C" fn(Pointer, Pointer, *mut c_int, Pointer) -> c_int>(of(c"avcodec_decode_video2")?),
            })
        }
    }
}

struct Open {
    f: Functions,
    context: Pointer,
    /// The library's own, never null
    frame: Pointer,
}

impl Open {
    fn new(codec: Codec) -> Option<Self> {
        let f = Functions::load()?;
        let name = if codec == Codec::H264 { c"h264" } else { c"hevc" };
        // SAFETY: in the order of FFmpeg's own examples, and nothing null is handed on. The library frees it when the program ends
        unsafe {
            (f.register_all)();
            let codec = (f.find)(name.as_ptr());
            if codec.is_null() {
                return None;
            }
            let context = (f.context)(codec);
            if context.is_null() {
                return None;
            }
            let frame = (f.frame)();
            let good = !frame.is_null() && (f.open)(context, codec, null_mut()) >= 0;
            good.then_some(Self { f, context, frame })
        }
    }

    /// Whether a picture came out
    fn run(&mut self, data: &[u8]) -> bool {
        let (mut packet, mut none, mut got) = (Packet::new(), Packet::new(), 0);
        let Ok(n) = c_int::try_from(data.len()) else { return false };
        // SAFETY: both packets are zero and larger than the library's. av_new_packet makes room for n bytes and says 0 when it
        // has, with the address in the packet; the copy is n bytes, from ours into its
        let mut r = unsafe {
            // it was told of an end before
            (self.f.flush)(self.context);
            if (self.f.new_packet)(packet.as_ptr(), n) != 0 {
                return false;
            }
            let to = packet.as_ptr().byte_add(PACKET_DATA).cast::<*mut u8>().read();
            copy_nonoverlapping(data.as_ptr(), to, data.len());
            let r = (self.f.decode)(self.context, self.frame, &mut got, packet.as_ptr());
            (self.f.free_packet)(packet.as_ptr());
            // an empty one: give what you still have
            (self.f.init_packet)(none.as_ptr());
            r
        };
        for _ in 0..ASKS {
            if r < 0 || got != 0 {
                break;
            }
            // SAFETY: as before, with an empty packet
            r = unsafe { (self.f.decode)(self.context, self.frame, &mut got, none.as_ptr()) };
        }
        got != 0
    }

    fn field(&self, at: usize) -> c_int {
        // SAFETY: one of the FRAME_ places, which are numbers inside of the library's AVFrame
        unsafe { self.frame.byte_add(at).cast::<c_int>().read() }
    }

    fn plane(&self, i: usize, stride: usize, w: usize, h: usize) -> Option<Plane<'_>> {
        // SAFETY: an AVFrame begins with the addresses of its planes
        let bytes = unsafe { self.frame.cast::<*const u8>().add(i).read() };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: a plane of a picture that came out has `h` lines that are `stride` apart, with `w` bytes in the last one. The
        // library leaves it alone until the next call, and that needs `&mut self`
        Some(Plane { bytes: unsafe { slice::from_raw_parts(bytes, stride * (h - 1) + w) }, stride })
    }

    fn result(&self) -> Option<Decoded<'_>> {
        let format = self.field(FRAME_FORMAT);
        let [stride, stride_uv, w, h] = [FRAME_LINES, FRAME_LINES_UV, FRAME_W, FRAME_H].map(|at| usize::try_from(self.field(at)).unwrap_or(0));
        if !matches!(format, YUV420P | YUVJ420P) || w < 2 || h < 2 || w > stride || w / 2 > stride_uv {
            return None;
        }
        let half = |i| self.plane(i, stride_uv, w / 2, h / 2);
        Some(Decoded { y: self.plane(0, stride, w, h)?, u: half(1)?, v: half(2)?, w, h, full: format == YUVJ420P })
    }
}

/// DJI's libavcodec, and only the very file it was written for
#[derive(Default)]
pub struct Soft(Option<Open>);

impl Decoder for Soft {
    fn open(&mut self, codec: Codec) -> bool {
        self.0 = Open::new(codec);
        self.0.is_some()
    }

    fn decode(&mut self, data: &[u8]) -> Option<Decoded<'_>> {
        let open = self.0.as_mut()?;
        if open.run(data) {
            open.result()
        } else {
            None
        }
    }

    fn be_nice(&mut self) {
        signals::be_nice();
    }

    fn ends_early(&mut self, files: [&Path; 2], seconds: u32) {
        // a name with a zero in it: there is no such file
        let _ = signals::ends_early(files, Made::NotNow as c_int);
        signals::alarm(seconds);
    }

    fn goes_through(&mut self) {
        signals::goes_through();
    }
}
