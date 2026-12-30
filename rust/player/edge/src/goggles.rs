//! The goggles' decoder, and its pictures on the VIDEO0 plane: as they are, without a copy, or enlarged. DJI's libraries call
//! back from threads of their own: those only note what came and wake the player, which does the rest.

use std::ffi::{c_int, c_void, CStr};
use std::ptr::{copy_nonoverlapping, null_mut, NonNull};
use std::sync::{Mutex, MutexGuard, PoisonError};

use home_player::enlarge::{fit, PANEL_H, PANEL_W};
use home_player::out::{asked_for, Screen, INPUTS, INPUT_BYTES, PICTURES};
use home_player::pool::{Pool, State, LARGE};
use home_player::source::{About, Codec};
use home_player::text::log;

use crate::engine::Engine;
use crate::hal::{load, Hal};
use crate::lease::Lease;
use crate::shapes::{frm, strm, Blend, DecoderOpen, DecoderPool, DecoderStart, Desc};
use crate::shapes::{ACQUIRE_MODE, NV12, PLANE_VIDEO0, STRIDE_ALIGN};
use crate::signals::wake;

type Pointer = *mut c_void;

/// Shared with DJI's threads. Never locked while one of DJI's functions runs: that may call back
static POOL: Mutex<Shared> = Mutex::new(Shared { pool: Pool::new(), valid: 0 });

struct Shared {
    pool: Pool,
    /// Bytes of brightness in a picture
    valid: u32,
}

fn shared() -> MutexGuard<'static, Shared> {
    POOL.lock().unwrap_or_else(PoisonError::into_inner)
}

// ---- from DJI's threads ----

extern "C" fn on_empty(_: Pointer, input: Pointer) -> c_int {
    shared().pool.emptied(input as usize);
    wake();
    0
}

extern "C" fn on_start(_: Pointer, _: Pointer) -> c_int {
    0
}

extern "C" fn on_picture(_: Pointer, picture: Pointer) -> c_int {
    let mut shared = shared();
    let (Some(i), Some(picture)) = (shared.pool.find(picture as usize), NonNull::new(picture)) else { return 0 };
    // SAFETY: it is in the pool, so it is one of ours
    let desc = unsafe { Desc::known(picture) };
    let is_whole = desc.u32(frm::VALID_A) != 0 && desc.u32(frm::VALID_B) != 0;
    if !is_whole {
        // damaged: the decoder leaves the sizes out
        desc.set(frm::VALID_A, shared.valid);
        desc.set(frm::VALID_B, shared.valid / 2);
    }
    // without a number: an empty one comes back
    shared.pool.decoded(i, is_whole || desc.u64(frm::PTS) != 0);
    drop(shared);
    wake();
    0
}

extern "C" fn on_error(_: Pointer, _: c_int) -> c_int {
    shared().pool.errors += 1;
    0
}

extern "C" fn on_shown(_: Pointer, _: i8, picture: Pointer, _: Pointer) -> c_int {
    if !picture.is_null() {
        shared().pool.shown(picture as usize);
        wake();
    }
    0
}

// ---- sizes ----

/// What the decoder writes: with 1080 lines it writes 1088
#[derive(Clone, Copy)]
struct Size {
    w: i32,
    h: i32,
    stride: i32,
    bytes: i32,
}

fn page() -> i32 {
    // SAFETY: a number that asks for a number
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) as i32 }
}

impl Size {
    /// `w`, `h`: what is shown of it
    fn new((w, h): (i32, i32), (coded_w, coded_h): (i32, i32)) -> Self {
        let up = |v: i32, to: i32| (v + to - 1) / to * to;
        let (stride, page) = (up(up(coded_w, 16), STRIDE_ALIGN), page());
        Self { w, h, stride, bytes: up(stride * up(coded_h, 16) * 3 / 2 + page, page) }
    }

    fn own(about: &About) -> Self {
        Self::new((about.w, about.h), (about.coded_w, about.coded_h))
    }

