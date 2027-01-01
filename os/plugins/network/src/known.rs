//! The networks the goggles know. Their numbers are the order in which they are tried.
//!
//! Each is two settings. Those of the first have the names they had when there was only one: whoever had set that one
//! still has it. The band is one choice for all of them: with one for each, a choice did not count for the others.

use tg_plugin::{Info, Row, Setting, Settings};

use crate::band::{self, Band};
use crate::settings::{check, AP_LOGIN, JOIN};

pub const SLOTS: usize = 8;
/// Which of them Home shows.
const SHOWN: &str = "known";
const NAME: &str = "ssid";
const PASSWORD: &str = "psk";
pub const BAND: &str = "band";
/// The Wi-Fi leaves 5 GHz by itself, see [`crate::video`].
const BAND_HELP: &str = "5 GHz off during video";
/// "off": the web page asks for no login in this network.
const LOGIN: &str = "login";
const USE: &str = "use-";
const UP: &str = "up";
const DOWN: &str = "down";
const ALLOW: &str = "allow";

/// An empty password: an open network. It has no `Debug`, so that no message can hold the password.
#[derive(Clone, PartialEq, Eq)]
pub struct Known {
    /// From 1, as the user sees it.
    pub slot: usize,
    pub name: String,
    pub password: String,
    pub band: Band,
}

/// Why one was not joined.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    Password,
    Address,
    /// It went right after it lent an address.
    Gone,
    /// It was not found on 2.4 GHz during video, and may be on 5 GHz.
    Paused,
    /// The access point or the chip connected it outside of its band: where.
    Band(String),
    /// Scans found it only outside of its band.
    Only {
        on: String,
        channels: String,
        /// The other band would have it.
        helps: bool,
    },
}

impl Trouble {
    /// `channels`: those it was found on, and none is in `band`.
    pub fn only(band: Band, channels: &[i32]) -> Self {
        let all: Vec<String> = channels.iter().map(i32::to_string).collect();
        let all = all.join(", ");
        let mut mhz = channels.iter().map(|channel| band::frequency(*channel));
        let helps = band == Band::Two4 && mhz.any(|mhz| Band::Both.has(mhz));
        let on = if helps {
            "5 GHz".into()
        } else {
            format!("channel {all}")
        };
        Trouble::Only {
            on,
            channels: all,
            helps,
        }
    }
    pub fn short(&self) -> String {
        match self {
            Trouble::Password => "Wrong password".into(),
            Trouble::Address => "No IP address".into(),
            Trouble::Gone => "Out of range".into(),
            Trouble::Paused => "5 GHz paused: video".into(),
            Trouble::Band(place) => format!("Steered to {place}"),
            Trouble::Only { on, .. } => format!("Only on {on}"),
        }
    }
    /// When it is the only one that is known.
    pub fn alone(&self) -> String {
        match self {
            Trouble::Password => "Wrong password".into(),
            Trouble::Address => "No IP address".into(),
            Trouble::Gone => "Network lost".into(),
            Trouble::Paused => self.short(),
            Trouble::Band(place) => format!("Steered to {place}"),
            Trouble::Only { channels, .. } => format!("Channel {channels}"),
        }
    }
}

/// The key of a setting of one network.
fn key(what: &str, slot: usize) -> String {
    match slot {
        1 => what.into(),
        _ => format!("{what}_{slot}"),
    }
}
pub fn name_key(slot: usize) -> String {
    key(NAME, slot)
}
pub fn password_key(slot: usize) -> String {
    key(PASSWORD, slot)
}

pub fn login_key(slot: usize) -> String {
    key(LOGIN, slot)
}
/// Whether a changed setting is about the web page's login.
pub fn is_login(key: &str) -> bool {
    key == AP_LOGIN || (1..=SLOTS).any(|slot| key == login_key(slot))
}

