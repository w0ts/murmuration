//! tinkerglass's drawing toolkit (device/lib/ui/tg_ui.h) behind safe functions. Only what Home uses.

pub mod arrows;
pub mod button;
pub mod card;
pub mod child;
pub mod contract;
pub mod pad;
pub mod redraw;
pub mod socket;
pub mod tg;

use std::ffi::{c_char, c_int, CStr, CString};
use std::marker::PhantomData;
use std::os::fd::RawFd;
use std::ptr::NonNull;
use std::rc::Rc;

use redraw::{common, is_empty, mix, mix_all, Part, ALL};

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
    fn tg_ui_key(ui: *mut Raw, timeout_ms: c_int) -> c_int;
    fn tg_ui_held(ui: *mut Raw) -> c_int;
    fn tg_ui_pressed_us(ui: *const Raw) -> i64;
    fn tg_ui_wake(ui: *mut Raw, fd: c_int);
    fn tg_ui_note(ui: *mut Raw);
    fn tg_ui_noted(ui: *mut Raw, area: *mut c_int) -> u64;
    fn tg_ui_clip(ui: *mut Raw, x0: c_int, y0: c_int, x1: c_int, y1: c_int);
    fn tg_ui_rect(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int, radius: c_int, argb: u32);
    fn tg_ui_outline(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int, radius: c_int, width: c_int, argb: u32);
    fn tg_ui_text(ui: *mut Raw, font: c_int, x: c_int, y: c_int, s: *const c_char, argb: u32) -> c_int;
    fn tg_ui_text_edged(ui: *mut Raw, font: c_int, x: c_int, y: c_int, s: *const c_char, argb: u32, edge: u32, by: c_int) -> c_int;
    fn tg_ui_text_width(ui: *mut Raw, font: c_int, s: *const c_char) -> c_int;
    fn tg_ui_line_height(ui: *mut Raw, font: c_int) -> c_int;
    fn tg_ui_pixels(ui: *mut Raw) -> *mut u32;
    fn tg_ui_pixels_in(ui: *mut Raw, x: c_int, y: c_int, w: c_int, h: c_int) -> *mut u32;
}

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
    pub fn number(self) -> i32 {
        self as i32 + 1
    }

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

/// Draws a tile into the canvas's pixels, only within the first area: that, the tile, its radius, and its colour
pub type Tile = Rc<dyn Fn(&mut [u32], [i32; 4], [i32; 4], i32, u32)>;

/// How far a pixel is from the corner, across and down, and its colour: its new colour
pub type Pixels = Rc<dyn Fn(i32, i32, u32) -> u32>;

/// What a page draws on: the toolkit, or a test's list of what was drawn.
pub trait Canvas {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32);
    /// As `rect`, but where there are pixels `_with` draws it
    fn tile(&mut self, [x, y, w, h]: [i32; 4], radius: i32, color: u32, _with: Tile) {
        self.rect(x, y, w, h, radius, color);
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32);
    /// `y`: the top of the line
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32);
    /// The same with an edge round the letters: its colour, and how wide it is
    fn edged(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32, (edge, by): (u32, i32)) {
        for (dx, dy) in [(-by, -by), (by, -by), (-by, by), (by, by)] {
            self.text(font, x + dx, y + dy, text, edge);
        }
        self.text(font, x, y, text, color);
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32;
    fn line_height(&mut self, font: Font) -> i32;
    /// Nothing is left there (x, y, width, height): whatever is below the screen is seen
    fn wipe(&mut self, area: [i32; 4]);
    /// Each pixel there anew. `what` tells `f` apart from every other one: where the same is painted again, nothing has changed. Outside of
    /// the screen: nothing
    fn paint(&mut self, what: u64, area: [i32; 4], f: Pixels);
    /// All of the canvas is the background, that whoever shows the page has. `what` it is, as in `paint`. False: there is none here
    fn ground(&mut self, _what: u64) -> bool {
        false
    }
    /// A picture is seen through what is drawn: letters have an edge there
    fn has_edges(&self) -> bool {
        false
    }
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
    /// A page that is only noted, and drawn later. `None`: each call draws at once
    page: Option<Page>,
    _of: PhantomData<&'a mut Raw>,
}

