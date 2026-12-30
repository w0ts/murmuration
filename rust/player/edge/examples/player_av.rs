//! The player for the tests on a computer: libavcodec in place of the goggles' decoder, a list in place of the display, and a
//! clock that can be made up. All of that is in mods/home/test/out_av.c, and mods/home/test/player.sh builds this.

use std::ffi::c_int;

use home_player::out::{Screen, INPUTS, INPUT_BYTES, PICTURES};
use home_player::source::{About, Codec};
use home_player_edge::here::{start, Clock};
use home_player_edge::signals::wake;

/// Each as large as the goggles' of 1920 x 1080
const PICTURE_KB: i64 = 3400;

#[link(name = "player_av", kind = "static")]
#[link(name = "avcodec")]
#[link(name = "avutil")]
extern "C" {
    fn av_clock_us() -> i64;
    fn av_poll(files: *mut libc::pollfd, n: libc::nfds_t, ms: c_int) -> c_int;
    fn av_open_it(is_h265: c_int, reorders: c_int, pictures: c_int, wake: extern "C" fn()) -> c_int;
    fn av_room() -> c_int;
    fn av_give(data: *const u8, len: usize, number: u32) -> c_int;
    fn av_ready(number: *mut u32) -> c_int;
    fn av_show(picture: c_int);
    fn av_drop(picture: c_int);
    fn av_close_it();
}

extern "C" fn on_wake() {
    wake();
}

struct AvClock;

impl Clock for AvClock {
    fn now(&mut self) -> i64 {
        // SAFETY: it only gives a number
        unsafe { av_clock_us() }
    }

    fn wait(&mut self, files: &mut [libc::pollfd], ms: c_int) -> c_int {
        // SAFETY: as many as the slice has
        unsafe { av_poll(files.as_mut_ptr(), files.len() as libc::nfds_t, ms) }
    }
}

struct Av(usize);

impl Screen for Av {
    fn take_pictures(&mut self, n: usize) {
        self.0 = n;
    }

    fn pictures(&self) -> usize {
        let tried = std::env::var("PLAYER_PICTURES").ok();
        tried.map_or(self.0, |n| n.parse().expect("PLAYER_PICTURES: a number"))
    }

    fn needs_kb(&self, _: &About) -> i64 {
        self.pictures() as i64 * PICTURE_KB + (INPUTS * (INPUT_BYTES / 1024)) as i64
    }

    fn open(&mut self, about: &About) -> Result<(), &'static str> {
        let [is_h265, reorders] = [about.codec == Codec::H265, about.reorders].map(c_int::from);
        // SAFETY: numbers, and a function that may be called from everywhere
        let r = unsafe { av_open_it(is_h265, reorders, self.pictures() as c_int, on_wake) };
        if r == 0 {
            Ok(())
        } else {
            Err("no libavcodec")
        }
    }

    fn has_room(&mut self) -> bool {
        // SAFETY: it only gives a number
        unsafe { av_room() != 0 }
    }

    fn give(&mut self, data: &[u8], number: u32) -> bool {
        // SAFETY: as many bytes as the slice has, which are copied
        unsafe { av_give(data.as_ptr(), data.len(), number) == 0 }
    }

    fn ready(&mut self) -> Option<(usize, u32)> {
        let mut number = 0;
        // SAFETY: it writes to `number`
        let picture = unsafe { av_ready(&mut number) };
        usize::try_from(picture).ok().map(|picture| (picture, number))
    }

    fn show(&mut self, picture: usize) {
        // SAFETY: one that av_ready gave; else it ends the program
        unsafe { av_show(picture as c_int) }
    }

    fn leave_out(&mut self, picture: usize) {
        // SAFETY: one that av_ready gave; else it ends the program
        unsafe { av_drop(picture as c_int) }
    }

    fn close(&mut self) {
        // SAFETY: it is not used after
        unsafe { av_close_it() }
    }
}

fn main() {
    start(Av(PICTURES), AvClock)
}
