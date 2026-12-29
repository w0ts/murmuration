//! One user name and password for whoever wants to come in: the network folder, the web page, the hotspot. The user sets them once,
//! in Home's System page. The core keeps them, and gives them only to plugins that ask ([`crate::Info::wants_login`]).

/// Whose settings they are in the core's file and on its channel. No plugin has this id.
pub const ID: &str = "goggles";
pub const USER: &str = "user";
pub const PASSWORD: &str = "password";
/// What a plugin's [`crate::Plugin::setting`] hears when one has changed.
pub const USER_KEY: &str = "login.user";
pub const PASSWORD_KEY: &str = "login.password";

/// When the user chose none.
pub const NOBODY: &str = "goggles";
pub const USER_MAX: usize = 20;
/// What a Wi-Fi password takes, since the hotspot has it too.
pub const PASSWORD_MIN: usize = 8;
pub const PASSWORD_MAX: usize = 63;

/// What a service says without a password, in its status: the place, and what is to do there.
pub const MISSING: (&str, &str) = (
    "Password required",
    "Set in General, Device. No access until then",
);

/// It has no `Debug`, so that no message can hold the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Login {
    pub user: String,
    pub password: String,
}

/// Letters that every keyboard has, and no colon: it ends the name in a browser's login (RFC 7617).
pub fn is_user(typed: &str) -> bool {
    let fits = |c: char| c.is_ascii_alphanumeric() || "._-".contains(c);
    (1..=USER_MAX).contains(&typed.len()) && typed.chars().all(fits)
}

/// Letters, digits and signs that every keyboard has. No space at an end: nobody would see it.
pub fn is_password(typed: &str) -> bool {
    let fits = |c: char| c == ' ' || c.is_ascii_graphic();
    (PASSWORD_MIN..=PASSWORD_MAX).contains(&typed.len())
        && typed.chars().all(fits)
        && typed.trim() == typed
}

/// `Err`: why the core does not take it, for the user. An empty one deletes.
pub fn check(key: &str, value: &str) -> Result<(), &'static str> {
    match key {
        USER | PASSWORD if value.is_empty() => Ok(()),
        USER if is_user(value) => Ok(()),
        USER => Err("User name: up to 20 letters, digits and . _ -"),
        PASSWORD if is_password(value) => Ok(()),
        PASSWORD => Err("Password: 8 to 63 letters, digits and symbols"),
        _ => Err("Unknown setting"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_can_be_a_password() {
        let long = "x".repeat(64);
        for bad in [
            "seven-7",
            " eight-88",
            "eight-88 ",
            "tab\tinside",
            "Zürich 2026",
            &long,
        ] {
            assert!(check(PASSWORD, bad).is_err(), "{bad}");
        }
        for good in ["", "eight-88", "Tiny whoop-26", "si:gn!\"\\'<>", &long[1..]] {
            assert!(check(PASSWORD, good).is_ok(), "{good}");
        }
    }

    #[test]
    fn what_can_be_a_user_name() {
        for bad in ["a b", "a:b", "é", "a\\b", &"x".repeat(21)] {
            assert!(check(USER, bad).is_err(), "{bad}");
        }
        assert!(check(USER, "mia.w_1-2").is_ok() && check(USER, "").is_ok());
        assert!(check("other", "").is_err());
    }
}
