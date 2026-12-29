//! What the goggles say about themselves, in the network and when a phone asks.

use crate::display::PANEL;
use crate::keyring::{hex, Keyring};
use crate::plist::{dict, int, text, Value};

/// In the network: a name of our own, which only our program on the Mac looks for. Not Apple's `_airplay._tcp`: a Mac would list
/// the goggles, and then insist on a part that only Apple can give (`os/plugins/AIRPLAY.md`).
pub const KIND: &str = "_tg-screen._tcp";
const MODEL: &str = "Goggles3";
/// The protocol's version. Phones choose by it how to talk: with this one they do not take the way of an old Apple TV.
pub const VERSION: &str = "377.40.00";
const PROTOCOL: &str = "1.1";
const RATE: i32 = 60;

const SCREEN: u64 = 1 << 7;
const AUDIO: u64 = 1 << 9;
const AUDIO_FORMATS: u64 = 1 << 18 | 1 << 19 | 1 << 20;
const ONE_RECORD: u64 = 1 << 30;
/// Picture and sound in one session, set up with SETUP and lists, as we do it. Every receiver with the newer pairing says it
/// (published records of Apple, Roku, Samsung, LG, Sonos).
const ONE_SESSION: u64 = 1 << 38;
const HOMEKIT_PAIRING: u64 = 1 << 46;
const WITHOUT_CODE: u64 = 1 << 47;
const ENCRYPTED: u64 = 1 << 48;

const PLUGGED_IN: u64 = 1 << 2;
const CODE_NEEDED: u64 = 1 << 9;

/// Only what the goggles can. Not FairPlay (14) and not Apple's certificate (26, 51): the phone shall not ask for them.
pub fn features(asks: bool) -> u64 {
    let all =
        SCREEN | AUDIO | AUDIO_FORMATS | ONE_RECORD | ONE_SESSION | HOMEKIT_PAIRING | ENCRYPTED;
    all | if asks { 0 } else { WITHOUT_CODE }
}

fn flags(asks: bool) -> u64 {
    PLUGGED_IN | if asks { CODE_NEEDED } else { 0 }
}

/// The record in the network.
pub fn record(ring: &Keyring, asks: bool) -> Vec<String> {
    let features = features(asks);
    vec![
        format!("deviceid={}", ring.device),
        format!(
            "features=0x{:X},0x{:X}",
            features & 0xffff_ffff,
            features >> 32
        ),
        format!("flags=0x{:x}", flags(asks)),
        format!("model={MODEL}"),
        format!("pi={}", ring.id),
        // a group of its own, and nobody else leads it
        format!("gid={}", ring.id),
        "gcgl=0".into(),
        format!("pk={}", hex(&ring.public())),
        format!("srcvers={VERSION}"),
        format!("protovers={PROTOCOL}"),
        "acl=0".into(),
        "vv=2".into(),
    ]
}

/// The answer to `/info`.
pub fn info(ring: &Keyring, name: &str, asks: bool) -> Value {
    let screen = dict([
        ("uuid", text(&ring.id)),
        ("width", int(PANEL.width)),
        ("height", int(PANEL.height)),
        ("widthPixels", int(PANEL.width)),
        ("heightPixels", int(PANEL.height)),
        ("widthPhysical", int(0)),
        ("heightPhysical", int(0)),
        ("maxFPS", int(RATE)),
        ("refreshRate", Value::Real(1.0 / f64::from(RATE))),
        ("overscanned", Value::Bool(false)),
        ("rotation", Value::Bool(false)),
    ]);
    dict([
        ("name", text(name)),
        ("model", text(MODEL)),
        ("manufacturer", text("tinkerglass")),
        ("deviceID", text(&ring.device)),
        ("macAddress", text(&ring.device)),
        ("pi", text(&ring.id)),
        ("pk", Value::Data(ring.public().into())),
        ("protocolVersion", text(PROTOCOL)),
        ("sourceVersion", text(VERSION)),
        ("features", int(features(asks))),
        ("statusFlags", int(flags(asks))),
        ("vv", int(2)),
        ("keepAliveLowPower", Value::Bool(true)),
        ("keepAliveSendStatsAsBody", Value::Bool(true)),
        ("initialVolume", Value::Real(0.0)),
        ("displays", Value::List(vec![screen])),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    #[test]
    fn it_never_claims_what_the_goggles_do_not_have() {
        for asks in [true, false] {
            for bit in [14, 26, 42, 51] {
                assert_eq!(features(asks) >> bit & 1, 0, "{bit}");
            }
        }
    }

    #[test]
    fn the_record_is_what_phones_expect() {
        let folder = Folder::new("info");
        let ring = Keyring::open(&folder.0).unwrap();
        let record = record(&ring, true);
        assert!(record.iter().all(|r| r.len() < 256));
        assert!(record.contains(&"features=0x401C0280,0x14040".to_string()));
        assert!(record.contains(&"flags=0x204".to_string()));
        assert_eq!(
            info(&ring, "Attic", true).get("statusFlags"),
            Some(&int(0x204))
        );
    }
}
