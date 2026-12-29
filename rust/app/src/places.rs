//! Where everything is: on the goggles, or in the simulator's folders (sim/run.sh).

use std::path::{Path, PathBuf};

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
    /// Where the photo of a camera is. None: there is no camera to take one with
    pub photo: Option<PathBuf>,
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
            // not before the goggles have shown how their camera view behaves (aircraft-pictures/README.md)
            photo: None,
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
            photo: place("HOME_PHOTO"),
        })
    }
}

impl Places {
    pub fn show(&self) -> PathBuf {
        self.root.join("run/home/show")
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
}
