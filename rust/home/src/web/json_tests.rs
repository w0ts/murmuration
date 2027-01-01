//! What a browser gets is JSON, read as strictly as its `JSON.parse` does: one comma too many, and it shows "Goggles not responding".

use super::*;
use crate::list::reach_test::installed;

/// What is behind the value that `text` begins with. `None`: it begins with none
fn value(text: &str) -> Option<&str> {
    match text.chars().next()? {
        '{' => list(&text[1..], '}', |t| value(string(t)?.strip_prefix(':')?)),
        '[' => list(&text[1..], ']', value),
        '"' => string(text),
        _ => {
            let word = &text[..text.find([',', '}', ']']).unwrap_or(text.len())];
            let digits = word.strip_prefix('-').unwrap_or(word);
            let is_number = !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) && (digits == "0" || !digits.starts_with('0'));
            (is_number || ["true", "false", "null"].contains(&word)).then(|| &text[word.len()..])
        }
    }
}

fn list<'t>(text: &'t str, end: char, one: impl Fn(&'t str) -> Option<&'t str>) -> Option<&'t str> {
    if let Some(rest) = text.strip_prefix(end) {
        return Some(rest);
    }
    let mut rest = one(text)?;
    while let Some(next) = rest.strip_prefix(',') {
        rest = one(next)?;
    }
    rest.strip_prefix(end)
}

fn string(text: &str) -> Option<&str> {
    let text = text.strip_prefix('"')?;
    let mut all = text.char_indices();
    while let Some((i, c)) = all.next() {
        match c {
            '"' => return Some(&text[i + 1..]),
            '\\' => match all.next()?.1 {
                '"' | '\\' => {}
                'u' => (0..4).try_for_each(|_| all.next().filter(|(_, c)| c.is_ascii_hexdigit()).map(drop))?,
                _ => return None,
            },
            c if c < ' ' => return None,
            _ => {}
        }
    }
    None
}

pub(super) fn is_json(text: &str) -> bool {
    value(text) == Some("")
}

#[test]
fn it_is_strict() {
    for good in ["{}", "[]", r#"{"a":"","b":[1,-2,true],"c":{"d":"\"\\\u000a"}}"#] {
        assert!(is_json(good), "{good}");
    }
    for bad in ["", "{", r#"{"off":"",,"late":true}"#, r#"{"off":"",}"#, "[1,]", "[,1]", r#"{"a"}"#, "{}}", "[1 2]", "[007]", "\"\n\""] {
        assert!(!is_json(bad), "{bad}");
    }
}

#[test]
fn the_keys() {
    for why in ["", "Drone \"armed\"\n"] {
        for is_late in [false, true] {
            let said = show_keys(why, is_late, 1234);
            assert!(said.contains("\"at\":1234"), "{said}");
            assert!(is_json(&said), "{said}");
            assert_eq!((said.contains("\"late\":true"), said.contains("\"off\":\"\"")), (is_late, why.is_empty()), "{said}");
            let with = with_no(said.clone(), "Not \"pressed\"");
            assert!(is_json(&with) && with.starts_with(said.trim_end_matches('}')) && with.contains("\"no\":\"Not "), "{with}");
        }
    }
}

#[test]
fn every_page() {
    for h in [installed(), Home::default()] {
        for place in Place::LISTS {
            for at in 0..=h.parts.list.len() {
                let said = show(&h, May::Change, place, at, "Not \"now\"");
                assert!(is_json(&said), "{place:?} {at}: {said}");
            }
        }
        for more in [false, true] {
            assert!(is_json(&show_clips(&h, May::Change, "", more)));
        }
    }
}