    /// None: it is shown as it is
    fn larger(about: &About) -> Option<Self> {
        // for trying
        if std::env::var_os("PLAYER_ENLARGE").is_some_and(|no| no == "0") {
            return None;
        }
        let to = fit(about.w, about.h, (about.wide, about.high));
        (to != (about.w, about.h)).then(|| Self::new(to, to))
    }
}

// ---- what is open ----

fn step(r: c_int, what: &str) -> bool {
    if r != 0 {
        log(&format!("player: {what}: {r}"));
    }
    r == 0
}

struct Display {
    device: Pointer,
    display: Pointer,
    plane: Option<i8>,
}

struct Input {
    desc: Desc,
    /// INPUT_BYTES
    memory: NonNull<u8>,
}

/// The decoder, with all that it was given: that stays until the program ends, a moment after the screen is free. The driver may
/// still use it
struct Decoder {
    device: Pointer,
    inputs: Vec<Input>,
    pictures: Vec<Desc>,
    large: Vec<Desc>,
}

#[derive(Default)]
pub struct Goggles {
    /// Another number than PICTURES
    wanted: Option<usize>,
    lease: Option<Lease>,
    hal: Option<Hal>,
    engine: Option<Engine>,
    display: Option<Display>,
    decoder: Option<Decoder>,
    /// How large it is stored
    small: (i32, i32),
    /// How large it is shown
    shown: (i32, i32),
}

impl Hal {
    fn device(&self, name: &CStr, wants: Pointer) -> Result<Pointer, c_int> {
        let mut device = null_mut();
        // SAFETY: a name, what this device wants to know (it is not kept), and where the handle goes
        match unsafe { (self.device_open)(name.as_ptr(), wants, &mut device) } {
            0 => Ok(device),
            r => Err(r),
        }
    }

    /// So many bytes that the hardware can use, noted in `desc`; and where we see them
    fn memory(&self, ion: Pointer, desc: Desc, at: usize, bytes: u32) -> Option<NonNull<u8>> {
        let (piece, mut here) = (desc.pointer(at), null_mut());
        // SAFETY: `ion` is open; the piece is noted in a descriptor that stays, and only read when it is there
        let good = unsafe { (self.mem_alloc)(ion, piece, bytes, 0x80, 0, 0) == 0 && (self.mem_map)(piece.read(), &mut here) == 0 };
        NonNull::new(here.cast()).filter(|_| good)
    }

    fn input(&self, ion: Pointer, about: &About) -> Option<Input> {
        let desc = Desc::new();
        let memory = self.memory(ion, desc, strm::MEM, INPUT_BYTES as u32)?;
        desc.set(strm::W, about.w as u32);
        desc.set(strm::H, about.h as u32);
        Some(Input { desc, memory })
    }

    fn picture(&self, ion: Pointer, size: Size) -> Option<Desc> {
        let desc = Desc::new();
        self.memory(ion, desc, frm::MEM, size.bytes as u32)?;
        let (w, h, stride) = (size.w as u32, size.h as u32, size.stride as u32);
        let fields = [
            (frm::FMT, NV12),
            (frm::W, w),
            (frm::H, h),
            (frm::LUMA_H, h),
            (frm::STRIDE, stride),
            (frm::UV_STRIDE, stride),
            (frm::UV_OFF, stride * h),
            (frm::UV_H, h / 2),
            (frm::PLANES, 2),
        ];
        fields.iter().for_each(|(at, value)| desc.set(*at, *value));
        Some(desc)
    }

    fn large(&self, ion: Pointer, size: Size) -> Option<Desc> {
        let desc = self.picture(ion, size)?;
        let valid = (size.stride * size.h) as u32;
        desc.set(frm::VALID_A, valid);
        desc.set(frm::VALID_B, valid / 2);
        Some(desc)
    }

