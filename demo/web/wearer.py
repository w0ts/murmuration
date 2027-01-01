#!/usr/bin/env python3
"""The view "Goggles" is the goggles themselves: what is clicked there may do all that their own buttons may, as from somebody who has
logged in (js/site.js). The page's tab "Screen" has the limits of a guest. Here: its keys sound. Once, on tree/."""
import pathlib
import sys

tree = pathlib.Path(sys.argv[1])
CHANGES = [
    ("rust/home/src/remote.rs", "/// As [`cuts`], of a text that was typed", """/// Who presses wears the goggles
static WEARER: AtomicBool = AtomicBool::new(false);

pub fn wears(is: bool) {
    WEARER.store(is, Ordering::Relaxed);
}

pub fn is_worn() -> bool {
    WEARER.load(Ordering::Relaxed)
}

/// As [`cuts`], of a text that was typed"""),
    ("rust/home/src/remote.rs", "use std::collections::VecDeque;\n", "use std::collections::VecDeque;\nuse std::sync::atomic::{AtomicBool, Ordering};\n"),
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
