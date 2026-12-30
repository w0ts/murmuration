//! tinkerglass's drawing toolkit (device/lib/ui/tg_ui.h) behind safe functions. Only what Home uses.

pub mod arrows;
pub mod button;
pub mod card;
pub mod child;
pub mod contract;
pub mod socket;
pub mod tg;

use std::ffi::{c_char, c_int, CStr, CString};
use std::marker::PhantomData;
use std::ptr::NonNull;

pub const WIDTH: i32 = 1920;
pub const HEIGHT: i32 = 1080;

/// `struct tg_ui`: only the toolkit knows what is in it.
#[repr(C)]
pub struct Raw {
    _private: [u8; 0],
}

extern "C" {
    fn tg_ui_open_popup_at(app: *const c_char, x: c_int, y: c_int, w: c_int, h: c_int) -> *mut Raw;
    fn tg_ui_open_popup_for(app: *const c_char, x: c_int, y: c_int, w: c_int, h: c_int, wish: u32) -> *mut Raw;
    #[cfg(target_os = "android")]
    fn tg_ui_canvas_video(on: c_int);
    pub(crate) fn tg_ui_popup_video() -> c_int;
    fn tg_ui_motion(ui: *mut Raw, on: c_int);
    fn tg_ui_open_canvas(app: *const c_char) -> *mut Raw;
    fn tg_ui_close(ui: *mut Raw);
    fn tg_ui_hung_end(ui: *mut Raw);
    fn tg_ui_promise(ui: *mut Raw, ms: c_int);
    fn tg_ui_early_back(ui: *mut Raw);
    #[cfg(target_os = "android")]
    fn tg_ui_key_sounds(ui: *mut Raw);
    fn tg_ui_present(ui: *mut Raw) -> c_int;
    fn tg_ui_present_lines(ui: *mut Raw, lines: *const u64) -> c_int;
    fn tg_ui_key(ui: *mut Raw, timeout_ms: c_int) -> c_int;
    fn tg_ui_held(ui: *mut Raw) -> c_int;
    fn tg_ui_rect(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int, radius: c_int, argb: u32);
    fn tg_ui_outline(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int, radius: c_int, width: c_int, argb: u32);
    fn tg_ui_text(ui: *mut Raw, font: c_int, x: c_int, y: c_int, s: *const c_char, argb: u32) -> c_int;
    fn tg_ui_text_width(ui: *mut Raw, font: c_int, s: *const c_char) -> c_int;
    fn tg_ui_line_height(ui: *mut Raw, font: c_int) -> c_int;
    fn tg_ui_pixels(ui: *mut Raw) -> *mut u32;
    fn tg_ui_pixels_in(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int) -> *mut u32;
}

/// A bit for every 16 pixels of the canvas, from the top left on
pub type Lines = [u64; (WIDTH * HEIGHT) as usize / 16 / 64];

/// `enum tg_ui_font`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(i32)]
pub enum Font {
    Body,
    Strong,
    Small,
    Title,
    Mono,
}

impl Font {
    pub fn from_number(n: i32) -> Self {
        match n {
            1 => Font::Strong,
            2 => Font::Small,
            3 => Font::Title,
            4 => Font::Mono,
            _ => Font::Body,
        }
    }
}

/// `enum tg_ui_key`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    /// Back held, or the program is told to stop
    Exit,
}

impl Key {
    pub fn from_number(n: i32) -> Option<Self> {
        Some(match n {
            1 => Key::Up,
            2 => Key::Down,
            3 => Key::Left,
            4 => Key::Right,
            5 => Key::Ok,
            6 => Key::Back,
            7 => Key::Exit,
            _ => return None,
        })
    }
}

/// Of an outline
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edge {
    pub radius: i32,
    pub width: i32,
}

