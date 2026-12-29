//! The goggles' name in a file of its own, for tinkerglass's start program: a computer at the USB cable shows it (`tgd/usb.c`). That
//! program runs before us, so a new name counts from the next power-on. The choices themselves are not for it: there are passwords in them.

use std::fs;
use std::io;
use std::path::PathBuf;

use tg_plugin::name;
use tg_sys::spare;

use crate::Supervisor;

const FILE: &str = "goggles_name";
/// The one plugin that asks for it.
const OF: (&str, &str) = ("network", "name");

pub struct GogglesName {
    file: PathBuf,
    /// As it was chosen. `None`: nothing was looked at yet.
    seen: Option<String>,
}

impl GogglesName {
    /// `folder`: of the core's own files.
    pub fn new(folder: &std::path::Path) -> Self {
        GogglesName {
            file: folder.join(FILE),
            seen: None,
        }
    }

    /// Only a change is written. One that cannot be is tried again with the next change or the next start: only a text depends on it.
    pub fn step(&mut self, core: &Supervisor) {
        let chosen = core.chosen(OF.0, OF.1).unwrap_or_default();
        if self.seen.as_deref() == Some(chosen) {
            return;
        }
        self.seen = Some(chosen.into());
        if let Err(e) = self.keep(&name::clean(chosen)) {
            eprintln!("the name for the USB cable is not kept: {e}");
        }
    }

    fn keep(&self, name: &str) -> io::Result<()> {
        let text = format!("{name}\n");
        if fs::read_to_string(&self.file).is_ok_and(|old| old == text) {
            return Ok(());
        }
        let part = self.file.with_extension("new");
        spare::save(&self.file, text.len(), || {
            fs::write(&part, &text)?;
            fs::File::open(&part)?.sync_all()?;
            fs::rename(&part, &self.file)
        })
    }
}
