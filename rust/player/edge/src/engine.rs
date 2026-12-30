//! The goggles' 2D engine (/dev/dji_c2d), which makes a picture larger. The display shows pictures as they are. The engine's
//! parameters are as fpvOS (fpvos_enlarge.c) has them, where 1280 x 720 to 1920 x 1080 runs on the goggles in 2.4 ms; other
//! sizes have not been tried there.

use std::ffi::{c_int, c_void};
use std::mem::transmute;
use std::ptr::null_mut;

use home_player::text::log;

use crate::library::Library;
use crate::shapes::{Desc, EngineJob, EnginePlane, Rect, NV12};
use crate::signals::alarm;

const OUT_WINDOW: u32 = 2;
const TOO_LONG_S: u32 = 2;
/// The first: draw returns when it is done
const CONFIG: [u8; 4] = [0, 1, 1, 0];

type Pointer = *mut c_void;
type Open = unsafe extern "C" fn(*mut u64, *mut Pointer) -> c_int;
type Create = unsafe extern "C" fn(Pointer, *const u8, *mut Pointer) -> c_int;
type Draw = unsafe extern "C" fn(Pointer, *mut EngineJob) -> c_int;

pub struct Engine {
    draw: Draw,
    instance: Pointer,
}

impl Engine {
    /// DJI's library is loaded. None: there is no engine
    pub fn open() -> Option<Self> {
        let engine = Self::find();
        if engine.is_none() {
            log("player: no 2D engine: the picture stays small");
        }
        engine
    }

    fn find() -> Option<Self> {
        let of = |name| Library::LOADED.find(name).map(|f| f.as_ptr());
        let (draw, open, create) = (of(c"duss_hal_2d_draw")?, of(c"duss_hal_2d_device_open")?, of(c"duss_hal_2d_create_instance")?);
        // SAFETY: none is null, and each has this shape in the firmware fpvOS runs on
        let (draw, open, create) = unsafe { (transmute::<Pointer, Draw>(draw), transmute::<Pointer, Open>(open), transmute::<Pointer, Create>(create)) };
        let (zero, config) = (Box::leak(Box::new(0u64)), Box::leak(Box::new(CONFIG)));
        let (mut device, mut instance) = (null_mut(), null_mut());
        // SAFETY: what it points to stays for as long as the program runs, or is only written to during the call
        let good = unsafe { open(zero, &mut device) == 0 && create(device, config.as_ptr(), &mut instance) == 0 };
        good.then_some(Self { draw, instance })
    }

    /// Onto the whole of `to`, w x h. Waits until it is done. Not: it fails, do not ask again
    pub fn enlarge(&self, to: Desc, from: Desc, w: u32, h: u32) -> bool {
        let plane = |frame| EnginePlane { cap: 0, crop: Rect::default(), more: [0; 7], frame };
        let mut job = EngineJob {
            blending: 0,
            software: 0,
            enable: [1, 0],
            unused: 0,
            plane: [plane(from.as_ptr()), plane(null_mut())],
            cap: OUT_WINDOW,
            window: Rect { x: 0, y: 0, w, h },
            format: NV12,
            rotate: 0,
            more: [0; 9],
            one: 1,
            unused2: 0,
            out: to.as_ptr(),
            result: 0,
            unused3: 0,
            unused4: 0,
        };
        // it never came back: the player ends, and the screen is free
        alarm(TOO_LONG_S);
        // SAFETY: both pictures are the player's until this returns, and then it is done with them and with the job
        let r = unsafe { (self.draw)(self.instance, &mut job) };
        alarm(0);
        let good = r == 0 && job.result == 0;
        if !good {
            log(&format!("player: the 2D engine fails ({r}, {}): the picture stays small", job.result));
        }
        good
    }
}
