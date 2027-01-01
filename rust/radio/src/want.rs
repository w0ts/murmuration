//! What is asked for: the content of `run/radio/want`

/// A receiver: its place in the list that every [`crate::Look`] goes by
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rx(pub usize);

/// As it is written in the file: at most 15 bytes, one line
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Channel {
    name: String,
    mhz: i32,
}

impl Channel {
    const MOST: usize = 15;
    /// The receiver listens on all of its channels
    pub const SCAN: &'static str = "scan";
    /// It listens for its own aircraft only, and ends by itself
    pub const PROBE: &'static str = "probe";

    pub fn new(name: &str, mhz: i32) -> Option<Self> {
        (name.len() <= Self::MOST && !name.contains(['\n', '\0'])).then(|| Self { name: name.into(), mhz })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn mhz(&self) -> i32 {
        self.mhz
    }

    pub fn is_scan(&self) -> bool {
        self.name == Self::SCAN
    }

    pub fn is_probe(&self) -> bool {
        self.name == Self::PROBE
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Target {
    pub rx: Rx,
    pub channel: Channel,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Want {
    /// Another one for each request
    pub seq: u32,
    /// None: DJI
    pub to: Option<Target>,
    /// It was seen running: nobody starts it again for this request
    pub up: bool,
}

/// The file, as a Home that starts finds it
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Disk {
    /// There is none, or it is from before the last power-on
    Nothing,
    /// From this power-on perhaps, but not whole
    Damaged,
    /// Home was writing a "none" over the old one, and did not come to its end
    Half {
        seq: u32,
    },
    Whole(Want),
}