    /// First what it cannot do without. Those over PICTURES make it smoother backwards: as many as there is memory for
    fn pictures(&self, ion: Pointer, (n, own): (usize, Size), larger: Option<Size>) -> Option<(Vec<Desc>, Vec<Desc>)> {
        let mut pictures: Vec<Desc> = (0..n.min(PICTURES)).map(|_| self.picture(ion, own)).collect::<Option<_>>()?;
        let large = larger.map_or(Some(Vec::new()), |size| (0..LARGE).map(|_| self.large(ion, size)).collect())?;
        pictures.extend((pictures.len()..n).map_while(|_| self.picture(ion, own)));
        if pictures.len() < n {
            only(pictures.len());
        }
        Some((pictures, large))
    }

    /// To the decoder, to be filled
    fn give_picture(&self, decoder: Pointer, i: usize, desc: Desc) -> bool {
        // before: it may come back at once
        shared().pool.set(i, State::Free);
        desc.set(frm::VALID_A, 0);
        desc.set(frm::VALID_B, 0);
        desc.set_u64(frm::PTS, 0);
        // SAFETY: a picture that the decoder has not got, for the decoder that knows it from its start
        step(unsafe { (self.decode)(decoder, [desc.as_ptr(), null_mut()].as_mut_ptr()) }, "a picture for the decoder")
    }

    fn blend(&self, display: &Display, (w, h): (i32, i32)) -> bool {
        let Some(plane) = display.plane else { return false };
        let middle = |panel: i32, size: i32| ((panel - size) / 2) & !1;
        let mut blend = Blend { enable: 1, alpha_enable: 1, alpha: 255, x: middle(PANEL_W, w), y: middle(PANEL_H, h), ..Blend::default() };
        // SAFETY: the plane is ours, and the rest is only read during the call
        step(unsafe { (self.set_blending)(display.display, plane, &mut blend) }, "blending")
    }
}

/// It goes on with so many
fn only(n: usize) {
    log(&format!("player: only {n} pictures"));
}

fn pointer_to(value: &mut u32) -> Pointer {
    (&raw mut *value).cast()
}

impl Goggles {
    fn open_display(&mut self) -> Option<()> {
        let hal = self.hal.as_ref()?;
        let opened = hal.device(c"/dev/dji_display", pointer_to(&mut 0));
        let device = opened.map_err(|r| step(r, "display")).ok()?;
        let display = self.display.insert(Display { device, display: null_mut(), plane: None });
        // SAFETY: the device is open
        if !step(unsafe { (hal.display_open)(device, &mut display.display, 0) }, "display_open") {
            return None;
        }
        let mut plane = PLANE_VIDEO0;
        // SAFETY: the display is open; it reads and writes one number
        if !step(unsafe { (hal.acquire_plane)(display.display, ACQUIRE_MODE, &mut plane) }, "plane 4") {
            return None;
        }
        display.plane = Some(plane);
        if plane != PLANE_VIDEO0 {
            log(&format!("player: got plane {plane}"));
            return None;
        }
        // SAFETY: the plane is ours, and the function is there for as long as the program runs
        let hears = || step(unsafe { (hal.on_shown)(display.display, plane, on_shown, null_mut()) }, "callback");
        (hal.blend(display, self.shown) && hears()).then_some(())
    }

    /// The memory's device, and the decoder
    fn open_decoder(hal: &Hal, about: &About) -> Option<(Pointer, Pointer)> {
        let ion = hal.device(c"/dev/ion0", pointer_to(&mut 0)).map_err(|r| step(r, "ion")).ok()?;
        // SAFETY: the device is open, and the number is only read during the call
        if !step(unsafe { (hal.device_start)(ion, pointer_to(&mut 0)) }, "ion start") {
            return None;
        }
        let mut wants = DecoderOpen {
            codec: u32::from(about.codec == Codec::H265),
            one: 1,
            input_empty: on_empty,
            frame_start: on_start,
            frame_full: on_picture,
            error: on_error,
            user: [null_mut(); 4],
            unused: [0; 8],
        };
        let decoder = hal.device(c"/dev/vdec0", (&raw mut wants).cast()).map_err(|r| step(r, "decoder")).ok()?;
        Some((ion, decoder))
    }

