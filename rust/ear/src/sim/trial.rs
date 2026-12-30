//! What the listener should say of each made-up transmitter, and what it did say
use super::{mix, Rng};
use crate::listen::{listen, Heard, Kind, Quiet};

pub fn wanted(name: &str) -> &'static [Kind] {
    match name {
        "PAL" => &[Kind::Pal],
        "NTSC" => &[Kind::Ntsc],
        "HDZero" => &[Kind::Hdzero],
        "HDZero narrow" => &[Kind::HdzeroNarrow],
        "fpvOS pairing" => &[Kind::FpvosPairing],
        n if n.starts_with("fpvOS") => &[Kind::Fpvos],
        n if n.starts_with("LTE") => &[Kind::Dji],
        "Wi-Fi video" => &[Kind::WifiVideo],
        n if n.starts_with("Wi-Fi") => &[Kind::WifiOther],
        _ => &[],
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said {
    Right,
    Nothing,
    /// Something is there, but not what
    Something,
    /// Wi-Fi, but the other kind of it
    OtherWifi,
    Wrong,
}

pub fn judge(wanted: &[Kind], heard: &[Heard]) -> Said {
    let names: Vec<Kind> = heard.iter().map(|h| h.kind).filter(|k| *k != Kind::Unknown).collect();
    let wifi = |k: &Kind| matches!(k, Kind::WifiVideo | Kind::WifiOther);
    let strange: Vec<&Kind> = names.iter().filter(|k| !wanted.contains(k)).collect();
    if !strange.is_empty() {
        return if strange.iter().all(|k| wifi(k)) && wanted.iter().any(wifi) { Said::OtherWifi } else { Said::Wrong };
    }
    if !names.is_empty() {
        return Said::Right;
    }
    if heard.is_empty() {
        Said::Nothing
    } else {
        Said::Something
    }
}

/// One look at one transmitter somewhere in what the radio takes in
pub fn one(s: &mix::Signal, snr_db: f64, ms: f64, rng: &mut Rng, quiet: Option<Quiet>) -> Vec<Heard> {
    let room = (13.0 - s.width / 2.0).max(3.0);
    let offset = (2.0 * rng.unit() - 1.0) * room;
    listen(&mix::radio(&[mix::Placed { signal: s, offset, snr_db }], ms, rng, true), mix::RATE, quiet)
}
