//! What goes between the core and a plugin. Plugins do not need this. One JSON message per line.

use std::io::{self, BufRead, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use serde::{de::DeserializeOwned, Deserialize, Serialize};

use crate::{Network, Page, Settings, Status};

/// A plugin that says nothing for this long hangs.
pub const HANG: Duration = Duration::from_secs(10);
/// How often the core hears from a plugin that is well.
pub const ALIVE: Duration = Duration::from_secs(2);
/// The longest message; a longer one ends the plugin.
pub const LONGEST: u64 = 64 * 1024;
/// In the environment of a plugin and of every program it starts: whose they are.
pub const MARK: &str = "TG_PLUGIN";
/// In the environment of a program that may run the plugin's file, see [`crate::own_file`]: the plugin's id.
pub const CALLED: &str = "TG_CALLED";

/// In the environment of a program that only runs [`crate::Plugin::clear`]: the plugin's folder.
pub const CLEAR: &str = "TG_CLEAR";

/// In the environment of a plugin: how early it ends when memory runs out, up to 1000 = first. What it starts begins with it.
pub const SCORE: &str = "TG_OOM_SCORE";

/// In the environment of a plugin: the file for its errors once the core is gone. Until then they go through the core.
pub const LOG: &str = "TG_LOG";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum ToPlugin {
    Start {
        settings: Settings,
        network: Option<Network>,
        folder: PathBuf,
    },
    Setting {
        key: String,
        value: String,
    },
    Network(Option<Network>),
    Pressed(String),
    Stop,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub enum ToCore {
    Started,
    /// It could not start, or cannot go on.
    Failed(String),
    /// It ends, and could not give back what it had.
    NotGivenBack(String),
    Alive,
    Status(Status),
    Page(Page),
    Network(Option<Network>),
    /// It changes its own settings, all of these or none.
    Settings(Settings),
    Log(String),
    /// Off and on again, before the network. `pressed`: the user wants it now.
    Again {
        pressed: bool,
    },
    Close,
    /// It needs no process until somebody presses. `pressed`: of how many presses it has heard.
    Rest {
        pressed: u32,
    },
}

pub fn write<T: Serialize>(to: &mut UnixStream, message: &T) -> io::Result<()> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    to.write_all(&line)
}

/// `None`: the other side is gone.
pub fn read<T: DeserializeOwned>(from: &mut impl BufRead) -> io::Result<Option<T>> {
    let mut line = Vec::new();
    from.take(LONGEST).read_until(b'\n', &mut line)?;
    match line.last() {
        None => Ok(None),
        Some(b'\n') => Ok(Some(serde_json::from_slice(&line)?)),
        Some(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "a message is too long or cut off",
        )),
    }
}

/// The plugin's side. A core that is gone is noticed when reading, so a failed send only notes it.
pub(crate) struct Out {
    pub stream: UnixStream,
    pub gone: bool,
}

impl Out {
    pub fn send(&mut self, message: &ToCore) {
        self.gone |= write(&mut self.stream, message).is_err();
    }
}