    fn start_decoder(hal: &Hal, decoder: &mut Decoder, about: &About, valid: u32) -> Option<()> {
        let inputs: Vec<Desc> = decoder.inputs.iter().map(|i| i.desc).collect();
        loop {
            let addresses = |of: &[Desc]| of.iter().map(|d| d.address()).collect::<Vec<_>>();
            {
                let mut shared = shared();
                shared.pool.fill(&addresses(&decoder.pictures), &addresses(&decoder.large), &addresses(&inputs));
                shared.valid = valid;
            }
            // the driver may keep pointers to these
            let table = |of: &[Desc]| Box::leak(of.iter().map(|d| d.as_ptr()).collect::<Box<[_]>>()).as_mut_ptr();
            let pool = Box::leak(Box::new(DecoderPool {
                frames: table(&decoder.pictures),
                inputs: table(&inputs),
                frames_n: decoder.pictures.len() as u32,
                inputs_n: INPUTS as u32,
            }));
            let mut start = DecoderStart {
                zero: [0; 2],
                pool,
                scale: [0; 2],
                stride_align: STRIDE_ALIGN as u32,
                flag24: 0,
                no_reorder: u8::from(!about.reorders),
                unused: [0; 3],
                val2c: 0,
            };
            // SAFETY: the decoder is open; the tables stay, and have as many as they say
            if step(unsafe { (hal.device_start)(decoder.device, (&raw mut start).cast()) }, "decoder start") {
                break;
            }
            if decoder.pictures.len() <= PICTURES {
                return None;
            }
            // perhaps it does not take so many
            decoder.pictures.truncate(PICTURES);
            only(PICTURES);
        }
        let mut each = decoder.pictures.iter().enumerate();
        each.all(|(i, desc)| hal.give_picture(decoder.device, i, *desc)).then_some(())
    }

    fn push(&self, i: usize) {
        let (Some(hal), Some(display), Some(decoder)) = (&self.hal, &self.display, &self.decoder) else { return };
        let n = decoder.pictures.len();
        let desc = if i < n { decoder.pictures[i] } else { decoder.large[i - n] };
        shared().pool.set(i, State::OnScreen);
        // SAFETY: the plane is ours, and so is the picture until `on_shown` tells that the display is done with it
        let r = unsafe { (hal.push_frame)(display.display, display.plane.unwrap_or(PLANE_VIDEO0), desc.as_ptr()) };
        if !step(r, "a picture for the screen") {
            leave(i);
        }
    }
}

fn leave(i: usize) {
    shared().pool.leave(i);
    wake();
}

impl Screen for Goggles {
    fn take_pictures(&mut self, n: usize) {
        self.wanted = Some(n);
    }

    fn pictures(&self) -> usize {
        self.decoder.as_ref().map_or_else(|| asked_for(self.wanted.unwrap_or(PICTURES)), |d| d.pictures.len())
    }

    fn needs_kb(&self, about: &About) -> i64 {
        let large = Size::larger(about).map_or(0, |size| LARGE as i64 * i64::from(size.bytes));
        (self.pictures() as i64 * i64::from(Size::own(about).bytes) + large + (INPUTS * INPUT_BYTES) as i64) / 1024
    }