/// What a page draws on: the toolkit, or a test's list of what was drawn.
pub trait Canvas {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32);
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32);
    /// `y`: the top of the line
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32);
    fn text_width(&mut self, font: Font, text: &str) -> i32;
    fn line_height(&mut self, font: Font) -> i32;
    /// Each pixel anew: `f` gets how far it is from the corner, and its colour. Outside of the screen: nothing
    fn paint(&mut self, x: i32, y: i32, w: i32, h: i32, f: &dyn Fn(i32, i32, u32) -> u32);
    /// All pixels of the canvas, line by line. Only in this part they may be changed. `None`: there are none
    fn pixels(&mut self, _x: i32, _y: i32, _w: i32, _h: i32) -> Option<&mut [u32]> {
        None
    }
    /// Here (x, y, width, height) lies something that can be pressed: the `at`th of a line, as the page's keys count them. `what` it is: another one may come
    /// to the same place. For who points at it from a browser
    fn spot(&mut self, _area: [i32; 4], _line: u8, _at: usize, _what: &str) {}
}

/// A screen that C code opened and will close.
pub struct Borrowed<'a> {
    ui: NonNull<Raw>,
    _of: PhantomData<&'a mut Raw>,
}

impl Borrowed<'_> {
    /// # Safety
    /// `ui` is NULL or an open screen that nobody else uses while the result lives.
    pub unsafe fn new(ui: *mut Raw) -> Option<Self> {
        NonNull::new(ui).map(|ui| Self { ui, _of: PhantomData })
    }
}

/// The text up to its first NUL, as C sees it. Short ones, nearly all, need no memory of their own.
fn with_c<T>(text: &str, then: impl FnOnce(*const c_char) -> T) -> T {
    const SHORT: usize = 256;
    let bytes = text.as_bytes();
    let bytes = &bytes[..bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len())];
    let mut short = [0u8; SHORT];
    if bytes.len() < SHORT {
        short[..bytes.len()].copy_from_slice(bytes);
        if let Ok(c) = CStr::from_bytes_until_nul(&short) {
            return then(c.as_ptr());
        }
    }
    then(CString::new(bytes).unwrap_or_default().as_ptr())
}

