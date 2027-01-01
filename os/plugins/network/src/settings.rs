//! What the user chose, checked before anything runs.

use std::fmt::Write;

use tg_plugin::{name, Info, Setting};

use crate::band::Band;
use crate::known::{self, Known};

pub const JOIN: &str = "join";
const CHANNELS_5: [&str; 4] = ["36", "40", "44", "48"];
/// The goggles' name, for all plugins.
pub const NAME: &str = "name";
/// Of the hotspot. See [`known::login_key`].
pub const AP_LOGIN: &str = "ap_login";
pub const LAST_ON_2_4: i32 = 14;
const CHANNEL_CHOICE: &str = "channel_choice";
const FIXED: &str = "Fixed";
const AUTOMATIC: &str = "Automatic";
const COUNTRY: &str = "US";
const NAME_MAX: usize = 32;
const PASSWORD_MIN: usize = 8;
const PASSWORD_MAX: usize = 63;
/// ISO 3166-1
const COUNTRIES: &str = "AD AE AF AG AI AL AM AO AQ AR AS AT AU AW AX AZ BA BB BD BE BF BG BH BI BJ BL BM BN BO BQ BR BS BT BV BW BY \
    BZ CA CC CD CF CG CH CI CK CL CM CN CO CR CU CV CW CX CY CZ DE DJ DK DM DO DZ EC EE EG EH ER ES ET FI FJ FK \
    FM FO FR GA GB GD GE GF GG GH GI GL GM GN GP GQ GR GS GT GU GW GY HK HM HN HR HT HU ID IE IL IM IN IO IQ IR \
    IS IT JE JM JO JP KE KG KH KI KM KN KP KR KW KY KZ LA LB LC LI LK LR LS LT LU LV LY MA MC MD ME MF MG MH MK \
    ML MM MN MO MP MQ MR MS MT MU MV MW MX MY MZ NA NC NE NF NG NI NL NO NP NR NU NZ OM PA PE PF PG PH PK PL PM \
    PN PR PS PT PW PY QA RE RO RS RU RW SA SB SC SD SE SG SH SI SJ SK SL SM SN SO SR SS ST SV SX SY SZ TC TD TF \
    TG TH TJ TK TL TM TN TO TR TT TV TW TZ UA UG UM US UY UZ VA VC VE VG VI VN VU WF WS YE YT ZA ZM ZW";

/// The link to bring up. An empty password: an open network.
#[derive(Clone, PartialEq, Eq)]
pub enum Link {
    Hotspot {
        /// The goggles' name.
        name: String,
        password: String,
        /// It is the hotspot's own one, which the user has to read somewhere.
        own: bool,
        channel: i32,
        /// The least disturbed channel instead, see [`crate::channel`]. Only on 2.4 GHz.
        automatic: bool,
        /// Only on 5 GHz: there the driver sends in no country but a named one.
        country: Option<String>,
        /// The one during video.
        channel_24: i32,
    },
    /// At least one.
    Join { known: Vec<Known> },
}

pub fn describe(info: Info) -> Info {
    let hotspot = |s: Setting| s.only_with("mode", "hotspot");
    let name_help = "1 to 32 characters.";
    let info = info
        .setting(
            Setting::text(NAME, "Goggles' name", name::NAME)
                .help("AirPlay, share, hotspot and .local name"),
        )
        // while nobody can tell what was chosen the goggles open no network of their own
        .setting(Setting::choice("mode", "Mode", &["hotspot", JOIN]).unsure(JOIN))
        .setting(
            hotspot(Setting::switch("ap_open", "Open hotspot", false).unsure("off"))
                .help("On: no password, open access. Off: device password"),
        )
        .setting(
            hotspot(Setting::switch(AP_LOGIN, "Web page login", true).unsure("on"))
                .only_with("ap_open", "off")
                .help("Off: no login for hotspot devices"),
        )
        .setting(
            hotspot(Setting::switch("hotspot_5g", "5 GHz hotspot", false).unsure("off"))
                .help("2.4 GHz during video. Local regulations apply"),
        )
        .setting(
            hotspot(Setting::choice(
                CHANNEL_CHOICE,
                "Channel choice",
                &[FIXED, AUTOMATIC],
            ))
            .only_with("hotspot_5g", "off")
            .help("Automatic: scan at hotspot start"),
        )
        .setting(
            hotspot(Setting::number("channel", "2.4 GHz channel", 1, 13, 6))
                .only_with("hotspot_5g", "off")
                .only_with(CHANNEL_CHOICE, FIXED),
        )
        .setting(
            hotspot(Setting::choice("channel_5g", "5 GHz channel", &CHANNELS_5))
                .only_with("hotspot_5g", "on"),
        )
        .setting(
            hotspot(Setting::text("country", "Country", COUNTRY))
                .only_with("hotspot_5g", "on")
                .help("Two-letter code"),
        );
    known::describe(info, name_help)
}