/// What was asked of a canvas. Places are x, y, width, height
enum Call {
    Rect {
        place: [i32; 4],
        radius: i32,
        color: u32,
    },
    /// The same, and `with` draws it
    Tile {
        place: [i32; 4],
        radius: i32,
        color: u32,
        with: Tile,
    },
    Outline {
        place: [i32; 4],
        edge: Edge,
        color: u32,
    },
    Text {
        font: Font,
        x: i32,
        y: i32,
        text: CString,
        color: u32,
        /// Round it: its colour, and how wide it is
        edge: Option<(u32, i32)>,
    },
    Wipe([i32; 4]),
    Paint {
        what: u64,
        place: [i32; 4],
        f: Pixels,
    },
    Ground(u64),
}

/// The calls that a page is made of
#[derive(Default)]
struct Page(Vec<(Part, Call)>);

/// Draws the background into the canvas's pixels, only within this part
pub type Ground<'g> = &'g dyn Fn(&mut [u32], redraw::Box);

impl Borrowed<'_> {
    /// # Safety
    /// `ui` is NULL or an open screen that nobody else uses while the result lives.
    pub unsafe fn new(ui: *mut Raw) -> Option<Self> {
        NonNull::new(ui).map(|ui| Self { ui, page: None, _of: PhantomData })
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

fn up_to_nul(text: &str) -> CString {
    let end = text.bytes().position(|b| b == 0).unwrap_or(text.len());
    // there is no NUL in it any more
    CString::new(&text.as_bytes()[..end]).unwrap_or_default()
}

impl Canvas for Borrowed<'_> {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, radius: i32, color: u32) {
        self.call(Call::Rect { place: [x, y, w, h], radius, color });
    }
    fn tile(&mut self, place: [i32; 4], radius: i32, color: u32, with: Tile) {
        self.call(Call::Tile { place, radius, color, with });
    }
    fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, edge: Edge, color: u32) {
        self.call(Call::Outline { place: [x, y, w, h], edge, color });
    }
    fn text(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32) {
        self.call(Call::Text { font, x, y, text: up_to_nul(text), color, edge: None });
    }
    fn edged(&mut self, font: Font, x: i32, y: i32, text: &str, color: u32, edge: (u32, i32)) {
        self.call(Call::Text { font, x, y, text: up_to_nul(text), color, edge: Some(edge) });
    }
    fn text_width(&mut self, font: Font, text: &str) -> i32 {
        // SAFETY: the screen is open; the text lives until the call is over and the toolkit does not keep it
        with_c(text, |s| unsafe { tg_ui_text_width(self.ui.as_ptr(), font as c_int, s) })
    }
    fn line_height(&mut self, font: Font) -> i32 {
        // SAFETY: the screen is open
        unsafe { tg_ui_line_height(self.ui.as_ptr(), font as c_int) }
    }
    fn wipe(&mut self, area: [i32; 4]) {
        self.call(Call::Wipe(area));
    }
    fn paint(&mut self, what: u64, area: [i32; 4], f: Pixels) {
        self.call(Call::Paint { what, place: area, f });
    }
    fn ground(&mut self, what: u64) -> bool {
        // drawn at once, there is nobody who has it
        let is_noted = self.page.is_some();
        if is_noted {
            self.call(Call::Ground(what));
        }
        is_noted
    }
    fn pixels(&mut self, x: i32, y: i32, w: i32, h: i32) -> Option<&mut [u32]> {
        // below a page that is only noted they are not those that it will have
        if self.page.is_some() {
            return None;
        }
        self.all_pixels([x, y, w, h])
    }
}

/// On the canvas
fn corners([x, y, w, h]: [i32; 4]) -> redraw::Box {
    common([x, y, x.saturating_add(w), y.saturating_add(h)], ALL)
}