pub fn describe(info: Info, name_help: &str) -> Info {
    let slots: Vec<String> = (1..=SLOTS).map(|n| n.to_string()).collect();
    let slots: Vec<&str> = slots.iter().map(String::as_str).collect();
    let which = Setting::choice(SHOWN, "Known network", &slots)
        .only_with("mode", JOIN)
        .help("Up to 8. Lowest number: highest priority");
    let band = Setting::choice(BAND, "Band", &band::NAMES)
        .only_with("mode", JOIN)
        .help(BAND_HELP);
    (1..=SLOTS).fold(info.setting(band).setting(which), |info, slot| {
        let here = |s: Setting| {
            s.only_with("mode", JOIN)
                .only_with(SHOWN, &slot.to_string())
        };
        info.setting(
            here(Setting::text(&name_key(slot), "SSID", ""))
                .help(&format!("{name_help} Empty: network removed")),
        )
        .setting(
            here(Setting::secret(&password_key(slot), "Wi-Fi password"))
                .help("Empty: open network")
                .goes_with(&name_key(slot)),
        )
        .setting(
            here(Setting::switch(&login_key(slot), "Web page login", true))
                .help("Off: no login. Password Wi-Fi only")
                .goes_with(&name_key(slot)),
        )
    })
}

/// Those that can be used. `Err`: none, and what the user can do about it. One that cannot be used does not keep the
/// goggles from the others: [`rows`] says what is wrong with it.
pub fn read<'a>(setting: impl Fn(&str) -> &'a str) -> Result<Vec<Known>, String> {
    let all = named(&setting);
    let usable: Vec<Known> = all
        .iter()
        .filter(|one| fault(one, &all).is_none())
        .cloned()
        .collect();
    if usable.is_empty() {
        let why = all.iter().find_map(|one| fault(one, &all));
        return Err(why.unwrap_or("SSID required".into()));
    }
    Ok(usable)
}

/// See [`crate::settings::Link::is_trusted`].
pub fn is_trusted<'a>(setting: impl Fn(&str) -> &'a str, joined: &str) -> bool {
    let usable = read(&setting).unwrap_or_default();
    let one = usable.iter().find(|one| one.name == joined);
    one.is_some_and(|one| !one.password.is_empty() && setting(&login_key(one.slot)) == "off")
}

/// The network of a pressed row, when it can be used.
pub fn pressed<'a>(row: &str, setting: impl Fn(&str) -> &'a str) -> Option<Known> {
    let slot = slot(row)?;
    let usable = read(setting).ok()?;
    usable.into_iter().find(|one| one.slot == slot)
}

fn named<'a>(setting: &impl Fn(&str) -> &'a str) -> Vec<Known> {
    let band = Band::named(setting(BAND));
    let one = |slot| Known {
        slot,
        name: setting(&name_key(slot)).into(),
        password: setting(&password_key(slot)).into(),
        band,
    };
    (1..=SLOTS)
        .map(one)
        .filter(|known| !known.name.is_empty())
        .collect()
}

fn fault(one: &Known, all: &[Known]) -> Option<String> {
    let twin = all
        .iter()
        .find(|other| other.slot < one.slot && other.name == one.name);
    twin.map(|twin| format!("Same SSID as network {}", twin.slot))
        .or_else(|| check(&one.name, &one.password).err())
}

/// The one that is shown changes places with its neighbour: which settings have to change. `None`: `row` is not about that, or
/// there is no neighbour.
pub fn moved<'a>(row: &str, setting: impl Fn(&str) -> &'a str) -> Option<Settings> {
    let is_up = match row {
        UP => true,
        DOWN => false,
        _ => return None,
    };
    let (one, above, below) = neighbours(&setting)?;
    let other = if is_up { above } else { below }?;
    let take = |to: usize, from: usize| {
        [name_key, password_key, login_key].map(|key| (key(to), setting(&key(from)).to_string()))
    };
    let mut changes = Settings::from([(SHOWN.into(), other.to_string())]);
    changes.extend(take(one.slot, other));
    changes.extend(take(other, one.slot));
    Some(changes)
}