impl Link {
    /// `login`: the password of the whole device. `own`: the hotspot's own one, while the user has set none. `Err`: what the user
    /// can do about it.
    pub fn read<'a>(
        setting: impl Fn(&str) -> &'a str,
        login: Option<String>,
        own: impl FnOnce() -> Result<String, String>,
    ) -> Result<Self, String> {
        let link = if setting("mode") == JOIN {
            Link::Join {
                known: known::read(setting)?,
            }
        } else {
            let is_5 = setting("hotspot_5g") == "on";
            let channel = setting(if is_5 { "channel_5g" } else { "channel" });
            let open = setting("ap_open") == "on";
            let number = |channel: &str| channel.parse().map_err(|_| "Choose a channel");
            Link::Hotspot {
                name: name::clean(setting(NAME)),
                own: login.is_none() && !open,
                password: match login {
                    _ if open => String::new(),
                    Some(password) => password,
                    None => own()?,
                },
                channel: number(channel)?,
                automatic: !is_5 && setting(CHANNEL_CHOICE) == AUTOMATIC,
                channel_24: number(setting("channel"))?,
                country: is_5.then(|| country(setting("country"))).transpose()?,
            }
        };
        Ok(link)
    }

    /// What is started, for the user.
    pub fn title(&self) -> String {
        match self {
            Link::Hotspot { name, .. } => name.clone(),
            Link::Join { known } => match &known[..] {
                [one] => one.name.clone(),
                all => format!("{} known networks", all.len()),
            },
        }
    }

    /// Whether the user trusts everybody in the network that is up. `joined`: its name, when it is not the hotspot. One without a
    /// password is never trusted: any access point can have its name.
    pub fn is_trusted<'a>(&self, setting: impl Fn(&str) -> &'a str, joined: &str) -> bool {
        match self {
            Link::Hotspot { password, .. } => !password.is_empty() && setting(AP_LOGIN) == "off",
            Link::Join { .. } => known::is_trusted(setting, joined),
        }
    }

    /// What it does until it is up.
    pub fn starting(&self) -> &'static str {
        match self {
            Link::Hotspot { .. } => "Starting the hotspot",
            Link::Join { .. } => "Joining",
        }
    }

    pub fn is_hotspot_on_5(&self) -> bool {
        matches!(self, Link::Hotspot { channel, .. } if *channel > LAST_ON_2_4)
    }

    /// Whether 5 GHz was chosen, also together with 2.4 GHz.
    pub fn may_be_on_5(&self) -> bool {
        match self {
            Link::Hotspot { .. } => self.is_hotspot_on_5(),
            Link::Join { known } => known.iter().any(|one| one.band.reaches_5()),
        }
    }

    /// Whether the connection to this network can stay when the settings become `new`. It may have got another number.
    pub fn stays(&self, new: &Link, joined: &str) -> bool {
        let find = |link: &Link| match link {
            Link::Join { known } => known.iter().find(|one| one.name == joined).cloned(),
            Link::Hotspot { .. } => None,
        };
        let about = |one: Known| (one.password, one.band);
        find(self).is_some_and(|now| Some(about(now)) == find(new).map(about))
    }
}

fn country(typed: &str) -> Result<String, String> {
    let code = if typed.is_empty() {
        COUNTRY.into()
    } else {
        typed.to_ascii_uppercase()
    };
    let known = COUNTRIES.split_whitespace().any(|c| c == code);
    known
        .then_some(code)
        .ok_or("Two-letter country code, such as US".into())
}

/// hostapd and wpa_supplicant take both as they are, in lines and in quotes.
pub fn check(name: &str, password: &str) -> Result<(), String> {
    let breaks = |c: char| c.is_ascii_control() || c == '"' || c == '\\';
    let why = if name.is_empty() {
        "SSID required"
    } else if name.len() > NAME_MAX {
        "SSID too long"
    } else if name.contains(breaks) {
        "SSID: no quotes or backslashes"
    } else if !password.is_empty() && !(PASSWORD_MIN..=PASSWORD_MAX).contains(&password.len()) {
        "Password: 8 to 63 characters"
    } else if password.contains(breaks) || !password.is_ascii() {
        "Password: no quotes, backslashes or accents"
    } else {
        return Ok(());
    };
    Err(why.into())
}

