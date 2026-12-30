//! One round over the band: which transmitters with a receiver in Home were heard, and where. Noise, Wi-Fi, DJI and whatever has
//! no name are not in the answer.
use crate::listen::{listen, Kind};
use crate::num::C;
use crate::profile::Profile;

/// Million samples a second, as the radio gives them
pub const RATE: f64 = 22.4;
/// Both halves of a take have to say the same, at the same place
const SAME_MHZ: f64 = 3.0;
/// The same transmitter in two takes. Two of a kind closer than this are told as one
const ONE_MHZ: f64 = 12.0;
/// An fpvOS drone that waits for its goggles sends 5 MHz wide. A wider one has a link to somebody
const WAITS: f64 = 4.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Which {
    Analog,
    Hdzero,
    /// The chip that fpvOS runs on. Other makers' air units have it, too
    Fpvos,
}

impl Which {
    /// As the receivers are called in run/radio/want
    pub fn id(self) -> &'static str {
        match self {
            Self::Analog => "analog",
            Self::Hdzero => "open_ofdm",
            Self::Fpvos => "fpvos",
        }
    }

    /// Of a digital signal, MHz: its carriers fill it evenly. Analog video has no edges, and its middle is seen in one take
    fn widths(self) -> Option<&'static [f64]> {
        match self {
            Self::Analog => None,
            Self::Hdzero => Some(&[23.4, 14.7]),
            Self::Fpvos => Some(&[WAITS, 18.9, 37.8]),
        }
    }

    fn of(kind: Kind) -> Option<Self> {
        match kind {
            Kind::Pal | Kind::Ntsc => Some(Self::Analog),
            Kind::Hdzero | Kind::HdzeroNarrow => Some(Self::Hdzero),
            Kind::Fpvos => Some(Self::Fpvos),
            Kind::FpvosPairing | Kind::Dji | Kind::WifiVideo | Kind::WifiOther | Kind::Unknown => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Found {
    pub which: Which,
    pub mhz: f64,
    /// Over the noise
    pub db: f32,
    /// How far from the middle of the take it was: the nearer, the better its place is known
    aside: f64,
}

fn named(x: &[C]) -> Vec<Found> {
    let of = |h: crate::listen::Heard| Some(Found { which: Which::of(h.kind)?, mhz: h.offset, db: h.over_db, aside: h.offset.abs() });
    listen(x, RATE, None).into_iter().filter_map(of).collect()
}

/// One antenna's part of a take. In its first half and in its second
fn twice(x: &[C], mhz: f64) -> Vec<Found> {
    let (first, second) = x.split_at(x.len() / 2);
    let first = named(first);
    if first.is_empty() {
        return first;
    }
    let second = named(second);
    let again = |f: Found| {
        let s = second.iter().find(|s| s.which == f.which && (s.mhz - f.mhz).abs() < SAME_MHZ)?;
        let offset = (f.mhz + s.mhz) / 2.0;
        Some(Found { mhz: mhz + offset, db: f.db.min(s.db), aside: offset.abs(), ..f })
    };
    first.into_iter().filter_map(again).collect()
}

/// What a round has heard so far
#[derive(Default)]
pub struct Round {
    found: Vec<Found>,
    profile: Profile,
}

impl Round {
    /// MHz, the edges of what is listened to
    pub fn new(from: f64, to: f64) -> Self {
        Self { found: Vec::new(), profile: Profile::new(from, to) }
    }

    /// One antenna's part of a take: `mhz` its middle, `gain` in dB
    pub fn hears(&mut self, x: &[C], mhz: f64, gain: f32) {
        self.profile.add(x, mhz, gain);
        self.found.extend(twice(x, mhz));
    }

    fn placed(&self, f: Found) -> Option<Found> {
        let Some(widths) = f.which.widths() else { return Some(f) };
        // too near the edge of the band to be told
        let Some((mhz, width)) = self.profile.middle(f.mhz, widths) else { return Some(f) };
        (f.which != Which::Fpvos || width == WAITS).then_some(Found { mhz, ..f })
    }

    /// Each transmitter once, by frequency
    pub fn all(&self) -> Vec<Found> {
        let mut best_first: Vec<Found> = self.found.clone();
        best_first.sort_by(|a, b| a.aside.total_cmp(&b.aside));
        let mut out: Vec<Found> = Vec::new();
        for f in best_first.into_iter().filter_map(|f| self.placed(f)) {
            if !out.iter().any(|o| o.which == f.which && (o.mhz - f.mhz).abs() < ONE_MHZ) {
                out.push(f);
            }
        }
        out.sort_by(|a, b| a.mhz.total_cmp(&b.mhz));
        out
    }
}
