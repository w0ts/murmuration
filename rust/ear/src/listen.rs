//! One look at one part of the band: which transmitters are there?
use crate::analog::{self, Norm};
use crate::fold::{fold, powers, Build};
use crate::num::{band, C};
use crate::rhythm::{packets, Packets};
use crate::spectrum::{bursts, spectra, stretches, Stretch};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Pal,
    Ntsc,
    /// HDZero, 23 MHz and 15 MHz
    Hdzero,
    HdzeroNarrow,
    /// An Artosyn AR8030 link: fpvOS, and whatever else is built on that chip
    Fpvos,
    FpvosPairing,
    /// 15 kHz between the carriers, as LTE; public work on OcuSync found the same. LTE itself looks alike
    Dji,
    /// Wi-Fi packets that nobody confirms, one after the other: OpenIPC and the like
    WifiVideo,
    WifiOther,
    /// Something is there, but none of the above
    Unknown,
}

#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub kind: Kind,
    /// Its middle, MHz from the radio's, and what is seen of its width
    pub offset: f64,
    pub width: f64,
    pub over_db: f32,
    pub score: f32,
    pub share: f32,
}

/// What the radio gives with nothing on the air, measured once: per bin of the spectrum, and per sample
#[derive(Clone, Copy, Debug)]
pub struct Quiet {
    pub bin: f32,
    pub sample: f32,
}

pub const BUILDS: [(Kind, Build); 7] = [
    (Kind::Hdzero, Build { lag: 1024.0 / 27.0, copy: 32.0 / 27.0, together: 0, steady: true }),
    (Kind::HdzeroNarrow, Build { lag: 1024.0 / 17.0, copy: 32.0 / 17.0, together: 0, steady: true }),
    (Kind::Fpvos, Build { lag: 512.0 / 5.6, copy: 32.0 / 5.6, together: 13, steady: true }),
    (Kind::Fpvos, Build { lag: 2048.0 / 44.8, copy: 128.0 / 44.8, together: 13, steady: false }),
    (Kind::FpvosPairing, Build { lag: 512.0 / 2.8, copy: 32.0 / 2.8, together: 13, steady: true }),
    // 7 symbols are half a millisecond; the first one's copy is a little longer than the others'
    (Kind::Dji, Build { lag: 1000.0 / 15.0, copy: 500.0 / 7.0 - 1000.0 / 15.0, together: 7, steady: true }),
    (Kind::WifiOther, Build { lag: 3.2, copy: 0.8, together: 32, steady: false }),
];

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub kind: Kind,
    pub build: usize,
    pub score: f32,
    pub share: f32,
}
pub const ANALOG: usize = 100;

/// All measures for one stretch of the band
pub fn measure(y: &[C], rate_mhz: f64) -> Vec<Hit> {
    let power = powers(y);
    let digital = BUILDS.iter().enumerate().map(|(i, (kind, b))| {
        let p = fold(y, &power, rate_mhz, b);
        Hit { kind: *kind, build: i, score: p.score, share: p.share }
    });
    let video = analog::sync(y, rate_mhz).map(|s| Hit {
        kind: if s.norm == Norm::Pal { Kind::Pal } else { Kind::Ntsc },
        build: ANALOG,
        score: s.score,
        share: s.share,
    });
    digital.chain(video).collect()
}

/// The part of the samples that holds the stretch, at a rate that fits it
pub fn cut_out(x: &[C], rate_mhz: f64, s: &Stretch) -> (Vec<C>, f64) {
    let wide = s.width() + 1.2;
    if wide > 0.8 * rate_mhz {
        return (x.to_vec(), rate_mhz);
    }
    let step = [4usize, 2].into_iter().find(|k| rate_mhz / *k as f64 >= 1.3 * wide).unwrap_or(1);
    (band(x, s.middle() / rate_mhz, (wide / 2.0 / rate_mhz) as f32, step), rate_mhz / step as f64)
}

/// Found with noise and with every signal against every other's measure; see README.md
const SURE: f32 = 18.0;
const SURE_JUMPS: f32 = 30.0;
const SURE_WIFI: f32 = 40.0;
const SURE_ANALOG: f32 = 25.0;
const MOST: usize = 6;
/// Wi-Fi is 16.6 MHz wide or more; less than this can only be a part of it at the edge of what the radio takes in
const WIFI_MHZ: f64 = 12.0;

fn sure(h: &Hit) -> bool {
    h.score
        > match h.kind {
            Kind::WifiOther => SURE_WIFI,
            Kind::Pal | Kind::Ntsc => SURE_ANALOG,
            _ if BUILDS.get(h.build).is_some_and(|b| b.1.steady) => SURE,
            _ => SURE_JUMPS,
        }
}

