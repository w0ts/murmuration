//! What the user chose for the plugins: their settings, and which start at power-on.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tg_plugin::Settings;
use tg_sys::spare;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Choices {
    #[serde(default)]
    pub at_power_on: BTreeSet<String>,
    #[serde(default)]
    pub settings: BTreeMap<String, Settings>,
}

pub struct Store {
    path: PathBuf,
    pub now: Choices,
    /// There is no file yet.
    pub new: bool,
    /// There was one, and it could be read.
    pub was_read: bool,
}

impl Store {
    /// A file that cannot be read is kept aside, and the defaults count.
    pub fn open(path: &Path) -> Self {
        let (mut new, mut was_read) = (false, false);
        let now = match fs::read(path) {
            Ok(text) => serde_json::from_slice(&text)
                .inspect(|_| was_read = true)
                .unwrap_or_else(|e| {
                    eprintln!("{}: {e}; starting with the defaults", path.display());
                    if let Err(e) = fs::rename(path, path.with_extension("broken")) {
                        eprintln!("{}: {e}", path.display());
                    }
                    Choices::default()
                }),
            Err(e) => {
                new = e.kind() == io::ErrorKind::NotFound;
                if !new {
                    eprintln!("{}: {e}", path.display());
                }
                Choices::default()
            }
        };
        Store {
            path: path.into(),
            now,
            new,
            was_read,
        }
    }

    /// All or nothing: the old choices stay when the new ones cannot be written.
    pub fn keep(&mut self, new: Choices) -> io::Result<()> {
        let part = self.path.with_extension("new");
        let text = serde_json::to_vec_pretty(&new)?;
        spare::save(&self.path, text.len(), || {
            // 0600: there are passwords in it
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&part)?;
            file.write_all(&text)?;
            file.sync_all()?;
            fs::rename(&part, &self.path)
        })?;
        self.now = new;
        self.new = false;
        Ok(())
    }
}
