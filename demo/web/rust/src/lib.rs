//! Home for the browser: the page calls it for each picture. And the pages that the goggles serve, from their own source.

// the plugin's file, unchanged: not all of it is used here
#[path = "../../../tree/os/plugins/airdrop/src/page.rs"]
pub mod page;
#[path = "../../../tree/rust/home/src/theme.rs"]
pub mod theme;

use std::cell::RefCell;
use std::ptr;

use home_app::Rounds;

/// Of the goggles in the demo
const NAME: &str = "Goggles";
const ADDRESS: &str = "goggles.local";

thread_local!(static HOME: RefCell<Option<Rounds>> = const { RefCell::new(None) });
// What was asked for last: JavaScript copies it at once
thread_local!(static GIVEN: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });

/// Whether Home is there. Its places come from the environment, as in the simulator
#[no_mangle]
pub extern "C" fn home_begin() -> bool {
    let rounds = Rounds::begin();
    let is = rounds.is_some();
    HOME.with_borrow_mut(|home| *home = rounds);
    is
}

/// Never waits. Whether it goes on
#[no_mangle]
pub extern "C" fn home_round() -> bool {
    HOME.with_borrow_mut(|home| home.as_mut().is_some_and(Rounds::round))
}

/// Whether what the page presses comes from who wears the goggles
#[no_mangle]
pub extern "C" fn home_wears(is: bool) {
    home_app::wears(is);
}

/// Whether the flock stands still
#[no_mangle]
pub extern "C" fn home_still(is: bool) {
    home_app::still(is);
}

fn give(bytes: Vec<u8>) -> *const u8 {
    GIVEN.with_borrow_mut(|given| {
        *given = bytes;
        given.as_ptr()
    })
}

#[no_mangle]
pub extern "C" fn site_length() -> usize {
    GIVEN.with_borrow(Vec::len)
}

/// A page as the goggles serve it. 0 Recordings, 1 Settings, 2 Logs, 3 Screen, 4 Mac app, 5 About
#[no_mangle]
pub extern "C" fn site_page(which: u32) -> *const u8 {
    if which == 3 {
        return give(page::screen(NAME, "demo", true, false));
    }
    if which == 5 {
        return give(page::about(NAME, Some(include_str!("../../../out/version").trim()), page::SOURCE_ADDRESS));
    }
    #[cfg(feature = "mac-app")]
    if which == 4 {
        return give(page::mac_app(NAME, page::MAC_APP_ADDRESS));
    }
    let path = match which {
        0 => page::RECORDINGS,
        1 => page::SETTINGS,
        _ => page::LOGS,
    };
    give(page::home(NAME, &[ADDRESS.to_owned()], path, "demo"))
}

/// A recording's small picture as a JPEG. NULL: it is none
///
/// # Safety
/// `bytes`: so many of them, for as long as this runs
#[no_mangle]
pub unsafe extern "C" fn site_small(bytes: *const u8, length: usize) -> *const u8 {
    // SAFETY: as the caller says
    let bytes = unsafe { std::slice::from_raw_parts(bytes, length) };
    page::small(bytes).map_or(ptr::null(), give)
}