/// What hostapd reads.
pub fn hostapd(
    interface: &str,
    sockets: &str,
    name: &str,
    password: &str,
    channel: i32,
    country: Option<&str>,
) -> String {
    let mode = if country.is_some() { "a" } else { "g" };
    let mut text = format!(
        "interface={interface}\ndriver=nl80211\nctrl_interface={sockets}\nssid={name}\nhw_mode={mode}\nchannel={channel}\n"
    );
    if let Some(country) = country {
        text += &format!("country_code={country}\nieee80211d=1\n");
    }
    text += "ieee80211n=1\nwmm_enabled=1\nauth_algs=1\n";
    if !password.is_empty() {
        text +=
            &format!("wpa=2\nwpa_key_mgmt=WPA-PSK\nrsn_pairwise=CCMP\nwpa_passphrase={password}\n");
    }
    text
}

/// What wpa_supplicant reads; a network's place in `known` is its number there. It takes the first one that is here, or
/// `now` when that is; within one name the strongest. It scans and joins only in the bands, and never scans while it is connected: that would send on
/// every channel. `low`: all of them are on 2.4 GHz for now.
pub fn wpa_supplicant(sockets: &str, known: &[Known], now: Option<usize>, low: bool) -> String {
    let mut text =
        format!("ctrl_interface={sockets}\nupdate_config=0\np2p_disabled=1\nap_scan=1\n");
    // the widest: after a video each may go to 5 GHz again
    let on_5 = known.iter().any(|one| one.band.reaches_5());
    let widest = if on_5 { Band::Both } else { Band::Two4 };
    writeln!(text, "freq_list={}", list(&widest.frequencies())).expect("a text takes any text");
    let blocks = known.iter().enumerate();
    text.extend(blocks.map(|(i, one)| {
        let first = usize::from(now == Some(i)) * known.len();
        network(one, priority(known.len(), i) + first, low)
    }));
    text
}

/// Of number `i` of `all`: a higher one goes first.
pub fn priority(all: usize, i: usize) -> usize {
    all - i
}

pub fn list(frequencies: &[i32]) -> String {
    let all: Vec<String> = frequencies.iter().map(i32::to_string).collect();
    all.join(" ")
}

fn network(one: &Known, priority: usize, low: bool) -> String {
    let mut text = format!(
        "network={{\nssid=\"{}\"\nscan_ssid=1\npriority={priority}\n",
        one.name
    );
    let band = if low { Band::Two4 } else { one.band };
    let list = list(&band.frequencies());
    write!(text, "scan_freq={list}\nfreq_list={list}\n").expect("a text takes any text");
    text += "bgscan=\"\"\n";
    text += &match one.password.as_str() {
        "" => "key_mgmt=NONE\n".to_string(),
        password => format!("key_mgmt=WPA-PSK\npsk=\"{password}\"\n"),
    };
    text + "}\n"
}