/// The one that is shown, and the numbers of those before and after it.
fn neighbours<'a>(
    setting: &impl Fn(&str) -> &'a str,
) -> Option<(Known, Option<usize>, Option<usize>)> {
    let all = named(setting);
    let at = all
        .iter()
        .position(|k| k.slot.to_string() == setting(SHOWN))?;
    let slot = |at: usize| all.get(at).map(|k| k.slot);
    Some((
        all[at].clone(),
        at.checked_sub(1).and_then(slot),
        slot(at + 1),
    ))
}

fn moves<'a>(setting: &impl Fn(&str) -> &'a str) -> Vec<Row> {
    let Some((one, above, below)) = neighbours(setting) else {
        return vec![];
    };
    let row = |id: &str, way: &str, to: Option<usize>| {
        to.map(|to| Row {
            id: id.into(),
            label: format!("Move {} {way}", one.name),
            help: format!("New position: {to}"),
            ..Row::default()
        })
    };
    let all = [row(UP, "up", above), row(DOWN, "down", below)];
    all.into_iter().flatten().collect()
}

/// When a network is only on 5 GHz and the user left that out: both bands, for all networks.
pub fn allow_row() -> Row {
    Row {
        id: ALLOW.into(),
        label: format!("Allow {}", Band::Both.name()),
        help: BAND_HELP.into(),
        ..Row::default()
    }
}

/// What a press on [`allow_row`] changes. `None`: `row` is another one.
pub fn allowed(row: &str) -> Option<Settings> {
    (row == ALLOW).then(|| Settings::from([(BAND.into(), Band::Both.name().into())]))
}

/// How it stands with a network, for its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    pub name: String,
    pub text: String,
}

/// A row for each, with its number: that is the order. Pressing one joins it. Then two to move the one that is shown.
pub fn rows<'a>(setting: impl Fn(&str) -> &'a str, notes: &[Note], joined: &str) -> Vec<Row> {
    let all = named(&setting);
    let rows = all.iter().map(|one| {
        let fault = fault(one, &all);
        let note = notes.iter().find(|n| n.name == one.name);
        let is_joined = fault.is_none() && one.name == joined;
        let value = match note {
            _ if fault.is_some() => "Not usable",
            _ if is_joined => "Connected",
            Some(note) => &note.text,
            None => "Known",
        };
        let help = if is_joined || fault.is_some() {
            ""
        } else {
            "Press: connect. Order unchanged"
        };
        Row {
            id: format!("{USE}{}", one.slot),
            label: format!("{}  {}", one.slot, one.name),
            help: help.into(),
            state: fault.unwrap_or_default(),
            value: value.into(),
        }
    });
    rows.chain(moves(&setting)).collect()
}

/// The network of a row, when it is one.
fn slot(row: &str) -> Option<usize> {
    row.strip_prefix(USE)?.parse().ok()
}

