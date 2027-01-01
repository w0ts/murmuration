//! Goggles that had settings before there was one for who may see their screen: PC and TV keep what they had until the user chooses.

use crate::store::Choices;

/// The plugin that has the setting, and its key (`plugins/share/src/lib.rs`).
pub const ID: &str = "share";
pub const KEY: &str = "before";

/// Once: afterwards there is something of that plugin. `None`: that is so already. `was_read`: there was a file with
/// choices, also when nothing is in it: who switches a service on by hand each time has chosen nothing. Without one these goggles are new,
/// or nobody knows what was chosen.
pub fn noted(choices: &Choices, was_read: bool) -> Option<Choices> {
    if choices.settings.contains_key(ID) {
        return None;
    }
    let was = if was_read { "on" } else { "off" };
    let mut new = choices.clone();
    let of = new.settings.entry(ID.into()).or_default();
    of.insert(KEY.into(), was.into());
    Some(new)
}

/// The goggles view had "Open", too. Whoever chose that has it with a password: a choice of an earlier version is no damage, which would close
/// it. `None`: there is nothing to note.
pub fn view_noted(choices: &Choices) -> Option<Choices> {
    const VIEW: &str = "view";
    choices
        .settings
        .get(ID)?
        .get(VIEW)
        .filter(|v| *v == "Open")?;
    let mut new = choices.clone();
    let of = new.settings.entry(ID.into()).or_default();
    of.insert(VIEW.into(), "With password".into());
    Some(new)
}

/// The setting of the video feed, which came later (`plugins/share/src/lib.rs`).
pub const FEED: &str = "feed";

/// Who had "Video without login" on the web page has the video feed open to everybody, until the user chooses: it takes the other one's
/// place. `None`: there is nothing to note.
pub fn feed_noted(choices: &Choices) -> Option<Choices> {
    let was = choices
        .settings
        .get("airdrop")
        .and_then(|of| of.get("video"));
    let has_chosen = choices
        .settings
        .get(ID)
        .is_some_and(|of| of.contains_key(FEED));
    if has_chosen || was.is_none_or(|was| was != "on") {
        return None;
    }
    let mut new = choices.clone();
    let of = new.settings.entry(ID.into()).or_default();
    of.insert(FEED.into(), "Open".into());
    Some(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_without_login_goes_on_as_the_open_feed_until_somebody_chooses() {
        let mut choices = Choices::default();
        assert!(feed_noted(&choices).is_none());
        let web = choices.settings.entry("airdrop".into()).or_default();
        web.insert("video".into(), "on".into());
        let new = feed_noted(&choices).unwrap();
        assert_eq!(new.settings[ID][FEED], "Open");
        assert!(feed_noted(&new).is_none(), "once");
        choices
            .settings
            .get_mut("airdrop")
            .unwrap()
            .insert("video".into(), "off".into());
        assert!(feed_noted(&choices).is_none());
    }

    #[test]
    fn an_open_view_asks_for_the_password_since() {
        let mut choices = Choices::default();
        assert!(view_noted(&choices).is_none());
        for (was, is) in [("Open", Some("With password")), ("Off", None), ("", None)] {
            let of = choices.settings.entry(ID.into()).or_default();
            of.insert("view".into(), was.into());
            let new = view_noted(&choices).map(|new| new.settings[ID]["view"].clone());
            assert_eq!(new.as_deref(), is, "{was:?}");
        }
    }

    fn was(choices: &Choices, was_read: bool) -> Option<String> {
        noted(choices, was_read).map(|new| new.settings[ID][KEY].clone())
    }

    #[test]
    fn only_goggles_that_were_in_use_keep_it_and_only_once() {
        let mut used = Choices::default();
        assert_eq!(was(&used, false), Some("off".into()), "new, or broken");
        assert_eq!(was(&used, true), Some("on".into()), "nothing chosen");
        used.at_power_on.insert("network".into());
        assert_eq!(was(&used, true), Some("on".into()));
        let chosen = noted(&Choices::default(), false).unwrap();
        assert_eq!(was(&chosen, true), None);
    }
}