/// Is `b` only the shadow of `a`? 5 MHz fpvOS begins a burst with a pattern that repeats at the 40 MHz link's symbol length; PAL's
/// line is 16 Wi-Fi symbols long
fn shadow(a: &Hit, b: &Hit) -> bool {
    let analog = |h: &Hit| h.build == ANALOG;
    let fpvos = |h: &Hit| matches!(h.kind, Kind::Fpvos | Kind::FpvosPairing);
    let packets = b.kind == Kind::WifiOther;
    a.kind == b.kind || (fpvos(a) && fpvos(b)) || (analog(a) && (packets || analog(b))) || b.share < if packets { 0.5 } else { 0.25 } * a.share
}

pub fn listen(x: &[C], rate_mhz: f64, quiet: Option<Quiet>) -> Vec<Heard> {
    let s = spectra(x);
    let mut found = stretches(&s.whole, rate_mhz, quiet.map(|q| q.bin));
    for s in bursts(&s, rate_mhz, quiet.map(|q| q.bin)) {
        if !found.iter().any(|f| f.from <= s.middle() && s.middle() <= f.to && f.width() < 2.0 * s.width()) {
            found.push(s);
        }
    }
    found.sort_by(|a, b| b.over_db.total_cmp(&a.over_db));
    found.truncate(MOST);
    let mut out: Vec<Heard> = found.iter().flat_map(|s| in_stretch(x, rate_mhz, s, quiet)).collect();
    // too weak or too wide to stand out of the floor
    let all = Stretch { from: -rate_mhz / 2.0, to: rate_mhz / 2.0, over_db: 0.0 };
    for h in named(&measure(x, rate_mhz)) {
        if h.build != ANALOG && !out.iter().any(|o| o.kind == h.kind || (h.kind == Kind::WifiOther && o.kind != Kind::Unknown)) {
            out.push(heard(&h, &all, x, rate_mhz, quiet));
        }
    }
    tidy(&out)
}

/// The same signal is looked at in several cuts: each kind once per place, at its best; and no echo of one kind in another
fn tidy(all: &[Heard]) -> Vec<Heard> {
    let mut sorted = all.to_vec();
    sorted.sort_by(|a, b| b.score.total_cmp(&a.score));
    let mut out: Vec<Heard> = Vec::new();
    for h in sorted {
        if !out.iter().any(|a| hides(a, &h)) {
            out.push(h);
        }
    }
    out
}

/// `a`, the surer one, lies over `h` and explains it. Packets that begin alike can be one fpvOS symbol apart by chance, and a
/// piece of analog video can look like Wi-Fi
fn hides(a: &Heard, h: &Heard) -> bool {
    let wifi = |k: Kind| matches!(k, Kind::WifiOther | Kind::WifiVideo);
    let video = matches!(a.kind, Kind::Pal | Kind::Ntsc);
    (h.offset - a.offset).abs() < a.width.max(h.width) / 2.0
        && (h.kind == a.kind || h.kind == Kind::Unknown || (wifi(a.kind) && (wifi(h.kind) || h.score * 5.0 < a.score)) || (video && wifi(h.kind)))
}

fn named(hits: &[Hit]) -> Vec<Hit> {
    let mut sorted: Vec<Hit> = hits.iter().copied().filter(sure).collect();
    sorted.sort_by(|a, b| b.share.total_cmp(&a.share));
    let mut out: Vec<Hit> = Vec::new();
    for h in sorted {
        if !out.iter().any(|a| shadow(a, &h)) {
            out.push(h);
        }
    }
    out
}

fn in_stretch(x: &[C], rate_mhz: f64, s: &Stretch, quiet: Option<Quiet>) -> Vec<Heard> {
    let (y, rate) = cut_out(x, rate_mhz, s);
    let cut_off = s.from < 1.0 - rate_mhz / 2.0 || s.to > rate_mhz / 2.0 - 1.0;
    let fits = |h: &Hit| h.kind != Kind::WifiOther || cut_off || s.width() >= WIFI_MHZ;
    let hits = named(&measure(&y, rate).into_iter().filter(fits).collect::<Vec<_>>());
    if hits.is_empty() {
        return vec![Heard { kind: Kind::Unknown, offset: s.middle(), width: s.width(), over_db: s.over_db, score: 0.0, share: 0.0 }];
    }
    hits.iter().map(|h| heard(h, s, x, rate_mhz, quiet)).collect()
}

fn heard(h: &Hit, s: &Stretch, x: &[C], rate_mhz: f64, quiet: Option<Quiet>) -> Heard {
    let kind = if h.kind == Kind::WifiOther { wifi(&packets(x, rate_mhz, quiet.map(|q| q.sample))) } else { h.kind };
    Heard { kind, offset: s.middle(), width: s.width(), over_db: s.over_db, score: h.score, share: h.share }
}

/// Video for a goggle is many long packets in a row that nobody confirms. A guess, not a proof: a download whose confirmations are
/// too weak to be heard here looks the same.
fn wifi(p: &Packets) -> Kind {
    let long = p.at.iter().filter(|a| a.1 > 150.0).count();
    if long >= 4 && p.answered * 5 < long {
        Kind::WifiVideo
    } else {
        Kind::WifiOther
    }
}
