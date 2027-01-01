//! What fpvOS says (run/fpvos/readings, `status`), and what Home's files say of it (run/radio/signs, `status`).

use std::fmt::Write;

use crate::notes::field;
use crate::scan::number;

/// As the session says it (service/fpvos_session_heat.h)
pub(super) const TOO_HOT: &str = "Goggles: high temperature";
/// ms: the next one is there after one second
const OLD_MS: i64 = 2500;
/// No new picture for so long: it is lost
const LOST_MS: i64 = 500;
/// dBm: from here on so many bars, as the authors' own signs have them (service/fpvos_hud.c)
const BARS: [(i32, i32); 4] = [(-55, 4), (-65, 3), (-75, 2), (-85, 1)];
/// Of a hundred, as DJI's signs have the quality, and the loss of a thousand that it was made of (fpvos_rate_quality)
const LOSS: [(i32, i32); 5] = [(100, 0), (80, 10), (55, 50), (20, 200), (1, 1000)];
/// Its antennas 2 and 3 are the first two of the strip, as A2 and A3 of the other receivers
const STRIP: [usize; 4] = [2, 3, 0, 1];

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Readings {
    linked: bool,
    /// It answers an air unit in pairing mode; also said while linked with the one that it took
    pairing: bool,
    pub channel: Option<i32>,
    ants: i32,
    levels: [Option<i32>; 4],
    quality: Option<i32>,
    kbps: Option<i32>,
    latency: Option<i32>,
    /// "720p60"
    picture: Option<String>,
    /// When the last one came
    last: Option<i64>,
    /// By the flight controller's own word, no older than three seconds. fpvOS' line "armed" may be concluded: it is not read
    pub armed: Option<bool>,
    heat: Option<i32>,
    warn: Option<String>,
    /// The authors' HUD is on the picture
    pub hud: bool,
    at: i64,
}

fn picture(text: &str) -> Option<String> {
    let (size, rate) = text.split_once('@')?;
    Some(format!("{}p{rate}", size.split_once('x')?.1))
}

impl Readings {
    /// `None`: it is not whole
    pub fn parse(text: &str) -> Option<Self> {
        let whole = text.strip_suffix('\n')?;
        let long = |key: &str| number(field(whole, key)?).map(|(n, _)| n);
        let int = |key: &str| long(key).and_then(|n| i32::try_from(n).ok());
        let mut each = field(whole, "levels").unwrap_or_default().split(',');
        Some(Self {
            linked: int("linked")? == 1,
            pairing: int("pairing") == Some(1),
            channel: int("channel"),
            ants: int("ants").unwrap_or(0),
            levels: std::array::from_fn(|_| each.next().and_then(|l| l.parse().ok())),
            quality: int("quality"),
            kbps: int("kbps"),
            latency: int("latency"),
            picture: field(whole, "picture").and_then(picture),
            last: long("last"),
            armed: int("fc_armed").map(|n| n == 1),
            heat: int("air_temp"),
            warn: field(whole, "warn").map(str::to_owned),
            hud: int("hud") == Some(1),
            at: long("at")?,
        })
    }

    pub fn is_fresh(&self, now: i64) -> bool {
        (0..OLD_MS).contains(&(now - self.at))
    }

    pub fn last(&self) -> Option<i64> {
        self.last.filter(|_| self.linked)
    }

    /// By its own time: it says at once when that changes
    pub fn comes(&self) -> bool {
        self.last().is_some_and(|last| self.at - last < LOST_MS)
    }

    /// 0 to 4, as its own line on the console has them
    fn signal(&self) -> Option<i32> {
        self.quality.filter(|_| self.linked).map(|q| ((q + 24) / 25).clamp(0, 4))
    }

    fn loss(&self) -> Option<i32> {
        let q = self.quality.filter(|_| self.linked)?;
        let pair = LOSS.windows(2).find(|p| q >= p[1].0)?;
        let ((q0, l0), (q1, l1)) = (pair[0], pair[1]);
        Some(l0 + (l1 - l0) * (q0 - q) / (q0 - q1))
    }
}

/// "88 C": it writes for DJI's letters, which have no degree
fn degrees(text: &str) -> String {
    let is = |(at, _): &(usize, &str)| text[..*at].ends_with(|c: char| c.is_ascii_digit()) && !text[at + 2..].starts_with(char::is_alphanumeric);
    text.match_indices(" C").find(is).map_or_else(|| text.into(), |(at, _)| format!("{} °{}", &text[..at], &text[at + 1..]))
}

fn bars(dbm: i32) -> i32 {
    BARS.iter().find(|(from, _)| dbm >= *from).map_or(0, |(_, bars)| *bars)
}

/// What is wanted of it: a session that has not said anything yet is there, too
pub(super) struct On<'a> {
    pub channel: &'a str,
    pub mhz: i32,
    /// `None`: no receiver of the session runs at the moment, or it hangs
    pub said: Option<&'a Readings>,
    /// The last picture of this session
    pub last: Option<i64>,
    pub away: bool,
    /// The session starts no receiver until the goggles are cool
    pub is_hot: bool,
}

fn put(out: &mut String, key: &str, value: impl std::fmt::Display) {
    // to a text it cannot fail
    let _ = writeln!(out, "{key}={value}");
}

