//! Apple's FairPlay is not in here, and nothing here answers for it: see `os/plugins/AIRPLAY.md`. A phone that insists on it
//! is refused, and the user learns why. If it ever comes, it comes as a program of its own that this file asks.

use crate::plist::Value;

pub const PATH: &str = "/fp-setup";
pub const NEEDED: &str = "FairPlay device: not supported";

/// The key of the picture is locked with it.
pub fn is_needed(setup: &Value) -> bool {
    setup.get("ekey").is_some()
}