/// What dnsmasq reads. It gives addresses only: with a router or a name server from here, a PC would lose the internet.
pub fn dnsmasq(interface: &str, folder: &str) -> String {
    format!(
        "interface={interface}\nbind-interfaces\nport=0\nuser=root\ndhcp-authoritative\nno-resolv\nno-hosts\n\
         dhcp-range=192.168.4.50,192.168.4.150,255.255.255.0,12h\ndhcp-option=3\ndhcp-option=6\n\
         dhcp-leasefile={folder}/dnsmasq.leases\npid-file={folder}/dnsmasq.pid\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The defaults with these changes.
    fn read_with(changes: &[(&str, &str)], login: Option<&str>) -> Result<Link, String> {
        let info = describe(Info::new("", ""));
        let setting = |key: &str| {
            let changed = changes
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, value)| *value);
            changed.unwrap_or_else(|| {
                let default = &info.settings.iter().find(|s| s.key == key).unwrap().default;
                Box::leak(default.clone().into_boxed_str())
            })
        };
        Link::read(setting, login.map(Into::into), || Ok("made-up-own".into()))
    }
    fn read(changes: &[(&str, &str)]) -> Result<Link, String> {
        read_with(changes, None)
    }
    fn why(changes: &[(&str, &str)]) -> String {
        read(changes).err().unwrap()
    }

    #[test]
    fn a_hotspot_on_2_4_by_default() {
        let Ok(Link::Hotspot {
            name,
            password,
            own: true,
            channel,
            country,
            ..
        }) = read(&[("channel_5g", "44")])
        else {
            panic!()
        };
        assert_eq!(
            (name.as_str(), password.as_str(), channel, country),
            ("Goggles", "made-up-own", 6, None)
        );
    }

    #[test]
    fn the_channel_is_only_automatic_on_2_4_and_when_chosen() {
        let is = |changes: &[(&str, &str)]| match read(changes) {
            Ok(Link::Hotspot {
                automatic, channel, ..
            }) => (automatic, channel),
            _ => panic!(),
        };
        let automatic = ("channel_choice", "Automatic");
        assert_eq!(is(&[]), (false, 6));
        assert_eq!(is(&[automatic, ("channel", "9")]), (true, 9));
        assert_eq!(is(&[automatic, ("hotspot_5g", "on")]), (false, 36));
        assert!(read(&[]) != read(&[automatic]), "it starts again");
    }

    #[test]
    fn whose_password_the_hotspot_has() {
        let has = |changes: &[(&str, &str)], login: Option<&str>| match read_with(changes, login) {
            Ok(Link::Hotspot { password, own, .. }) => (password, own),
            _ => panic!(),
        };
        let open = [("ap_open", "on")];
        assert_eq!(has(&[], Some("made-up-1")), ("made-up-1".into(), false));
        assert_eq!(has(&[], None), ("made-up-own".into(), true));
        assert_eq!(has(&open, Some("made-up-1")), (String::new(), false));
        assert_eq!(has(&open, None), (String::new(), false));
    }

    #[test]
    fn the_hotspot_has_the_goggles_name() {
        // what an earlier version had for the hotspot alone does not count
        for (typed, name) in [
            ("Mia's Goggles", "Mia's Goggles"),
            ("", "Goggles"),
            ("\u{1f600}\"Zo\u{eb}\"", "Zo\u{eb}"),
            (&"\u{fc}".repeat(30), &"\u{fc}".repeat(16)),
        ] {
            let link = read(&[("name", typed), ("ap_ssid", "Other")]);
            assert_eq!(link.ok().unwrap().title(), name);
        }
    }

    #[test]
    fn a_hotspot_on_5_has_a_country() {
        let five = |c| read(&[("hotspot_5g", "on"), ("channel_5g", "44"), ("country", c)]);
        for (typed, code) in [("de", "DE"), ("", "US")] {
            let Ok(Link::Hotspot {
                channel, country, ..
            }) = five(typed)
            else {
                panic!()
            };
            assert_eq!((channel, country.as_deref()), (44, Some(code)));
        }
        for bad in ["XX", "D", "DEU", "D ", " DE", "E A"] {
            assert!(five(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_and_passwords_that_cannot_be_used() {
        assert_eq!(why(&[("mode", "join")]), "SSID required");
        for bad in ["a\"b", "a\\b", "a\nb", "a\tb", &"é".repeat(17)] {
            assert!(check(bad, "").is_err(), "{bad}");
        }
        assert!(check(&"é".repeat(16), "").is_ok());
        for bad in [
            "short",
            "pass\"word",
            "pass\\word",
            "passwörd",
            "pass\nword",
            &"a".repeat(64),
        ] {
            assert!(check("Home", bad).is_err(), "{bad}");
        }
        assert!(check("Home", &"a".repeat(63)).is_ok());
    }

    #[test]
    fn only_what_the_link_uses_makes_it_another_one() {
        let joined = [("mode", "join"), ("ssid", "Home")];
        let with = |more: (&'static str, &'static str)| read(&[joined[0], joined[1], more]);
        assert!(
            read(&joined) == with(("channel", "7"))
                && read(&joined) != with(("band", "2.4 + 5 GHz"))
        );
        assert!(read(&[]) == read(&[("country", "DE")]) && read(&[]) != read(&[("channel", "7")]));
    }

    #[test]
    fn hostapd_file() {
        let text = hostapd("wlan0", "/run/sockets", "My net", "secret12", 6, None);
        assert_eq!(
            text,
            "interface=wlan0\ndriver=nl80211\nctrl_interface=/run/sockets\nssid=My net\nhw_mode=g\nchannel=6\n\
             ieee80211n=1\nwmm_enabled=1\nauth_algs=1\n\
             wpa=2\nwpa_key_mgmt=WPA-PSK\nrsn_pairwise=CCMP\nwpa_passphrase=secret12\n"
        );
        let five = hostapd("wlan0", "/s", "n", "", 36, Some("DE"));
        assert!(
            five.contains("hw_mode=a\nchannel=36\ncountry_code=DE\nieee80211d=1\n")
                && !five.contains("wpa")
        );
    }

    fn one(slot: usize, name: &str, password: &str, band: Band) -> Known {
        Known {
            slot,
            name: name.into(),
            password: password.into(),
            band,
        }
    }

    #[test]
    fn wpa_supplicant_file() {
        let low = "2412 2417 2422 2427 2432 2437 2442 2447 2452 2457 2462 2467 2472";
        assert_eq!(
            wpa_supplicant("/s", &[one(1, "Home", "secret12", Band::Two4)], None, false),
            format!(
                "ctrl_interface=/s\nupdate_config=0\np2p_disabled=1\nap_scan=1\nfreq_list={low}\n\
                 network={{\nssid=\"Home\"\nscan_ssid=1\npriority=1\nscan_freq={low}\nfreq_list={low}\n\
                 bgscan=\"\"\nkey_mgmt=WPA-PSK\npsk=\"secret12\"\n}}\n"
            )
        );
        let open = wpa_supplicant("/s", &[one(1, "Home", "", Band::Both)], None, false);
        assert!(open.contains("key_mgmt=NONE\n}") && !open.contains("psk"));
        // each list ends below the video
        assert_eq!(open.matches(" 5180 ").count(), 3);
        assert_eq!(open.matches(" 5700\n").count(), 3);
    }

    #[test]
    fn wpa_supplicant_file_during_video() {
        let all = [
            one(1, "Home", "", Band::Both),
            one(2, "Barn", "", Band::Both),
        ];
        let text = wpa_supplicant("/s", &all, None, true);
        let (all, blocks) = text.split_once("network=").unwrap();
        assert!(all.ends_with(" 5700\n"), "it may go back later");
        assert!(!blocks.contains(" 5"));
        assert_eq!(blocks.matches("\nfreq_list=2412 ").count(), 2);
    }

    #[test]
    fn wpa_supplicant_file_of_several() {
        let barn = one(2, "Barn", "made-up-2", Band::Two4);
        let attic = one(1, "Attic", "made-up-1", Band::Two4);
        let text = wpa_supplicant("/s", &[barn.clone(), attic.clone()], None, false);
        let (_, blocks) = text.split_once("network=").unwrap();
        let (first, second) = blocks.split_once("network=").unwrap();
        assert!(first.contains("\"Barn\"\nscan_ssid=1\npriority=2\n"));
        assert!(second.contains("\"Attic\"\nscan_ssid=1\npriority=1\n"));
        assert!(!text.contains(" 5") && second.contains("made-up-1"));
        let now = wpa_supplicant("/s", &[barn, attic], Some(1), false);
        assert!(now.contains("\"Barn\"\nscan_ssid=1\npriority=2\n"));
        assert!(now.contains("\"Attic\"\nscan_ssid=1\npriority=3\n"));
    }

    #[test]
    fn another_network_does_not_end_the_connection() {
        let home = [("mode", "join"), ("ssid", "Home"), ("psk", "secret12")];
        let with = |more: &[(&str, &str)]| read(&[&home[..], more].concat()).ok().unwrap();
        let now = with(&[]);
        assert!(now.stays(&with(&[("ssid_2", "Barn")]), "Home"));
        assert!(!now.stays(&with(&[("ssid_2", "Barn")]), ""));
        let moved = [
            ("ssid", "Barn"),
            ("psk", ""),
            ("ssid_2", "Home"),
            ("psk_2", "secret12"),
        ];
        assert!(now.stays(&read(&[&home[..1], &moved].concat()).ok().unwrap(), "Home"));
        assert!(
            !now.stays(&read(&home[..2]).ok().unwrap(), "Home"),
            "its password"
        );
        assert!(!now.stays(&read(&[]).ok().unwrap(), "Home"), "a hotspot");
    }

    #[test]
    fn dnsmasq_file() {
        let text = dnsmasq("wlan0", "/run/network");
        assert!(
            text.contains("interface=wlan0\nbind-interfaces\nport=0\n")
                && text.contains("dhcp-option=3\ndhcp-option=6\n")
        );
        assert!(text.contains("pid-file=/run/network/dnsmasq.pid\n"));
    }
}