fn put_some(out: &mut String, key: &str, value: Option<impl std::fmt::Display>) {
    if let Some(value) = value {
        put(out, key, value);
    }
}

impl On<'_> {
    pub fn comes(&self) -> bool {
        self.said.is_some_and(Readings::comes)
    }

    /// run/radio/signs (osd_signs.rs), without `at`
    pub fn signs(&self) -> String {
        let mut out = String::new();
        put(&mut out, "source", super::ME);
        put(&mut out, "channel", self.channel);
        if let Some(r) = self.said {
            let used = STRIP.iter().enumerate().filter(|(_, lane)| r.ants >> **lane & 1 != 0).map(|(i, _)| 1 << i).sum::<i32>();
            put(&mut out, "ants", used);
            if r.linked && r.levels.iter().any(Option::is_some) {
                let each = STRIP.map(|lane| r.levels[lane].map_or(0, bars).to_string());
                put(&mut out, "bars", each.join(","));
                put_some(&mut out, "db", r.levels.iter().flatten().max());
            } else {
                put_some(&mut out, "link", r.signal());
            }
            put_some(&mut out, "picture", r.picture.as_ref());
            put_some(&mut out, "kbps", r.kbps);
            put_some(&mut out, "latency", r.latency);
            put_some(&mut out, "heat", r.heat);
            put_some(&mut out, "loss", r.loss());
        }
        put_some(&mut out, "lost", self.last.filter(|_| !self.comes()));
        if self.away {
            put(&mut out, "away", 1);
        }
        if self.is_hot {
            put(&mut out, "warn", "Radio paused: high temperature");
        }
        if let Some(r) = self.said {
            put_some(&mut out, "warn", r.warn.as_deref().map(degrees));
            // armed, say: it goes to the chosen one only on the ground
            let other = r.channel.filter(|n| r.linked && super::number_of(self.channel) != u32::try_from(*n).ok());
            let button = (r.pairing && !r.linked).then(|| "Press pairing button".to_owned());
            put_some(&mut out, "note", button.or_else(|| other.map(|n| format!("On CH {n}"))));
        }
        out
    }

    /// run/radio/status (link.rs), without `at`
    pub fn status(&self) -> String {
        let mut out = String::new();
        put(&mut out, "source", super::ME);
        put(&mut out, "channel", self.channel);
        put(&mut out, "mhz", self.mhz);
        // while it says nothing (it hangs, or its receiver starts again) nobody knows: "no picture" would stop it without a question
        put_some(&mut out, "video", self.said.map(|r| i32::from(r.comes())));
        put_some(&mut out, "signal", self.said.and_then(Readings::signal));
        put_some(&mut out, "armed", self.said.and_then(|r| r.armed).map(i32::from));
        out
    }
}

/// run/fpvos/letters as run/radio/osd: the same cells, only the line before them is another one
pub(super) fn letters(bytes: &[u8]) -> Option<Vec<u8>> {
    let end = bytes.iter().position(|b| *b == b'\n')?;
    let (head, cells) = (std::str::from_utf8(&bytes[..end]).ok()?, &bytes[end + 1..]);
    let of = |key: &str| head.split(' ').find_map(|w| w.strip_prefix(key)?.strip_prefix('=')).and_then(number).map(|(n, _)| n);
    let (at, cols, rows) = (of("at")?, of("cols")?, of("rows")?);
    if usize::try_from(cols.checked_mul(rows)?.checked_mul(2)?) != Ok(cells.len()) {
        return None;
    }
    let head = format!("source={} at={at} cols={cols} rows={rows} fc=\n", super::ME);
    Some([head.as_bytes(), cells].concat())
}

/// Why the session did not start, or gave up, by its own line for the console
pub(super) fn trouble(status: &str) -> Option<&str> {
    let red = field(status, "tone") == Some("red");
    red.then(|| field(status, "detail").filter(|d| !d.is_empty()).or_else(|| field(status, "value"))).flatten()
}

/// Whether it waits for the goggles to cool down, by the same line
pub(super) fn is_hot(status: &str) -> bool {
    field(status, "value") == Some(TOO_HOT)
}

/// Its answer to a look, as Home has them (seen.rs). `None`: not whole, or of another one
pub(super) fn seen(text: &str, boot: &str, seq: u32) -> Option<String> {
    let mut lines = text.strip_suffix('\n')?.lines();
    if boot.is_empty() || lines.next()? != format!("boot={boot} seq={seq}") {
        return None;
    }
    let mut out = format!("boot={boot} seq={seq} source={}\n", super::ME);
    for line in lines {
        if let Some(about) = line.strip_prefix("seen ") {
            let of = |key: &str| about.split(' ').find_map(|w| w.strip_prefix(key)?.strip_prefix('='));
            let (id, channel, mhz, age, state) = (of("id")?, of("channel")?, of("mhz")?, of("age_ms")?, of("state")?);
            let _ = writeln!(out, "seen id={id} channel=CH {channel} mhz={mhz} dbm=- age_ms={age} state={state} name=");
        } else if line.starts_with("end=") {
            out.push_str(line);
            out.push('\n');
            return Some(out);
        }
    }
    None
}
