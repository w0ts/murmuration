#!/usr/bin/env python3
"""The view "Goggles" is the goggles themselves: what is clicked there may do all that their own buttons may. The page's tab "Screen"
keeps the limits of a browser far away (rust/home/src/remote.rs). Once, on tree/."""
import pathlib
import sys

tree = pathlib.Path(sys.argv[1])
CHANGES = [
    ("rust/home/src/remote.rs", "/// Whether this button may be pressed on this page at all.", """/// Who presses wears the goggles
static WEARER: AtomicBool = AtomicBool::new(false);

pub fn wears(is: bool) {
    WEARER.store(is, Ordering::Relaxed);
}

pub fn is_worn() -> bool {
    WEARER.load(Ordering::Relaxed)
}

/// Whether this button may be pressed on this page at all."""),
    ("rust/home/src/remote.rs", "use std::collections::VecDeque;\n", "use std::collections::VecDeque;\nuse std::sync::atomic::{AtomicBool, Ordering};\n"),
    ("rust/home/src/remote.rs", "        Key::Back | Key::Exit => true,\n", "        Key::Back | Key::Exit => true,\n        _ if is_worn() => true,\n"),
    ("rust/home/src/remote.rs", "    match wish {\n        // where to", "    match wish {\n        _ if is_worn() => true,\n        // where to"),
    # a drone may be armed: that keeps others from pressing, never the wearer
    ("rust/app/src/remote.rs", "        let why = if is_ours && !self.over_dji.is_open() {", "        let why = if is_ours && remote::is_worn() {\n            None\n        } else if is_ours && !self.over_dji.is_open() {"),
    ("rust/app/src/lib.rs", "pub use run::{run, Rounds};", "pub use home_pages::remote::wears;\npub use run::{run, Rounds};"),
]
# load-fifteen answers a click that came too late with two commas, which no browser reads: "Goggles not responding". Until it is mended there
LATE = tree / "rust/home/src/web.rs"
LATE.write_text(LATE.read_text().replace('out.push_str(",\\"late\\":true");', 'out.push_str("\\"late\\":true,");'))
for name, old, new in CHANGES:
    file = tree / name
    text = file.read_text()
    assert text.count(old) == 1, (name, text.count(old), old)
    file.write_text(text.replace(old, new))
