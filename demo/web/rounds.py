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


change("run.rs",
       ("            sleep(Duration::from_millis(HIDDEN_MS as u64));\n", "            rest();\n"),
       ("impl App {\n    pub(crate) fn begin(&mut self) {", """/// While Home is hidden. A page in a browser calls again by itself, and must not wait
fn rest() {
    if cfg!(not(target_os = "emscripten")) {
        sleep(Duration::from_millis(HIDDEN_MS as u64));
    }
}

/// Home, a round at a time
pub struct Rounds {
    app: App,
    /// As long as we run
    _lock: Option<File>,
}

impl App {
    pub(crate) fn begin(&mut self) {"""),
       ("pub fn run() -> ExitCode {\n", """impl Rounds {
    /// `Err`: how the program ends instead
    fn new(places: Places, start: Start) -> Result<Self, ExitCode> {
        for name in ["data/home", "run/home"] {
            let folder = places.root.join(name);
            if let Err(why) = fs::create_dir_all(&folder) {
                complain(&folder, &why);
            }
        }
        let Some(lock) = only_one(&places, Path::new(SPARE_LOCK), start) else { return Err(ExitCode::SUCCESS) };
        let mut app = App::new(places, Life::begin(), tg::now());
        app.takes(SHOW_MS);
        app.begin();
        let start = app.allowed(start);
        if !app.first_look(start) {
            return Err(ExitCode::FAILURE);
        }
        app.takes(0);
        app.begin_by_itself(start);
        strip::begin(&app.places, app.djis_own.told.clone());
        Ok(Self { app, _lock: lock })
    }

    /// For a page in a browser. `None`: it cannot begin
    pub fn begin() -> Option<Self> {
        Self::new(Places::find(Path::new("home"))?, Start::Usual).ok()
    }

    /// Whether it goes on
    pub fn round(&mut self) -> bool {
        self.app.round();
        strip::round();
        !self.app.quit
    }

    fn end(self) {
        let mut app = self.app;
        app.screen = None;
        app.all_drones.end();
        app.calls.close(&app.places, app.now);
        app.djis_own_end();
        app.life.done();
    }
}

pub fn run() -> ExitCode {
"""),
       ("""    for name in ["data/home", "run/home"] {
        let folder = places.root.join(name);
        if let Err(why) = fs::create_dir_all(&folder) {
            complain(&folder, &why);
        }
    }
    // as long as we run
    let Some(_lock) = only_one(&places, Path::new(SPARE_LOCK), start) else { return ExitCode::SUCCESS };
    let mut app = App::new(places, Life::begin(), tg::now());
    app.takes(SHOW_MS);
    app.begin();
    let start = app.allowed(start);
    if !app.first_look(start) {
        return ExitCode::FAILURE;
    }
    app.takes(0);
    app.begin_by_itself(start);
    strip::begin(&app.places, app.djis_own.told.clone());
    while !app.quit {
        app.round();
    }
    app.screen = None;
    app.all_drones.end();
    app.calls.close(&app.places, app.now);
    app.djis_own_end();
    app.life.done();
    ExitCode::SUCCESS
""", """    let mut rounds = match Rounds::new(places, start) {
        Ok(rounds) => rounds,
        Err(code) => return code,
    };
    while rounds.round() {}
    rounds.end();
    ExitCode::SUCCESS
"""))
change("strip.rs",
       ("/// For as long as Home runs\npub(crate) fn begin(", """#[cfg(target_os = "emscripten")]
thread_local!(static STRIP: std::cell::RefCell<Option<Strip>> = const { std::cell::RefCell::new(None) });

/// A page in a browser has one thread: the strip has its turn after Home's
#[cfg(target_os = "emscripten")]
pub(crate) fn begin(places: &Places, told: Arc<Told>) {
    STRIP.set(Strip::new(places, told));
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
change("lib.rs", ("pub use run::run;", "pub use run::{run, Rounds};"))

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

change("backdrop.rs",
       ("        let (to, from) = channel();\n", """        let (to, from) = channel();
        // a page in a browser has no threads: it is made at once
        if cfg!(target_os = "emscripten") {
            let _ = to.send(make());
            return Some(Self(from));
        }
"""),
       ("        let end = begun + i64::from(wait) * 1000;\n", """        // a page in a browser never waits: it comes back soon enough
        if cfg!(target_os = "emscripten") {
            let key = self.screen.as_mut().and_then(|s| s.key(0));
            if key.is_none() && self.sky.rhythm.due() <= begun + EARLY {
                self.fly();
            }
            return key;
        }
        let end = begun + i64::from(wait) * 1000;
"""),
       ("/// Of what the log is told\n", "/// Microseconds: a browser's pictures come when the display wants them, never exactly when they are due\nconst EARLY: i64 = 4000;\n/// Of what the log is told\n"))