    fn open(&mut self, about: &About) -> Result<(), &'static str> {
        let n = self.pictures();
        self.lease = Some(Lease::take()?);
        self.hal = load();
        if self.hal.is_none() {
            return Err("The goggles' decoder cannot be used");
        }
        self.small = (about.w, about.h);
        let mut larger = Size::larger(about);
        if larger.is_some() {
            self.engine = Engine::open();
            larger = larger.filter(|_| self.engine.is_some());
        }
        self.shown = larger.map_or(self.small, |size| (size.w, size.h));
        self.open_display().ok_or("Another program shows a picture")?;
        let hal = self.hal.as_ref().ok_or("The goggles' decoder cannot be used")?;
        let (ion, device) = Self::open_decoder(hal, about).ok_or("The decoder is in use")?;
        let no_memory = "Not enough memory for the pictures";
        let inputs = (0..INPUTS).map(|_| hal.input(ion, about)).collect::<Option<_>>().ok_or(no_memory)?;
        let own = Size::own(about);
        let (pictures, large) = hal.pictures(ion, (n, own), larger).ok_or(no_memory)?;
        let decoder = self.decoder.insert(Decoder { device, inputs, pictures, large });
        Self::start_decoder(hal, decoder, about, (own.stride * own.h) as u32).ok_or("The decoder does not start")
    }

    fn has_room(&mut self) -> bool {
        shared().pool.has_room()
    }

    fn give(&mut self, data: &[u8], number: u32) -> bool {
        let (Some(hal), Some(decoder)) = (&self.hal, &self.decoder) else { return false };
        if data.is_empty() || data.len() > INPUT_BYTES {
            return false;
        }
        let Some(i) = shared().pool.take_input() else { return false };
        let Input { desc, memory } = &decoder.inputs[i];
        // SAFETY: the memory has INPUT_BYTES, is none of ours, and the decoder is done with it: it was not taken
        unsafe { copy_nonoverlapping(data.as_ptr(), memory.as_ptr(), data.len()) };
        desc.set(strm::LEN, data.len() as u32);
        desc.set_u64(strm::PTS, u64::from(number));
        // SAFETY: an input that the decoder has not got, and knows from its start
        let r = unsafe { (hal.decode)(decoder.device, [null_mut(), desc.as_ptr()].as_mut_ptr()) };
        let good = step(r, "an encoded picture");
        if !good {
            on_empty(null_mut(), desc.as_ptr());
        }
        good
    }

    fn ready(&mut self) -> Option<(usize, u32)> {
        let (hal, decoder) = (self.hal.as_ref()?, self.decoder.as_ref()?);
        loop {
            let back = shared().pool.first(State::Back);
            let Some(i) = back else { break };
            hal.give_picture(decoder.device, i, decoder.pictures[i]);
        }
        let mut shared = shared();
        // until the screen gives one back
        if self.engine.is_some() && shared.pool.free_large().is_none() {
            return None;
        }
        let i = shared.pool.first(State::Ready)?;
        shared.pool.set(i, State::Taken);
        Some((i, decoder.pictures[i].u64(frm::PTS) as u32))
    }

    fn show(&mut self, i: usize) {
        let (Some(engine), Some(decoder)) = (&self.engine, &self.decoder) else {
            self.push(i);
            return;
        };
        let free = shared().pool.free_large();
        // the screen has them all: it would have left this one out
        let Some(to) = free else {
            leave(i);
            return;
        };
        let (from, large) = (decoder.pictures[i], decoder.large[to - decoder.pictures.len()]);
        if engine.enlarge(large, from, self.shown.0 as u32, self.shown.1 as u32) {
            large.set_u64(frm::PTS, from.u64(frm::PTS));
            leave(i);
            self.push(to);
            return;
        }
        // from here on as they are
        self.engine = None;
        if let (Some(hal), Some(display)) = (&self.hal, &self.display) {
            hal.blend(display, self.small);
        }
        self.push(i);
    }

    fn leave_out(&mut self, i: usize) {
        leave(i);
    }

    fn close(&mut self) {
        if let (Some(hal), Some(mut d)) = (&self.hal, self.display.take()) {
            // SAFETY: each was opened, is closed once, and nothing uses it after
            unsafe {
                if let Some(plane) = d.plane {
                    step((hal.release_plane)(d.display, plane), "release");
                }
                if !d.display.is_null() {
                    step((hal.display_close)(d.device, &mut d.display), "display_close");
                }
                step((hal.device_close)(d.device), "display close");
            }
        }
        // the screen is DJI's again
        self.lease = None;
        let errors = shared().pool.errors;
        if errors > 0 {
            log(&format!("player: the decoder complained {errors} times"));
        }
    }
}