/// Each line of this part, from the top
fn lines(px: &mut [u32], [x0, y0, x1, y1]: redraw::Box, mut f: impl FnMut(i32, &mut [u32])) {
    for y in y0..y1 {
        f(y, &mut px[(y * WIDTH + x0) as usize..(y * WIDTH + x1) as usize]);
    }
}

impl Borrowed<'_> {
    /// Only there they may be changed: x, y, width, height
    fn all_pixels(&mut self, [x, y, w, h]: [i32; 4]) -> Option<&mut [u32]> {
        // SAFETY: the screen is open; the toolkit cuts what lies outside the canvas
        let all = NonNull::new(unsafe { tg_ui_pixels_in(self.ui.as_ptr(), x, y, w, h) })?;
        // SAFETY: the canvas is as large as this, and nobody else draws while `self` is borrowed
        Some(unsafe { std::slice::from_raw_parts_mut(all.as_ptr(), (WIDTH * HEIGHT) as usize) })
    }

    fn call(&mut self, call: Call) {
        if self.page.is_none() {
            return self.run(&call, ALL, &|_, _| {});
        }
        let part = self.part(&call);
        if let Some(page) = &mut self.page {
            page.0.push((part, call));
        }
    }

    /// The toolkit itself says where its calls draw, and all that decides their pixels
    fn part(&mut self, call: &Call) -> Part {
        let ui = self.ui.as_ptr();
        let own = |kind, what, place: [i32; 4]| Part { made: mix_all(mix(kind, what), &place), area: corners(place), hides: false };
        match call {
            Call::Wipe(area) => Part { hides: true, ..own(1, 0, *area) },
            Call::Paint { what, place, .. } => own(2, *what, *place),
            // two that draw the same tile in two ways are not told apart: whoever has another way has another ground, too
            Call::Tile { place, radius, color, .. } => own(4, mix(*radius as u64, (*color).into()), *place),
            Call::Ground(what) => Part { hides: true, ..own(3, *what, [0, 0, WIDTH, HEIGHT]) },
            _ => {
                let mut area = [0; 4];
                // SAFETY: the screen is open, and the toolkit writes four numbers
                let made = unsafe {
                    tg_ui_note(ui);
                    self.toolkit(call);
                    tg_ui_noted(ui, area.as_mut_ptr())
                };
                Part { made, area, hides: matches!(call, Call::Rect { radius: 0, color, .. } if color >> 24 == 255) }
            }
        }
    }

    /// Inside of `part` only, which is on the canvas
    fn run(&mut self, call: &Call, part: redraw::Box, ground: Ground) {
        let place = match call {
            Call::Wipe(place) | Call::Paint { place, .. } | Call::Tile { place, .. } => corners(*place),
            Call::Ground(_) => ALL,
            _ => return self.toolkit(call),
        };
        let part = common(place, part);
        if is_empty(part) {
            return;
        }
        let within = [part[0], part[1], part[2] - part[0], part[3] - part[1]];
        let Some(px) = self.all_pixels(within) else { return };
        match call {
            Call::Tile { place, radius, color, with } => with(px, within, *place, *radius, *color),
            Call::Paint { place: [x, y, ..], f, .. } => lines(px, part, |row, line| {
                (part[0]..).zip(line).for_each(|(column, p)| *p = f(column - x, row - y, *p));
            }),
            Call::Ground(_) => ground(px, part),
            _ => lines(px, part, |_, line| line.fill(0)),
        }
    }

    fn toolkit(&mut self, call: &Call) {
        let ui = self.ui.as_ptr();
        // SAFETY: the screen is open; the toolkit cuts what lies outside the canvas, and does not keep the text
        unsafe {
            match call {
                Call::Rect { place: [x, y, w, h], radius, color } => tg_ui_rect(ui, *x, *y, *w, *h, *radius, *color),
                Call::Outline { place: [x, y, w, h], edge, color } => tg_ui_outline(ui, *x, *y, *w, *h, edge.radius, edge.width, *color),
                Call::Text { font, x, y, text, color, edge: None } => {
                    tg_ui_text(ui, *font as c_int, *x, *y, text.as_ptr(), *color);
                }
                Call::Text { font, x, y, text, color, edge: Some((edge, by)) } => {
                    tg_ui_text_edged(ui, *font as c_int, *x, *y, text.as_ptr(), *color, *edge, *by);
                }
                Call::Wipe(_) | Call::Paint { .. } | Call::Tile { .. } | Call::Ground(_) => {}
            }
        }
    }

    fn clip(&mut self, [x0, y0, x1, y1]: redraw::Box) {
        // SAFETY: the screen is open
        unsafe { tg_ui_clip(self.ui.as_ptr(), x0, y0, x1, y1) }
    }
}

