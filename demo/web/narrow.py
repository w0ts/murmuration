#!/usr/bin/env python3
"""The few places where Home counts on 64 bits, or on what emscripten does not have. Once, on tree/."""
import pathlib
import sys

tree = pathlib.Path(sys.argv[1])
CHANGES = [
    # DJI's library is only ever loaded on the goggles
    ("os/sys/src/libraries.rs", "\nconst _: () = assert!(size_of::<ChannelAttr>()", '\n#[cfg(target_pointer_width = "64")]\nconst _: () = assert!(size_of::<ChannelAttr>()'),
    ("os/sys/src/libraries.rs", "\nconst _: () = assert!(size_of::<ReceiverAttr>()", '\n#[cfg(target_pointer_width = "64")]\nconst _: () = assert!(size_of::<ReceiverAttr>()'),
    ("rust/ui/src/tg.rs", "t.tv_sec * 1000 + t.tv_nsec / 1_000_000", "t.tv_sec * 1000 + i64::from(t.tv_nsec) / 1_000_000"),
    ("rust/ui/src/tg.rs", "t.tv_sec * 1_000_000 + t.tv_nsec / 1000\n", "t.tv_sec * 1_000_000 + i64::from(t.tv_nsec) / 1000\n"),
    ("rust/ui/src/tg.rs", "unsafe { libc::sysconf(libc::_SC_CLK_TCK) }", "i64::from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) })"),
    # core.display's side, which a page does not have
    ("forks/tinkerglass/device/sdk/tg_popvideo.h", "/* As recv. What is handed over", "#ifndef __EMSCRIPTEN__\n/* As recv. What is handed over"),
    ("forks/tinkerglass/device/sdk/tg_popvideo.h", "    return n;\n}\n", "    return n;\n}\n#endif\n"),
    # Rust's library has no locks there
    ("rust/disk/src/look.rs", "    match file.try_lock_shared() {", "    match try_lock_shared(&file) {"),
    ("rust/disk/src/look.rs", "/// By taking it for a moment,", """#[cfg(target_os = "emscripten")]
use web_locks::try_lock_shared;

#[cfg(not(target_os = "emscripten"))]
fn try_lock_shared(file: &File) -> Result<(), TryLockError> {
    file.try_lock_shared()
}

/// By taking it for a moment,"""),
    ("rust/disk/Cargo.toml", "[lints.rust]", """[target.'cfg(target_os = "emscripten")'.dependencies]
web-locks = { path = "../../../web/rust/locks" }

[lints.rust]"""),
]
for name, old, new in CHANGES:
    file = tree / name
    text = file.read_text()
    if new in text:
        continue
    assert text.count(old) == 1, (name, old)
    file.write_text(text.replace(old, new))
