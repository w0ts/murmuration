//! Where everything is: on the goggles, or in the simulator's folders (sim/run.sh).

use std::path::{Path, PathBuf};

use crate::Camera;

#[derive(Clone)]
pub struct Places {
    pub root: PathBuf,
    /// The file with this power-on's id
    pub boot: PathBuf,
    /// The recordings
    pub card: PathBuf,
    /// The socket of the core
    pub core: PathBuf,
    pub player: PathBuf,
    /// The simulator draws the picture of a receiver itself
    pub hides: bool,
    /// For a drone's photo
    pub camera: Option<Camera>,
}

#[cfg(target_os = "android")]
impl Places {
    pub fn find(own: &Path) -> Option<Self> {
        let root = Path::new(home_ui::contract::PATH_DATA_ROOT);
        Some(Self {
            root: root.into(),
            boot: "/proc/sys/kernel/random/boot_id".into(),
            card: "/mnt/media_rw/sdcard0/DCIM".into(),
            core: root.join("run/core/core.sock"),
            player: own.with_file_name("home_player"),
            hides: true,
            camera: Some(Camera::Panel("/".into())),
        })
    }
}

#[cfg(not(target_os = "android"))]
impl Places {
    pub fn find(own: &Path) -> Option<Self> {
        let place = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Some(Self {
            root: place("HOME_ROOT")?,
            boot: place("HOME_BOOT")?,
            card: place("HOME_CARD").unwrap_or_default(),
            core: place("HOME_CORE").unwrap_or_default(),
            player: place("HOME_PLAYER").unwrap_or_else(|| own.with_file_name("home_player")),
            hides: place("HOME_HIDES").is_some(),
            camera: place("HOME_PHOTO").map(Camera::File),
        })
    }
}

impl Places {
    pub fn show(&self) -> PathBuf {
        self.root.join("run/home/show")
    }
    /// While it is there, every page is drawn whole, for the case that something old stays on the screen: `touch` it
    pub fn redraw_whole(&self) -> PathBuf {
        self.root.join("run/home/redraw_whole")
    }
    /// While it is there, the log says how long each press takes until it is seen (times.rs): `touch` it
    pub fn times(&self) -> PathBuf {
        self.root.join("run/home/times")
    }
    /// Which of DJI's two tiles it was (djis_own.rs)
    pub fn djis_own(&self) -> PathBuf {
        self.root.join("run/home/dji")
    }
    pub fn fleet(&self) -> PathBuf {
        self.root.join("data/home/aircraft")
    }
    pub fn osd(&self) -> PathBuf {
        self.root.join("data/home/osd")
    }
    pub fn given(&self) -> PathBuf {
        self.root.join("run/radio/given")
    }
    pub fn recorded_by(&self) -> PathBuf {
        self.root.join("data/home/recorded")
    }
    pub fn favourites(&self) -> PathBuf {
        self.root.join("data/home/favourites")
    }

    /// A recording that gets its name now
    pub fn naming(&self) -> PathBuf {
        self.root.join("data/home/naming")
    }
    /// What was heard while a receiver ran, until the recordings have it
    pub fn flight(&self) -> PathBuf {
        self.root.join("data/home/flight")
    }

    /// The keys of the paired radios. For nobody else to read
    pub fn radios(&self) -> PathBuf {
        self.root.join("data/home/radios")
    }
    /// Where a listener brings what it hears of the radios (calls.rs)
    pub fn calls(&self) -> PathBuf {
        self.root.join("run/home/drone.sock")
    }

    pub fn previews(&self) -> PathBuf {
        self.root.join("data/home/previews")
    }
    pub fn photos(&self) -> PathBuf {
        self.root.join("data/home/pictures")
    }
    /// The receivers' logos that are not in the version
    pub fn logos(&self) -> PathBuf {
        self.root.join("data/home/logos")
    }
}
