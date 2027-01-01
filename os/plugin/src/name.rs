//! The goggles' name, the same wherever others see them: AirPlay, the share, the hotspot. The user sets it once, in the
//! Network plugin; the others get it with [`crate::Network`].

/// When the user chose none.
pub const NAME: &str = "Goggles";
/// Of letters. A hotspot's name may have 32 bytes, and letters with accents take more than one.
pub const NAME_MAX: usize = 20;
const BYTES_MAX: usize = 32;
/// The shortest limit of all that take it: a computer's name in a Windows network.
const HOST_MAX: usize = 15;

/// What the user typed, as it can be used everywhere: letters and digits of any language, spaces and `-'._`, 1 to
/// [`NAME_MAX`]. Everything else is left out. Nothing left: [`NAME`].
pub fn clean(typed: &str) -> String {
    let fits = |c: &char| c.is_alphanumeric() || " -'._".contains(*c);
    let kept: String = typed.chars().filter(fits).collect();
    let words = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut name = String::new();
    for c in words.chars().take(NAME_MAX) {
        if name.len() + c.len_utf8() > BYTES_MAX {
            break;
        }
        name.push(c);
    }
    match name.trim_end() {
        "" => NAME.into(),
        name => name.into(),
    }
}

/// `goggles.local` is the web page over the USB cable, on each computer the goggles that it is plugged into. No goggles have this name in a
/// network: [`host`] never makes it.
pub const USB: &str = "goggles";
/// Behind it when nothing is known that only these goggles have.
const NO_MARK: &str = "wifi";

/// For `<host>.local`: small letters, digits and hyphens. Letters lose their accents. `own`: something that only these goggles have, in letters and
/// digits. It goes behind the name that all goggles begin with, also when the user typed that one: two of them do not get the same, and
/// none the one for USB.
pub fn host(name: &str, own: &str) -> String {
    let small = name.chars().flat_map(char::to_lowercase);
    let all: String = small.filter(|c| !is_mark(*c)).map(plain).collect();
    let parts: Vec<&str> = all.split('-').filter(|p| !p.is_empty()).collect();
    let mut host = parts.join("-");
    if host.is_empty() {
        host = USB.into();
    }
    if host == USB {
        let mark = if own.is_empty() { NO_MARK } else { own };
        host = format!("{host}-{mark}");
    }
    host.truncate(HOST_MAX);
    host.trim_end_matches('-').into()
}

/// When another one has it already: `mia-2`. As short as every host.
pub fn numbered(host: &str, number: u32) -> String {
    if number < 2 {
        return host.into();
    }
    let end = format!("-{number}");
    let room = HOST_MAX.saturating_sub(end.len());
    let start: String = host.chars().take(room).collect();
    format!("{}{end}", start.trim_end_matches('-'))
}

/// What is shown to the user. `names` and `device`: as in [`crate::Network`]. The device's own is nothing to remember: only when
/// there is no other one.
pub fn addresses(names: &[String], device: &str) -> Vec<String> {
    let easy = names.iter().filter(|n| *n != device);
    let easy: Vec<_> = easy.map(|n| format!("{n}.local")).collect();
    if easy.is_empty() {
        return names.iter().map(|n| format!("{n}.local")).collect();
    }
    easy
}

/// An accent that is a letter of its own, behind the one that it belongs to.
fn is_mark(c: char) -> bool {
    ('\u{300}'..='\u{36f}').contains(&c)
}

/// Of a small letter.
fn plain(c: char) -> &'static str {
    const ALL: &str = "abcdefghijklmnopqrstuvwxyz0123456789";
    if let Some(at) = ALL.find(c) {
        return &ALL[at..=at];
    }
    match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ð' | 'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ŀ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ß' => "ss",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'þ' => "th",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => "-",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_fits_everywhere() {
        for (typed, name) in [
            ("", "Goggles"),
            ("  \"\\\n ", "Goggles"),
            ("Mia's  Goggles 3 ", "Mia's Goggles 3"),
            ("a\tb\"c\\d", "abcd"),
            ("Überflieger", "Überflieger"),
            ("abcdefghijklmnopqrstuvwxyz", "abcdefghijklmnopqrst"),
            ("abcdefghijklmnopqrs tuv", "abcdefghijklmnopqrs"),
        ] {
            assert_eq!(clean(typed), name, "{typed}");
        }
        assert_eq!(clean(&"é".repeat(30)).len(), BYTES_MAX);
    }

    #[test]
    fn a_host_is_plain() {
        for (name, own, is) in [
            ("Goggles", "4a1f", "goggles-4a1f"),
            // never the one for USB, also when nothing sets them apart
            ("Goggles", "", "goggles-wifi"),
            ("", "", "goggles-wifi"),
            ("Mia's Goggles 3", "4a1f", "mia-s-goggles-3"),
            ("Überflieger", "4a1f", "uberflieger"),
            ("Été à Nîmes", "", "ete-a-nimes"),
            ("E\u{301}te\u{301}", "", "ete"),
            ("Łódź Straße", "", "lodz-strasse"),
            ("İstanbul", "", "istanbul"),
            ("🚁 Mia 🚁", "4a1f", "mia"),
            ("🚁", "4a1f", "goggles-4a1f"),
            ("", "4a1f", "goggles-4a1f"),
            ("GOGGLES!", "4a1f", "goggles-4a1f"),
            ("goggles.local", "4a1f", "goggles-local"),
            ("空", "4a1f", "goggles-4a1f"),
            ("a very long name x", "", "a-very-long-nam"),
            ("abcdefghijklmn op", "", "abcdefghijklmn"),
        ] {
            assert_eq!(host(name, own), is, "{name}");
        }
    }

    #[test]
    fn what_the_user_reads() {
        let device = "goggles-4a1f";
        for (names, all) in [
            (&["mia", device][..], &["mia.local"][..]),
            (&["mia-2"], &["mia-2.local"]),
            (&[device], &["goggles-4a1f.local"]),
            (&[], &[]),
        ] {
            let names: Vec<_> = names.iter().map(|n| n.to_string()).collect();
            assert_eq!(addresses(&names, device), all);
        }
    }

    #[test]
    fn a_number_fits_too() {
        for (host, number, is) in [
            ("mia", 1, "mia"),
            ("mia", 2, "mia-2"),
            ("goggles-4a1f", 2, "goggles-4a1f-2"),
            ("a-very-long-nam", 2, "a-very-long-n-2"),
            ("abcdefghijkl-no", 9, "abcdefghijkl-9"),
        ] {
            assert_eq!(numbered(host, number), is);
            assert!(is.len() <= HOST_MAX);
        }
    }
}
