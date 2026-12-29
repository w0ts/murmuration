//! The user name and password of the whole device, see [`tg_plugin::login`]. They are kept beside the settings of the plugins, where
//! an earlier version of the core leaves them alone.

use tg_plugin::login::{self, Login, ID, NOBODY, PASSWORD, PASSWORD_KEY, USER, USER_KEY};
use tg_plugin::Settings;

use crate::store::Choices;

/// Where the user may have set one before, the first that has a usable one: plugin and key.
const BEFORE: [(&str, &str); 3] = [
    ("smbshare", "passphrase"),
    ("airdrop", "passphrase"),
    ("network", "ap_psk"),
];
const USER_BEFORE: (&str, &str) = ("smbshare", "login");
/// With it, who comes into the network folder can also delete there.
const CHANGES: (&str, &str) = ("smbshare", "changes");
/// Every hotspot had it at first, so it is nobody's choice.
const KNOWN_TO_ALL: &str = "tinkerglass";

/// `None`: no password is set.
pub fn read(choices: &Choices) -> Option<Login> {
    let password = one(choices, ID, PASSWORD).filter(|p| login::is_password(p))?;
    Some(Login {
        user: user(choices),
        password: password.into(),
    })
}

/// It is there also without a password.
pub fn user(choices: &Choices) -> String {
    let chosen = one(choices, ID, USER).filter(|u| login::is_user(u));
    chosen.unwrap_or(NOBODY).into()
}

/// For a plugin that asks for them, under the keys that it hears of later too.
pub fn given(choices: &Choices) -> Settings {
    let password = read(choices).map_or(String::new(), |l| l.password);
    Settings::from([
        (USER_KEY.into(), user(choices)),
        (PASSWORD_KEY.into(), password),
    ])
}

/// What the user had set in single services, once. They keep theirs: an earlier version still needs it after a try from memory.
/// Another one than the folder's own may be known to guests: they are not to delete recordings with it, so the folder's changes are
/// off then, until the user allows them again.
/// `None`: nothing to take over, or that is done, also when the user has emptied it since.
pub fn taken_over(choices: &Choices) -> Option<Choices> {
    let ours = choices.settings.get(ID);
    let has = |key| ours.is_some_and(|s| s.contains_key(key));
    if has(PASSWORD) {
        return None;
    }
    let usable = |p: &&str| login::is_password(p) && *p != KNOWN_TO_ALL;
    let (from, password) = BEFORE.iter().find_map(|(plugin, key)| {
        let password = one(choices, plugin, key).filter(usable)?;
        Some((*plugin, password))
    })?;
    let user = one(choices, USER_BEFORE.0, USER_BEFORE.1).filter(|u| login::is_user(u));
    let mut new = choices.clone();
    if from != CHANGES.0 {
        if let Some(of) = new.settings.get_mut(CHANGES.0) {
            of.insert(CHANGES.1.into(), "off".into());
        }
    }
    let to = new.settings.entry(ID.into()).or_default();
    to.insert(PASSWORD.into(), password.into());
    if let Some(user) = user.filter(|_| !has(USER)) {
        to.insert(USER.into(), user.into());
    }
    Some(new)
}

/// As it was typed, but for spaces at the ends.
fn one<'a>(choices: &'a Choices, plugin: &str, key: &str) -> Option<&'a str> {
    let value = choices.settings.get(plugin)?.get(key)?.trim();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    type One = (&'static str, &'static str, &'static str);
    const FOLDER: One = ("smbshare", "passphrase", " made-up-1 ");
    const BROWSER: One = ("airdrop", "passphrase", "made-up-2");
    const HOTSPOT: One = ("network", "ap_psk", "made-up-3");

    fn choices(all: &[One]) -> Choices {
        let mut choices = Choices::default();
        for (plugin, key, value) in all {
            let of = choices.settings.entry(plugin.to_string()).or_default();
            of.insert(key.to_string(), value.to_string());
        }
        choices
    }
    fn after(all: &[One]) -> Option<(String, String)> {
        let new = taken_over(&choices(all))?;
        read(&new).map(|l| (l.user, l.password))
    }
    fn is(user: &str, password: &str) -> Option<(String, String)> {
        Some((user.into(), password.into()))
    }

    #[test]
    fn the_folders_wins() {
        let user = ("smbshare", "login", "mia");
        let short = ("smbshare", "passphrase", "short");
        assert_eq!(
            after(&[HOTSPOT, BROWSER, FOLDER]),
            is("goggles", "made-up-1")
        );
        assert_eq!(after(&[FOLDER, user]), is("mia", "made-up-1"));
        assert_eq!(after(&[HOTSPOT, BROWSER]), is("goggles", "made-up-2"));
        assert_eq!(after(&[HOTSPOT, short]), is("goggles", "made-up-3"));
        assert_eq!(after(&[("network", "ap_psk", KNOWN_TO_ALL)]), None);
        assert_eq!(after(&[]), None);
    }

    #[test]
    fn guests_do_not_get_to_delete() {
        const ON: One = (CHANGES.0, CHANGES.1, "on");
        let changes = |all: &[One]| {
            let new = taken_over(&choices(all))?;
            new.settings.get(CHANGES.0)?.get(CHANGES.1).cloned()
        };
        assert_eq!(changes(&[FOLDER, HOTSPOT, ON]), Some("on".into()));
        for guests in [HOTSPOT, BROWSER] {
            assert_eq!(changes(&[guests, ON]), Some("off".into()));
        }
        assert_eq!(changes(&[HOTSPOT]), None, "there is no folder");
        let done = (ID, PASSWORD, "made-up-9");
        assert_eq!(changes(&[HOTSPOT, ON, done]), None, "allowed again since");
    }

    #[test]
    fn only_once() {
        assert_eq!(after(&[FOLDER, (ID, PASSWORD, "made-up-9")]), None);
        assert_eq!(after(&[FOLDER, (ID, PASSWORD, "")]), None, "emptied since");
        let new = taken_over(&choices(&[FOLDER])).unwrap();
        assert_eq!(new.settings["smbshare"]["passphrase"], FOLDER.2);
    }
}