/// Why none was joined, in numbers instead of names: it also goes into the log.
pub fn none_joined(known: &[Known], troubles: &[Option<Trouble>]) -> String {
    let told: Vec<String> = known
        .iter()
        .zip(troubles)
        .filter_map(|(one, trouble)| {
            let why = trouble.as_ref()?.short();
            let (first, rest) = why.split_at(1);
            let first = first.to_lowercase();
            Some(format!("network {}: {first}{rest}", one.slot))
        })
        .collect();
    let rest = known.len() - told.len();
    match (told.is_empty(), rest) {
        (true, _) => "No known network in range".into(),
        (false, 0) => format!("Not connected. {}", told.join("; ")),
        (false, _) => format!("Not connected. {}. Others out of range", told.join("; ")),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    type Set = BTreeMap<String, String>;

    fn set(changes: &[(&str, &str)]) -> Set {
        let owned = |(key, value): &(&str, &str)| (key.to_string(), value.to_string());
        changes.iter().map(owned).collect()
    }
    fn get<'a>(set: &'a Set) -> impl Fn(&str) -> &'a str {
        |key| set.get(key).map_or("", String::as_str)
    }
    fn slots(known: &[Known]) -> Vec<usize> {
        known.iter().map(|k| k.slot).collect()
    }

    #[test]
    fn the_one_of_before_is_the_first() {
        let old = set(&[
            ("ssid", "Attic"),
            ("psk", "made-up-1"),
            ("band", "2.4 + 5 GHz"),
        ]);
        let known = read(get(&old)).ok().unwrap();
        assert_eq!(slots(&known), [1]);
        assert_eq!(
            (known[0].name.as_str(), known[0].band),
            ("Attic", Band::Both)
        );
        assert_eq!(known[0].password, "made-up-1");
    }

    #[test]
    fn one_band_counts_for_all() {
        // band_2: what an older version kept for the second alone
        let mut all = set(&[
            ("ssid", "Attic"),
            ("ssid_2", "Barn"),
            ("band_2", "2.4 + 5 GHz"),
        ]);
        let bands = |all: &Set| -> Vec<Band> {
            let known = read(get(all)).ok().unwrap();
            known.iter().map(|k| k.band).collect()
        };
        assert_eq!(bands(&all), [Band::Two4; 2]);
        all.insert("band".into(), "2.4 + 5 GHz".into());
        assert_eq!(bands(&all), [Band::Both; 2]);
    }

    #[test]
    fn one_that_cannot_be_used_leaves_the_others() {
        let all = set(&[
            ("ssid", "Attic"),
            ("psk", "short"),
            ("ssid_3", "Barn"),
            ("psk_3", "made-up-3"),
            ("ssid_5", "Barn"),
        ]);
        assert_eq!(slots(&read(get(&all)).ok().unwrap()), [3]);
        let rows = rows(get(&all), &[], "Barn");
        let seen: Vec<_> = rows
            .iter()
            .map(|r| (r.label.as_str(), r.value.as_str(), r.state.as_str()))
            .collect();
        assert_eq!(
            seen,
            [
                ("1  Attic", "Not usable", "Password: 8 to 63 characters"),
                ("3  Barn", "Connected", ""),
                ("5  Barn", "Not usable", "Same SSID as network 3"),
            ]
        );
        assert!(!format!("{rows:?}").contains("made-up"));
        let none = |changes: &[(&str, &str)]| {
            let set = set(changes);
            let why = read(get(&set)).err();
            why.unwrap()
        };
        assert_eq!(none(&[]), "SSID required");
        assert_eq!(
            none(&[("ssid_2", "Barn"), ("psk_2", "short")]),
            "Password: 8 to 63 characters"
        );
    }

    #[test]
    fn one_changes_places_with_its_neighbour() {
        let all = set(&[
            ("known", "4"),
            ("ssid", "Attic"),
            ("psk", "made-up-1"),
            ("ssid_4", "Barn"),
            ("ssid_7", "Cellar"),
            ("psk_7", "made-up-7"),
        ]);
        let after = |all: &Set, row: &str| {
            let mut new = all.clone();
            new.extend(moved(row, get(all)).unwrap());
            new
        };
        let names = |all: &Set| -> Vec<(usize, String, String)> {
            let known = named(&get(all)).into_iter();
            known.map(|k| (k.slot, k.name, k.password)).collect()
        };
        let one = |slot, name: &str, password: &str| (slot, name.to_string(), password.to_string());
        let up = after(&all, UP);
        let expected = [
            one(1, "Barn", ""),
            one(4, "Attic", "made-up-1"),
            one(7, "Cellar", "made-up-7"),
        ];
        assert_eq!(names(&up), expected);
        assert_eq!(up["known"], "1", "it stays the one that is shown");
        assert!(moved(UP, get(&up)).is_none());
        assert_eq!(names(&after(&up, DOWN)), names(&all));
        let ids = |all: &Set| -> Vec<String> {
            let rows = rows(get(all), &[], "").into_iter();
            rows.map(|r| r.id)
                .filter(|id| !id.starts_with(USE))
                .collect()
        };
        assert_eq!(
            (ids(&all), ids(&up)),
            (vec![UP.into(), DOWN.into()], vec![DOWN.into()])
        );
        let empty = after(&all, DOWN);
        let empty = set(&[("known", "2"), ("ssid", &empty["ssid"])]);
        assert!(ids(&empty).is_empty() && moved(UP, get(&empty)).is_none());
        assert!(moved("use-1", get(&all)).is_none());
    }

    #[test]
    fn only_a_network_with_a_password_is_trusted_and_only_when_the_user_says_so() {
        let mut all = set(&[
            ("ssid", "Attic"),
            ("psk", "made-up-1"),
            ("login", "on"),
            ("ssid_2", "Barn"),
            ("psk_2", "made-up-2"),
            ("login_2", "off"),
            ("ssid_3", "Cafe"),
            ("login_3", "off"),
            ("known", "2"),
        ]);
        let trusts =
            |all: &Set| ["Attic", "Barn", "Cafe", "", "Den"].map(|n| is_trusted(get(all), n));
        assert_eq!(trusts(&all), [false, true, false, false, false]);
        // it goes along when they change places
        all.extend(moved(UP, get(&all)).unwrap());
        assert_eq!(
            (&*all["ssid"], &*all["login"], &*all["login_2"]),
            ("Barn", "off", "on")
        );
        assert_eq!(trusts(&all), [false, true, false, false, false]);
        assert!(
            is_login("login_8") && is_login("ap_login") && !is_login("login_9") && !is_login("psk")
        );
        let info = describe(Info::new("", ""), "");
        let new = info.settings.iter().filter(|s| is_login(&s.key));
        assert!(
            new.clone().count() == SLOTS
                && new
                    .clone()
                    .all(|s| s.default == "on" && !s.goes_with.is_empty())
        );
    }

    #[test]
    fn only_on_another_band() {
        let said = |band, channels: &[i32]| {
            let only = Trouble::only(band, channels);
            (only.short(), only.alone())
        };
        let of = |short: &str, alone: &str| (short.to_string(), alone.to_string());
        assert_eq!(
            said(Band::Two4, &[64, 128]),
            of("Only on 5 GHz", "Channel 64, 128")
        );
        assert_eq!(
            said(Band::Two4, &[149]),
            of("Only on channel 149", "Channel 149"),
            "the other band has not got that either"
        );
        assert_eq!(
            said(Band::Both, &[149]),
            of("Only on channel 149", "Channel 149")
        );
        assert_eq!(allowed("allow").unwrap(), set(&[("band", "2.4 + 5 GHz")]));
        assert!(allowed("up").is_none() && allow_row().value.is_empty());
    }

    #[test]
    fn why_none_was_joined() {
        let all = set(&[("ssid", "Attic"), ("ssid_4", "Barn")]);
        let known = read(get(&all)).ok().unwrap();
        assert_eq!(
            none_joined(&known, &[None, None]),
            "No known network in range"
        );
        assert_eq!(
            none_joined(&known, &[None, Some(Trouble::Password)]),
            "Not connected. network 4: wrong password. Others out of range"
        );
        let both = [Some(Trouble::Address), Some(Trouble::Password)];
        assert_eq!(
            none_joined(&known, &both),
            "Not connected. network 1: no IP address; network 4: wrong password"
        );
    }

    #[test]
    fn home_can_show_all_of_it() {
        let info = describe(
            Info::new("", ""),
            "1 to 32 characters, no quotes or backslashes.",
        );
        assert_eq!(info.settings.len(), 2 + 3 * SLOTS);
        // Home keeps 159 letters of a help, and 4 conditions
        assert!(info
            .settings
            .iter()
            .all(|s| s.help.len() < 160 && s.only_with.len() <= 4));
        let secret = info.settings.iter().find(|s| s.key == "psk_8").unwrap();
        assert_eq!(secret.goes_with, "ssid_8");
        assert_eq!((slot("use-7"), slot("signal")), (Some(7), None));
    }
}
