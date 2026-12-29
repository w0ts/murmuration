//! Where the radio may be. A DJI O3 air unit sends its video on 5725 to 5850 MHz, and is heard by a receiver in the same
//! housing as this radio: apart from [`Band::Both`] no choice reaches into that.

const VIDEO_FROM: i32 = 5725;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Two4,
    /// Channels 36 to 48
    Low5,
    /// Every channel below the video
    Five,
    Both,
}

/// For a command, in the order of [`NAMES`].
pub const SHORT: [&str; 4] = ["24", "5low", "5", "both"];
/// As the setting has them; the first is the default.
pub const NAMES: [&str; 4] = [
    "2.4 GHz",
    "5 GHz, channels 36 to 48",
    "5 GHz",
    "2.4 and 5 GHz",
];
const ALL: [Band; 4] = [Band::Two4, Band::Low5, Band::Five, Band::Both];

impl Band {
    pub fn named(name: &str) -> Self {
        NAMES
            .iter()
            .position(|n| *n == name)
            .map_or(Band::Two4, |i| ALL[i])
    }

    pub fn short(name: &str) -> Option<Self> {
        SHORT.iter().position(|n| *n == name).map(|i| ALL[i])
    }

    pub fn name(self) -> &'static str {
        NAMES[ALL.iter().position(|b| *b == self).unwrap_or(0)]
    }

    pub fn reaches_5(self) -> bool {
        self != Band::Two4
    }

    /// The frequencies it allows, in MHz. None: it allows every one.
    pub fn frequencies(self) -> Vec<i32> {
        let channels: Vec<i32> = match self {
            Band::Both => vec![],
            Band::Two4 => (1..=13).collect(),
            Band::Low5 => (36..=48).step_by(4).collect(),
            Band::Five => (36..=64).step_by(4).chain((100..=140).step_by(4)).collect(),
        };
        channels.into_iter().map(frequency).collect()
    }

    /// The same for a network that wpa_supplicant knows already: there an empty list would allow none.
    pub fn listed(self) -> Vec<i32> {
        match self {
            Band::Both => {
                let above = [144]
                    .into_iter()
                    .chain((149..=165).step_by(4))
                    .map(frequency);
                let below = [Band::Two4, Band::Five].map(Band::frequencies);
                below.into_iter().flatten().chain(above).collect()
            }
            other => other.frequencies(),
        }
    }

    /// Also what a wide channel takes besides: 80 MHz on channel 140 reach into the video.
    pub fn allows(self, on: Span) -> bool {
        self == Band::Both || (self.frequencies().contains(&on.main) && on.to <= VIDEO_FROM)
    }
}

/// In MHz
pub const FROM_5: i32 = 4900;

/// What a connection takes, in MHz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub main: i32,
    pub from: i32,
    pub to: i32,
}

impl Span {
    /// The usual 20 MHz
    pub fn around(main: i32) -> Self {
        Span {
            main,
            from: main - 10,
            to: main + 10,
        }
    }

    /// From what wpa_supplicant says of the signal. When it leaves something out, the most is assumed: without a centre
    /// a wide channel may lie on either side, and a centre beside the main channel says that it is wide.
    pub fn read(signal: &str) -> Option<Self> {
        let number = |key| number(signal, key);
        let main = number("FREQUENCY").filter(|f| *f > 0)?;
        let centre = |key| number(key).filter(|c| *c > 0);
        let (first, second) = (centre("CENTER_FRQ1"), centre("CENTER_FRQ2"));
        let width = match number("WIDTH") {
            // a second part means two of 80 MHz
            width if second.is_some() => Some(width.unwrap_or(0).max(80)),
            width => width,
        };
        let around = |centre: i32, half: i32| Span {
            main,
            from: centre - half,
            to: centre + half,
        };
        let span = match (width, first) {
            (Some(..=20), _) | (None, None) => Span::around(main),
            (Some(width), None) => around(main, width - 10),
            (Some(width), Some(centre)) => around(centre, width / 2),
            (None, Some(centre)) if centre == main => Span::around(main),
            (None, Some(centre)) => around(centre, ((main - centre).abs() + 10).max(40)),
        };
        let half = width.unwrap_or(0) / 2;
        Some(second.map_or(span, |c| Span {
            main,
            from: span.from.min(c - half),
            to: span.to.max(c + half),
        }))
    }
}

impl std::fmt::Display for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "channel {} ({} MHz)", channel(self.main), self.main)
    }
}

pub fn frequency(channel: i32) -> i32 {
    match channel {
        14 => 2484,
        ..14 => 2407 + 5 * channel,
        _ => 5000 + 5 * channel,
    }
}

/// 0: it has none.
pub fn channel(mhz: i32) -> i32 {
    match mhz {
        2484 => 14,
        2412..=2472 => (mhz - 2407) / 5,
        4900..=5900 => (mhz - 5000) / 5,
        5955.. => (mhz - 5950) / 5,
        _ => 0,
    }
}

pub use tg_sys::wifi::value;

