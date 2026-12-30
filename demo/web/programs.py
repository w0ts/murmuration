#!/usr/bin/env python3
"""The programs that Home starts, the player and the one for the front camera: a browser has none, the page plays them (rust/made_up.rs,
js/programs.js). And the flock: there at once, and still for who wants no motion. After rounds.py. Once, on tree/."""
import pathlib
import shutil
import sys

web, rust = pathlib.Path(__file__).resolve().parent, pathlib.Path(sys.argv[1]) / "rust"
HERE, ELSEWHERE = '#[cfg(target_os = "emscripten")]\n', '#[cfg(not(target_os = "emscripten"))]\n'
shutil.copy(web / "rust/made_up.rs", rust / "ui/src/made_up.rs")


def change(name, *pairs):
    file = rust / name
    text = file.read_text()
    for old, new in pairs:
        assert text.count(old) == 1, (name, text.count(old), old)
        text = text.replace(old, new)
    file.write_text(text)


change("ui/src/lib.rs", ("pub mod child;\n", f"pub mod child;\n{HERE}mod made_up;\n"),
       ("    pub(crate) fn tg_ui_popup_video()", f"    {ELSEWHERE}    pub(crate) fn tg_ui_popup_video()"))
change("ui/src/child.rs",
       ("use std::process::{Child, Command, ExitStatus, Stdio};\n", f"{ELSEWHERE}pub use std::process::Child;\nuse std::process::ExitStatus;\n{ELSEWHERE}use std::process::{{Command, Stdio}};\n"),
       ("use crate::tg;\n", f"{HERE}pub use crate::made_up::{{end, end_later, give_picture, start, start_with_us, Child}};\nuse crate::tg;\n"),
       *((f"\n{comment}\npub fn {name}(", f"\n{comment}\n{ELSEWHERE}pub fn {name}(") for comment, name in [
           ("/// Starts it with pipes to and from it, which never make us wait. It ends first when the goggles run out of memory", "start"),
           ("/// Starts one that is never on without us, with our own output. It, too, ends first when the memory runs out", "start_with_us"),
           ("/// Asks it to end", "end"),
           ("/// Asks it to end once what it lies over has gone (mods/home/over)", "end_later")]),
       ("fn tell(child: &Child,", f"{ELSEWHERE}fn tell(child: &Child,"))
# only its start uses these
change("ui/src/child.rs", ("use std::os::unix::process::{CommandExt, ExitStatusExt};\n", f"{ELSEWHERE}use std::os::unix::process::CommandExt;\nuse std::os::unix::process::ExitStatusExt;\n"),
       ("use std::os::fd::AsFd;\n", f"{ELSEWHERE}use std::os::fd::AsFd;\n"), ("use std::os::fd::AsRawFd;\n", f"{ELSEWHERE}use std::os::fd::AsRawFd;\n"),
       ("use std::path::{Path, PathBuf};\n", f"use std::path::Path;\n{ELSEWHERE}use std::path::PathBuf;\n"),
       ('#[cfg(not(target_os = "android"))]\nfn score()', '#[cfg(not(any(target_os = "android", target_os = "emscripten")))]\nfn score()'),
       ("const FIRST_TEXT:", f"{ELSEWHERE}const FIRST_TEXT:"), ("fn first_to_go(", f"{ELSEWHERE}fn first_to_go("), ("fn without_waiting(", f"{ELSEWHERE}fn without_waiting("),
       # nor has it a screen's memory to give away
       ("const PICTURE: &str", f"{ELSEWHERE}const PICTURE: &str"), ("pub fn give_picture(", f"{ELSEWHERE}pub fn give_picture("))
for name in ["home/src/player.rs", "home/src/previews.rs", "home/src/making.rs", "app/src/room.rs", "app/src/all_drones.rs"]:
    change(name, ("use std::process::{Child, ", "use home_ui::child::Child;\nuse std::process::{"))

# the goggles have to start first, and a page in a browser has nothing else to do
change("app/src/backdrop.rs",
       ("const LATER_MS: i64 = 3000;", 'const LATER_MS: i64 = if cfg!(target_os = "emscripten") { 0 } else { 3000 };'),
       ("/// Something that takes long, in a thread of its own\n", """/// Who looks wants nothing to move
static STILL: AtomicBool = AtomicBool::new(false);

pub fn still(is: bool) {
    STILL.store(is, Ordering::Relaxed);
}

/// Something that takes long, in a thread of its own
"""),
       ("use std::sync::mpsc::", "use std::sync::atomic::{AtomicBool, Ordering};\nuse std::sync::mpsc::"),
       ("        if !flies {\n", """        let stands = flies && STILL.load(Ordering::Relaxed);
        // it has not been on any page yet
        if stands && self.sky.last == 0 {
            (self.sky.last, self.dirty) = (1, true);
        }
        if !flies || stands {
"""))
change("app/src/lib.rs", ("pub use run::{run, Rounds};", "pub use backdrop::still;\npub use run::{run, Rounds};"))

# what is pressed in the view "Goggles" sounds as their own buttons do (lib/ui/ui.c sends it, js/sound.js plays it)
lib = rust / "ui/src/lib.rs"
text = lib.read_text()
assert text.count('#[cfg(target_os = "android")]') >= 5
for old, n in [('#[cfg(target_os = "android")]\n    fn tg_ui_key_sounds(', 1), ('#[cfg(target_os = "android")]\n        // SAFETY: the screen is open\n        unsafe {\n            tg_ui_key_sounds(', 1)]:
    assert text.count(old) == n, old
    text = text.replace(old, old.replace('target_os = "android"', 'any(target_os = "android", target_os = "emscripten")'))
lib.write_text(text)
change("ui/src/lib.rs",
       ("    fn tg_ui_present(ui: *mut Raw) -> c_int;\n", f"    {HERE}    fn tg_ui_key_sound(ui: *mut Raw, key: c_int);\n    fn tg_ui_present(ui: *mut Raw) -> c_int;\n"),
       ("    /// The next thing may take so long; 0: done\n", f"""    /// This key came from the page, and is as good as one of the goggles' own
    {HERE}    pub fn key_sound(&mut self, key: Key) {{
        // SAFETY: the screen is open. The toolkit counts its keys from 1
        unsafe {{ tg_ui_key_sound(self.0.ui.as_ptr(), key as c_int + 1) }}
    }}
    /// The next thing may take so long; 0: done
"""))
change("app/src/remote.rs", ("        (self.remote_next(), self.remote.down())\n", f"""        let next = self.remote_next();
        {HERE}        if let (Some(key), Some(screen), true) = (next, &mut self.screen, remote::is_worn()) {{
            screen.key_sound(key);
        }}
        (next, self.remote.down())
"""))
