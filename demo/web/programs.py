#!/usr/bin/env python3
"""The programs that Home starts, the player and the one for the front camera: a browser has none, the page plays them (rust/made_up.rs,
js/programs.js). After rounds.py. Once, on tree/."""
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
       ("use crate::tg;\n", f"{HERE}pub use crate::made_up::{{end, end_after_receiver, end_later, give_picture, start, start_with_us, Child}};\nuse crate::tg;\n"),
       *((f"\n{comment}\npub fn {name}(", f"\n{comment}\n{ELSEWHERE}pub fn {name}(") for comment, name in [
           ("/// Starts it with pipes to and from it, which never make us wait. It ends first when the goggles run out of memory", "start"),
           ("/// Starts one that is never on without us, with our own output, or a pipe for its errors that never makes us wait. It, too, ends first when the memory runs out", "start_with_us"),
           ("/// Asks it to end", "end"),
           ("/// Asks it to end once what it lies over has gone (mods/home/over)", "end_later"),
           ("/// The same, and a receiver is what lets that go", "end_after_receiver")]),
       ("fn tell(child: &Child,", f"{ELSEWHERE}fn tell(child: &Child,"))
# only its start uses these
change("ui/src/child.rs", ("use std::os::unix::process::{CommandExt, ExitStatusExt};\n", f"{ELSEWHERE}use std::os::unix::process::CommandExt;\nuse std::os::unix::process::ExitStatusExt;\n"),
       ("use std::os::fd::AsFd;\n", f"{ELSEWHERE}use std::os::fd::AsFd;\n"), ("use std::os::fd::AsRawFd;\n", f"{ELSEWHERE}use std::os::fd::AsRawFd;\n"),
       ("use std::path::{Path, PathBuf};\n", f"use std::path::Path;\n{ELSEWHERE}use std::path::PathBuf;\n"),
       ('#[cfg(not(target_os = "android"))]\nfn score()', '#[cfg(not(any(target_os = "android", target_os = "emscripten")))]\nfn score()'),
       ("const FIRST_TEXT:", f"{ELSEWHERE}const FIRST_TEXT:"), ("fn first_to_go(", f"{ELSEWHERE}fn first_to_go("), ("fn without_waiting(", f"{ELSEWHERE}fn without_waiting("), ("fn quick_or_ended(", f"{ELSEWHERE}fn quick_or_ended("),
       # nor has it a screen's memory to give away
       ("const PICTURE: &str", f"{ELSEWHERE}const PICTURE: &str"), ("pub fn give_picture(", f"{ELSEWHERE}pub fn give_picture("))
# all of Home that keeps a program: also a part that is new in this version
keep = [file for part in ("home", "app") for file in sorted((rust / part / "src").rglob("*.rs")) if "use std::process::{Child, " in file.read_text()]
assert len(keep) >= 5, keep
for file in keep:
    change(file.relative_to(rust), ("use std::process::{Child, ", "use home_ui::child::Child;\nuse std::process::{"))

# starts one that outlives Home. The page has none, and Home without the file data/home/dji_cut never asks for it
if (rust / "app/src/dji_off.rs").is_file():
    change("app/src/dji_off.rs", ("use std::os::unix::process::CommandExt;\n", ""),
           ("match command.stdin(Stdio::null()).process_group(0).spawn() {", "match child::start_with_us(command.stdin(Stdio::null())) {"))

change("ui/src/pad.rs", ("use std::process::{Child, ", "use std::process::{"), ("use crate::{child, tg, Key};\n", "use crate::child::{self, Child};\nuse crate::{tg, Key};\n"))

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