/// Of a `key=value` line, without the unit that may follow it.
pub fn number(text: &str, key: &str) -> Option<i32> {
    let value = value(text, key)?;
    let end = value
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(value.len());
    value[..end].parse().ok()
}

/// The channels a network was seen on, when this band allows none of them. `results`: a line for each access point, with
/// its frequency second and its name fifth.
pub fn seen_outside(results: &str, name: &str, band: Band) -> Option<Vec<i32>> {
    let mut seen = vec![];
    for line in results.lines() {
        let parts: Vec<&str> = line.splitn(5, '\t').collect();
        let [_, mhz, _, _, found] = parts[..] else {
            continue;
        };
        let Some(mhz) = mhz.parse().ok().filter(|f| *f > 0 && found == name) else {
            continue;
        };
        if band == Band::Both || band.frequencies().contains(&mhz) {
            return None;
        }
        seen.push(channel(mhz));
    }
    seen.sort_unstable();
    seen.dedup();
    (!seen.is_empty()).then_some(seen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_channels_of_each_band() {
        assert_eq!(Band::Low5.frequencies(), [5180, 5200, 5220, 5240]);
        assert_eq!(Band::Two4.frequencies().last(), Some(&2472));
        assert!(Band::Five.frequencies().iter().all(|f| f + 10 < VIDEO_FROM));
        assert_eq!(
            (
                channel(5180),
                channel(2437),
                channel(2484),
                channel(5955),
                channel(1)
            ),
            (36, 6, 14, 1, 0)
        );
        let both = Band::Both.listed();
        assert!(both.contains(&2412) && both.contains(&5180) && both.contains(&5745));
        assert_eq!(Band::Low5.listed(), Band::Low5.frequencies());
        for name in NAMES {
            assert_eq!(Band::named(name).name(), name);
        }
    }

    fn span(signal: &str) -> (i32, i32) {
        let span = Span::read(signal).unwrap();
        (span.from, span.to)
    }

    #[test]
    fn how_much_a_connection_takes() {
        assert_eq!(span("RSSI=-50\nFREQUENCY=5180"), (5170, 5190));
        assert_eq!(span("FREQUENCY=5180\nWIDTH=20 MHz"), (5170, 5190));
        assert_eq!(
            span("FREQUENCY=5180\nWIDTH=80 MHz\nCENTER_FRQ1=5210"),
            (5170, 5250)
        );
        assert_eq!(
            span("FREQUENCY=5180\nWIDTH=80"),
            (5110, 5250),
            "on either side"
        );
        assert_eq!(
            span("FREQUENCY=5700\nCENTER_FRQ1=5690"),
            (5650, 5730),
            "a centre beside it"
        );
        assert_eq!(span("FREQUENCY=5180\nCENTER_FRQ1=5250"), (5170, 5330));
        assert_eq!(span("FREQUENCY=5180\nCENTER_FRQ1=5180"), (5170, 5190));
        assert_eq!(
            span("FREQUENCY=5180\nCENTER_FRQ1=5210\nCENTER_FRQ2=5775"),
            (5170, 5815)
        );
        assert_eq!(span("FREQUENCY=5180\nCENTER_FRQ2=5775"), (5110, 5815));
        assert_eq!(Span::read("FAIL"), None);
        assert_eq!(Span::read("FREQUENCY=0"), None);
    }

    #[test]
    fn a_wide_channel_must_stay_out_of_the_video() {
        let on = |text| Span::read(text).unwrap();
        let wide = on("FREQUENCY=5700\nWIDTH=80\nCENTER_FRQ1=5690");
        assert!(!Band::Five.allows(wide) && Band::Both.allows(wide));
        assert!(Band::Five.allows(Span::around(5700)));
        assert!(!Band::Low5.allows(Span::around(5700)) && !Band::Two4.allows(Span::around(5180)));
        assert!(!Band::Five.allows(on("FREQUENCY=5180\nCENTER_FRQ1=5210\nCENTER_FRQ2=5775")));
    }

    #[test]
    fn a_network_only_outside_the_band() {
        let results = "bssid / frequency / signal level / flags / ssid\n\
            aa:bb\t5745\t-40\t[WPA2]\tHome\ncc:dd\t5180\t-40\t[WPA2]\tHome\nee:ff\t2412\t-40\t[WPA2]\tOther\n";
        assert_eq!(
            seen_outside(results, "Home", Band::Two4),
            Some(vec![36, 149])
        );
        assert_eq!(
            seen_outside(results, "Home", Band::Low5),
            None,
            "seen inside"
        );
        assert_eq!(
            seen_outside(results, "None", Band::Two4),
            None,
            "seen nowhere"
        );
        assert_eq!(seen_outside(results, "Home", Band::Both), None);
    }

    #[test]
    fn a_name_that_reads_like_a_value() {
        assert_eq!(
            value("ssid[0]=state=ENABLED\nstate=DISABLED\n", "state"),
            Some("DISABLED")
        );
        assert_eq!(value("a_state=1", "state"), None);
    }
}
