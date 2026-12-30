//! Libraries that are loaded while the program runs: nothing of them is built in or shipped.

use std::ffi::{c_int, c_void, CStr};
use std::ptr::NonNull;

/// Loaded, and never unloaded
#[derive(Clone, Copy)]
pub struct Library(*mut c_void);

impl Library {
    /// Whatever is loaded already
    pub const LOADED: Self = Self(libc::RTLD_DEFAULT);

    /// `flags`: as dlopen has them
    ///
    /// # Safety
    /// Loading runs code of the library: it must be one that is known.
    pub unsafe fn open(name: &CStr, flags: c_int) -> Option<Self> {
        // SAFETY: a C string that is not kept; the caller knows the library
        let library = unsafe { libc::dlopen(name.as_ptr(), flags) };
        (!library.is_null()).then_some(Self(library))
    }

    /// The address of a function
    pub fn find(self, name: &CStr) -> Option<NonNull<c_void>> {
        // SAFETY: a library that stays loaded, or RTLD_DEFAULT, and a C string that is not kept
        NonNull::new(unsafe { libc::dlsym(self.0, name.as_ptr()) })
    }
}

/// Why the last `open` failed
pub fn why() -> String {
    // SAFETY: it gives null, or a C string that is good until the next call: it is copied at once
    unsafe {
        let text = libc::dlerror();
        if text.is_null() {
            return String::new();
        }
        CStr::from_ptr(text).to_string_lossy().into_owned()
    }
}
