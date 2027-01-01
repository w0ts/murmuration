#!/usr/bin/env python3
"""Home's loop, one round at a time (rust/app): what the browser needs of the sources. On the goggles everything stays. Once, on tree/."""
import pathlib
import sys

app = pathlib.Path(sys.argv[1]) / "rust/app/src"


def change(name, *pairs):
    file = app / name
    text = file.read_text()
    if "Rounds" in text or "emscripten" in text:
        return
    for old, new in pairs:
        assert text.count(old) == 1, (name, text.count(old), old)
        text = text.replace(old, new)
    file.write_text(text)


def rounds():
    """Home's own beginning and end, as run() has them in this version: only the loop between them is the page's."""
    file = app / "run.rs"
    text = file.read_text()
    if "Rounds" in text:
        return
    first, loop, last = '    for name in ["data/home", "run/home"] {\n', "    while !app.quit {\n        app.round();\n    }\n", "    ExitCode::SUCCESS\n}\n"
    assert all(text.count(one) == 1 for one in (first, loop, "pub fn run() -> ExitCode {\n", "impl App {\n    pub(crate) fn begin(&mut self) {")), "run.rs"
    at, middle = text.index(first), text.index(loop)
    behind = text.index(last, middle)
    begin, end = text[at:middle], text[middle + len(loop):behind]
    for old, now in (("let Some(_lock) = ", "let Some(lock) = "), ("return ExitCode::SUCCESS }", "return Err(ExitCode::SUCCESS) }"), ("return ExitCode::FAILURE;", "return Err(ExitCode::FAILURE);")):
        assert begin.count(old) == 1, ("run.rs", old)
        begin = begin.replace(old, now)
    assert begin.count("return ") == 2 and "return" not in end, "run.rs: another way out"
    deeper = lambda lines: "".join("    " + line if line.strip() else line for line in lines.splitlines(True))
    text = text[:at] + """    let mut rounds = match Rounds::new(places, start) {
        Ok(rounds) => rounds,
        Err(code) => return code,
    };
    while rounds.round() {}
    rounds.end();
""" + text[behind:]
    text = text.replace("pub fn run() -> ExitCode {\n", f"""impl Rounds {{
    /// `Err`: how the program ends instead
    fn new(places: Places, start: Start) -> Result<Self, ExitCode> {{
{deeper(begin)}        Ok(Self {{ app, _lock: lock }})
    }}

    /// For a page in a browser. `None`: it cannot begin
    pub fn begin() -> Option<Self> {{
        Self::new(Places::find(Path::new("home"))?, Start::Usual).ok()
    }}

    /// Whether it goes on
    pub fn round(&mut self) -> bool {{
        self.app.round();
        strip::round();
        !self.app.quit
    }}

    fn end(self) {{
        let mut app = self.app;
{deeper(end)}    }}
}}

pub fn run() -> ExitCode {{
""")
    text = text.replace("impl App {\n    pub(crate) fn begin(&mut self) {", """/// Home, a round at a time
pub struct Rounds {
    app: App,
    /// As long as we run
    _lock: Option<File>,
}

impl App {
    pub(crate) fn begin(&mut self) {""")
    file.write_text(text)


rounds()
change("strip.rs",
       ("/// For as long as Home runs\npub(crate) fn begin(", """#[cfg(target_os = "emscripten")]
thread_local!(static STRIP: std::cell::RefCell<Option<Strip>> = const { std::cell::RefCell::new(None) });

/// A page in a browser has one thread: the strip has its turn after Home's
#[cfg(target_os = "emscripten")]
pub(crate) fn begin(places: &Places, told: Arc<Told>, drone: Arc<ForStrip>) {
    STRIP.set(Strip::new(places, told, drone));
}

#[cfg(target_os = "emscripten")]
pub(crate) fn round() {
    STRIP.with_borrow_mut(|strip| strip.as_mut().map(Strip::round));
}

/// It has a thread of its own
#[cfg(not(target_os = "emscripten"))]
pub(crate) fn round() {}

/// For as long as Home runs
#[cfg(not(target_os = "emscripten"))]
pub(crate) fn begin("""),
       ("use std::thread;\n", "#[cfg(not(target_os = \"emscripten\"))]\nuse std::thread;\n"))
# while Home is hidden. A page in a browser calls again by itself, and must not wait
change("web.rs",
       ("        match self.door_for(now, ms) {\n", """        if cfg!(target_os = "emscripten") {
            return;
        }
        match self.door_for(now, ms) {
"""))

arrows = app.parent.parent / "ui/src/arrows.rs"
text = arrows.read_text()
if "emscripten" not in text:
    old = """                sleep(Duration::from_millis(u64::try_from(ms).unwrap_or(0)));
                None
            })
        }
    }
}

#[cfg(test)]"""
    assert text.count(old) == 1
    text = text.replace(old, """                // a page in a browser calls again by itself
                if cfg!(not(target_os = "emscripten")) {
                    sleep(Duration::from_millis(u64::try_from(ms).unwrap_or(0)));
                }
                None
            })
        }
    }
}

#[cfg(test)]""")
    arrows.write_text(text)

# a page in a browser has no threads: what has one of its own on the goggles is done at once
(app / "at_once.rs").write_text("""//! std::thread for a page in a browser, as far as Home needs it: the work is done before `spawn` returns

use std::{any::Any, io};

pub(crate) struct JoinHandle<T>(T);

impl<T> JoinHandle<T> {
    pub(crate) fn is_finished(&self) -> bool {
        true
    }

    pub(crate) fn join(self) -> Result<T, Box<dyn Any + Send>> {
        Ok(self.0)
    }
}

pub(crate) struct Builder;

impl Builder {
    pub(crate) fn new() -> Self {
        Self
    }

    pub(crate) fn name(self, _: String) -> Self {
        self
    }

    pub(crate) fn spawn<T>(self, work: impl FnOnce() -> T) -> io::Result<JoinHandle<T>> {
        Ok(JoinHandle(work()))
    }
}
""")
change("lib.rs", ("mod backdrop;\n", "#[cfg(target_os = \"emscripten\")]\nmod at_once;\nmod backdrop;\n"), ("pub use run::run;", "pub use run::{run, Rounds};"))
HERE = """#[cfg(target_os = "emscripten")]
use crate::at_once%s;
#[cfg(not(target_os = "emscripten"))]
use std::thread%s;
"""
change("backdrop.rs", ("use std::thread;\n", HERE % (" as thread", "")))
change("card_look.rs", ("use std::thread::{self, JoinHandle};\n", HERE % ("::{self as thread, JoinHandle}", "::{self, JoinHandle}")))