/// The screen and the buttons, given back when it is dropped.
pub struct Screen(Borrowed<'static>, Vec<Part>);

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
        let screen = unsafe { Borrowed::new(ui) }.map(|b| Self(b, vec![]))?;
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
        let screen = unsafe { Borrowed::new(ui) }.map(|b| Self(b, vec![]))?;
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
        unsafe { Borrowed::new(tg_ui_open_canvas(app.as_ptr())) }.map(|b| Self(b, vec![]))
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
    /// Each call draws at once. What is there afterwards is not known: the next `show_page` draws all of its page
    pub fn canvas(&mut self) -> &mut impl Canvas {
        self.1.clear();
        &mut self.0
    }
    /// The canvas as it is, also while the next page is noted. Whoever changes it puts it back before the next `show_page`
    pub fn pixels(&mut self) -> Option<&mut [u32]> {
        self.0.all_pixels([0; 4])
    }
    /// All of a page is drawn on this, and `show_page` brings it to the canvas
    pub fn page(&mut self) -> &mut impl Canvas {
        self.0.page = Some(Page::default());
        &mut self.0
    }
    /// The next `show_page` draws all of its page
    pub fn forget_page(&mut self) {
        self.1.clear();
    }
    /// Only where it is not as the last one: the pixels are the same as if all of it was drawn anew. Where that was
    pub fn show_page(&mut self, ground: Ground) -> Vec<redraw::Box> {
        let (now, calls): (Vec<Part>, Vec<Call>) = self.0.page.take().unwrap_or_default().0.into_iter().unzip();
        let only = redraw::changed(&self.1, &now);
        for part in &only {
            self.0.clip(*part);
            for (_, call) in now.iter().zip(&calls).filter(|(p, _)| !is_empty(common(p.area, *part))) {
                self.0.run(call, *part, ground);
            }
        }
        self.0.clip(ALL);
        self.1 = now;
        only
    }
    pub fn present(&mut self) {
        // SAFETY: the screen is open. Its answer only says whether a picture was shown: the next one tries again
        unsafe { tg_ui_present(self.0.ui.as_ptr()) };
    }
    pub fn key(&mut self, wait_ms: i32) -> Option<Key> {
        self.key_or(wait_ms, None)
    }
    /// The same, and `None` at once when there is something to read from `bell`. It is only looked at, and stays open meanwhile
    pub fn key_or(&mut self, wait_ms: i32, bell: Option<RawFd>) -> Option<Key> {
        // SAFETY: the screen is open. A number that is no open file wakes nobody up
        Key::from_number(unsafe {
            tg_ui_wake(self.0.ui.as_ptr(), bell.unwrap_or(-1));
            tg_ui_key(self.0.ui.as_ptr(), wait_ms)
        })
    }
}

impl Screen {
    /// What key() has given last and is still pressed: a direction, or the press. From the first call on the system's own repeats
    /// are no keys any more
    pub fn held(&mut self) -> Option<Key> {
        // SAFETY: the screen is open
        Key::from_number(unsafe { tg_ui_held(self.0.ui.as_ptr()) })
    }

    /// When the button of the last key was pressed, by the kernel's own note: microseconds of `tg::now_us`. 0: none yet
    pub fn pressed_us(&self) -> i64 {
        // SAFETY: the screen is open
        unsafe { tg_ui_pressed_us(self.0.ui.as_ptr()) }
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