impl Canvas for Borrowed<'_> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        // SAFETY: the screen is open; the toolkit cuts what lies outside the canvas
        unsafe { tg_ui_rect(self.ui.as_ptr(), x, y, w, h, radius, color) }
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        // SAFETY: as in rect
        unsafe { tg_ui_outline(self.ui.as_ptr(), x, y, w, h, edge.radius, edge.width, color) }
    }
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32) {
        // SAFETY: as in rect; the text lives until the call is over and the toolkit does not keep it
        with_c(text, |s| unsafe {
            tg_ui_text(self.ui.as_ptr(), font as c_int, x, y, s, color);
        });
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32 {
        // SAFETY: as in text
        with_c(text, |s| unsafe { tg_ui_text_width(self.ui.as_ptr(), font as c_int, s) })
    }
    fn line_height(&mut self, font: Font) -> i32 {
        // SAFETY: the screen is open
        unsafe { tg_ui_line_height(self.ui.as_ptr(), font as c_int) }
    }
    fn paint(&mut self, x: i32, y: i32, w: i32, h: i32, f: &dyn Fn(i32, i32, u32) -> u32) {
        let Some(all) = self.pixels(x, y, w, h) else { return };
        let (left, right) = (x.clamp(0, WIDTH), x.saturating_add(w).clamp(0, WIDTH));
        for row in y.clamp(0, HEIGHT)..y.saturating_add(h).clamp(0, HEIGHT) {
            for column in left..right {
                let pixel = &mut all[(row * WIDTH + column) as usize];
                *pixel = f(column - x, row - y, *pixel);
            }
        }
    }
    fn pixels(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<&mut [u32]> {
        // SAFETY: the screen is open; the toolkit cuts what lies outside the canvas
        let all = NonNull::new(unsafe { tg_ui_pixels_in(self.ui.as_ptr(), x, y, w, h) })?;
        // SAFETY: the canvas is as large as this, and nobody else draws while `self` is borrowed
        Some(unsafe { std::slice::from_raw_parts_mut(all.as_ptr(), (WIDTH * HEIGHT) as usize) })
    }
}

/// The screen and the buttons, given back when it is dropped.
pub struct Screen(Borrowed<'static>);

impl Screen {
    /// Over whatever is on the screen: closing it is all it takes to give the screen back. A hung program of ours is ended
    pub fn open(app: &CStr, x: i32, y: i32, w: i32, h: i32) -> Option<Self> {
        #[cfg(target_os = "android")]
        // SAFETY: a number for what is opened next
        unsafe {
            tg_ui_canvas_video(1)
        };
        // SAFETY: the toolkit copies the name; NULL means that it could not open
        let ui = unsafe { tg_ui_open_popup_at(app.as_ptr(), x, y, w, h) };
        // SAFETY: just opened, and nobody else has it
        let screen = unsafe { Borrowed::new(ui) }.map(Self)?;
        // SAFETY: the screen is open
        unsafe { tg_ui_hung_end(ui) };
        #[cfg(target_os = "android")]
        // SAFETY: the screen is open
        unsafe {
            tg_ui_key_sounds(ui)
        };
        Some(screen)
    }
    /// The answer to core.display's wish for a panel over a DJI aircraft's picture. Only the goggles' own buttons: a remote that
    /// flies the aircraft has none here
    pub fn answer(app: &CStr, (x, y, w, h): (i32, i32, i32, i32), wish: u32) -> Option<Self> {
        // SAFETY: the toolkit copies the name; NULL means that it could not open
        let ui = unsafe { tg_ui_open_popup_for(app.as_ptr(), x, y, w, h, wish) };
        // SAFETY: just opened, and nobody else has it
        let screen = unsafe { Borrowed::new(ui) }.map(Self)?;
        // SAFETY: the screen is open
        unsafe {
            tg_ui_motion(ui, 0);
            tg_ui_hung_end(ui);
            #[cfg(target_os = "android")]
            tg_ui_key_sounds(ui);
        }
        Some(screen)
    }
    /// Nobody sees it, and it was told to end from the start: for tests
    pub fn unseen(app: &CStr) -> Option<Self> {
        // SAFETY: as in open()
        unsafe { Borrowed::new(tg_ui_open_canvas(app.as_ptr())) }.map(Self)
    }
    /// The next thing may take so long; 0: done
    pub fn promise(&mut self, ms: i32) {
        // SAFETY: the screen is open
        unsafe { tg_ui_promise(self.0.ui.as_ptr(), ms) }
    }
    /// Back has opened it, and the next Back may come at once
    pub fn early_back(&mut self) {
        // SAFETY: the screen is open
        unsafe { tg_ui_early_back(self.0.ui.as_ptr()) }
    }
    /// The toolkit was told to end this program: from then on it says Exit every time, without waiting. Back held, it says it
    /// once. No button gets lost: without time to wait it does not read them
    pub fn is_told_to_end(&mut self) -> bool {
        self.key(0) == Some(Key::Exit) && self.key(0) == Some(Key::Exit)
    }
    pub fn canvas(&mut self) -> &mut impl Canvas {
        &mut self.0
    }
    pub fn present(&mut self) {
        // SAFETY: the screen is open. Its answer only says whether a picture was shown: the next one tries again
        unsafe { tg_ui_present(self.0.ui.as_ptr()) };
    }
    /// As `present`, when nothing was drawn since the last one but on these lines, through the canvas's pixels
    pub fn present_lines(&mut self, lines: &Lines) {
        // SAFETY: the screen is open, and it reads as many as TG_UI_LINES, while this call lasts
        unsafe { tg_ui_present_lines(self.0.ui.as_ptr(), lines.as_ptr()) };
    }
    pub fn key(&mut self, wait_ms: i32) -> Option<Key> {
        // SAFETY: the screen is open
        Key::from_number(unsafe { tg_ui_key(self.0.ui.as_ptr(), wait_ms) })
    }
}

impl Screen {
    /// What key() has given last and is still pressed: a direction, or the press. From the first call on the system's own repeats
    /// are no keys any more
    pub fn held(&mut self) -> Option<Key> {
        // SAFETY: the screen is open
        Key::from_number(unsafe { tg_ui_held(self.0.ui.as_ptr()) })
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        // SAFETY: it was opened by open(), and this is its last use
        unsafe { tg_ui_close(self.0.ui.as_ptr()) }
        // SAFETY: a number each. The toolkit's own only counts while it is open
        unsafe { libc::signal(libc::SIGTERM, libc::SIG_DFL) };
    }
}
