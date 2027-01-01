//! Who watches, and who is connected, for a guest of a trusted network: how many and what, but nobody's address. It is taken out of each
//! page before a browser gets it, whatever service or part has said it. The goggles' own addresses stay: the page was opened with one.

use std::borrow::Cow;
use std::net::Ipv4Addr;

use super::{is_address, HIDDEN};
use crate::home::Home;
use crate::rows::Page;
use crate::services::{Service, BROWSER, FOLDER, NETWORK, PC};

/// The rows with the goggles' address: of the PC program the others are the PC's, and of the web page the viewers'
const OWN: &str = "address";

fn is_part(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '.' || c == ':'
}

/// The address in a word, without its port and the end of a sentence. The short kind may stand at the end of the long one: ::ffff:192.0.2.1
fn address(word: &str) -> Option<&str> {
    let bare = word.trim_end_matches(['.', ':']);
    let short = bare.split(':').find(|part| part.parse::<Ipv4Addr>().is_ok());
    short.or_else(|| (bare.contains(':') && is_address(bare)).then_some(bare))
}

fn addresses(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c| !is_part(c)).filter_map(address)
}

/// Where the goggles are, as those services say it that tell it to others. What clients they have none of them says there
fn own<'h>(h: &'h Home) -> Vec<&'h str> {
    let said = |s: &Service| [BROWSER, FOLDER, NETWORK].contains(&&*s.id);
    let row = |s: &Service, id: &str| s.id == FOLDER || [BROWSER, PC].contains(&&*s.id) && id.starts_with(OWN);
    let services = || h.services.list.iter();
    let lines = services().filter(|s| said(s)).flat_map(|s| [&s.text, &s.detail]);
    let rows = services().flat_map(|s| s.rows.iter().filter(move |r| row(s, &r.id)).map(|r| &r.value));
    lines.chain(rows).flat_map(|text| addresses(text)).collect()
}

/// `None`: there is none in it
fn without(text: &str, own: &[&str]) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let mut is_other = false;
    while let Some(start) = rest.find(is_part) {
        let end = rest[start..].find(|c| !is_part(c)).map_or(rest.len(), |n| start + n);
        let word = &rest[start..end];
        out.push_str(&rest[..start]);
        match address(word).filter(|a| !own.contains(a)) {
            Some(a) => {
                is_other = true;
                out.push_str(&word.replacen(a, HIDDEN, 1));
            }
            None => out.push_str(word),
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    is_other.then(|| tidy(&out))
}

/// "[…], H.264" is "H.264", and "PC […]" is "PC": where nothing else is said of it, there is nothing to say
fn tidy(text: &str) -> String {
    let parts = text.split(", ").filter(|part| *part != HIDDEN);
    parts.map(|part| if part.strip_prefix("PC ") == Some(HIDDEN) { "PC" } else { part }).collect::<Vec<_>>().join(", ")
}

/// What is said beside the page, such as the goggles' last notice
pub(super) fn said<'t>(h: &Home, text: &'t str) -> Cow<'t, str> {
    let hidden = if h.is_guest { without(text, &own(h)) } else { None };
    hidden.map_or(Cow::Borrowed(text), Cow::Owned)
}

/// Everybody's address but the goggles' own
pub(super) fn hide(h: &Home, page: &mut Page) {
    if !h.is_guest {
        return;
    }
    let own = own(h);
    let rows = page.rows.iter_mut().flat_map(|r| r.label.iter_mut().chain([&mut r.help, &mut r.state, &mut r.value]));
    for text in [&mut page.title, &mut page.note].into_iter().chain(rows) {
        if let Some(hidden) = without(text, &own) {
            *text = hidden.into();
        }
    }
}

#[cfg(test)]
#[path = "viewers_tests.rs"]
mod tests;
