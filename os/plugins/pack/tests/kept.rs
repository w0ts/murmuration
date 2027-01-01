//! Every setting that load-five kept, with every value of it, is still understood: other words on the screen must not lose what a
//! user has set. kept/load-five.txt: service, key, kind, value. A setting that really goes away leaves the list in the same change.

use std::collections::BTreeMap;
use std::process::Command;

use tg_plugin::{Info, Kind};

const KEPT: &str = include_str!("kept/load-five.txt");
/// Which picture a TV gets, and who may watch: only with a feed.
#[cfg(feature = "feed")]
const KEPT_WITH_FEED: &str = include_str!("kept/load-twenty-one-feed.txt");

/// Only in a build with `BETAFLIGHT=1` (os/package/parts.json).
const LEFT_OUT: &str = "betaflight";

fn settings(id: &str) -> Info {
    let out = Command::new(env!("CARGO_BIN_EXE_test-pack"))
        .args([id, "--info"])
        .output()
        .unwrap();
    serde_json::from_slice(&out.stdout).unwrap_or_else(|e| panic!("{id}: {e}"))
}

#[test]
fn nothing_that_was_set_is_lost() {
    is_kept(KEPT);
    #[cfg(feature = "feed")]
    is_kept(KEPT_WITH_FEED);
}

fn is_kept(all: &str) {
    let mut lost = vec![];
    for line in all.lines() {
        let all: Vec<&str> = line.split('\t').collect();
        let (id, key, kind) = (all[0], all[1], all[2]);
        if id == LEFT_OUT && cfg!(not(feature = "betaflight")) {
            continue;
        }
        let now = settings(id);
        let same = now.settings.iter().find(|s| s.key == key).is_some_and(|s| {
            let is = match &s.kind {
                Kind::Switch => "Switch",
                Kind::Choice(_) => "Choice",
                Kind::Number { .. } => "Number",
                Kind::Text { .. } => "Text",
            };
            is == kind && all.get(3).is_none_or(|value| s.allows(value))
        });
        if !same {
            lost.push(line);
        }
    }
    assert!(lost.is_empty(), "{lost:#?}");
}

/// Home's simulator, and with it the demo, shows what the services say about themselves. After a change of theirs: SIMULATOR=write.
/// What is left out is not in there; with its switch SIMULATOR=write puts it in, and until then its absence is no fault.
#[test]
fn the_simulator_says_the_same() {
    let file = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../mods/home/sim/services.json"
    );
    let ids = [
        "network",
        "airdrop",
        "screencast",
        "share",
        "smbshare",
        "airplay",
        "airplaytv",
        "backpack",
        #[cfg(feature = "betaflight")]
        LEFT_OUT,
        "firewall",
        "pcdisplay",
    ];
    let mut now: BTreeMap<&str, Info> = ids.iter().map(|id| (*id, settings(id))).collect();
    if std::env::var_os("SIMULATOR").is_some() {
        std::fs::write(file, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
    }
    let text = std::fs::read_to_string(file).unwrap();
    let shown: BTreeMap<&str, Info> = serde_json::from_str(&text).unwrap();
    if !shown.contains_key(LEFT_OUT) {
        now.remove(LEFT_OUT);
    }
    assert!(
        shown == now,
        "the simulator has other texts: run it again with SIMULATOR=write"
    );
}
