//! The band of the Wi-Fi had four choices, and has two. Whoever had one with 5 GHz has the one with 5 GHz now.

use crate::store::Choices;

/// The plugin that has the setting, its key and the choice with 5 GHz (`plugins/network/src/band.rs`).
pub const ID: &str = "network";
pub const KEY: &str = "band";
pub const NEW: &str = "2.4 + 5 GHz";
const OLD: [&str; 3] = ["5 GHz, channels 36 to 48", "5 GHz", "2.4 and 5 GHz"];

/// `None`: there is nothing to change.
pub fn taken_over(choices: &Choices) -> Option<Choices> {
    let band = choices.settings.get(ID)?.get(KEY)?;
    if !OLD.contains(&band.as_str()) {
        return None;
    }
    let mut new = choices.clone();
    let of = new.settings.entry(ID.into()).or_default();
    of.insert(KEY.into(), NEW.into());
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_old_choice_with_5_ghz_becomes_the_new_one() {
        let with = |band: &str| {
            let mut choices = Choices::default();
            let of = choices.settings.entry(ID.into()).or_default();
            of.insert(KEY.into(), band.into());
            choices
        };
        for old in OLD {
            let new = taken_over(&with(old)).unwrap();
            assert_eq!(new.settings[ID][KEY], NEW);
            assert!(taken_over(&new).is_none(), "once");
        }
        assert!(taken_over(&with("2.4 GHz")).is_none());
        assert!(taken_over(&Choices::default()).is_none(), "nothing chosen");
    }
}
