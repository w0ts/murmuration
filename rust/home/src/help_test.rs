//! The help at the foot of Settings: short, in one line, in the words of the rules (GOGGLES-RULES.md, "Names and texts on the goggles"),
//! and never what the row says already.

use std::path::Path;

use crate::fleet::Craft;
use crate::home::Home;
use crate::list::reach_test::{installed, walk};
use crate::osd_page;
use crate::osd_set::RECEIVERS;
use crate::rows::Row;

/// The line has 1260 pixels. A capital W, the widest letter, takes 24 of them, and a text's mean is 13: 62 letters always fit
const LETTERS: usize = 62;
const WORDS: usize = 8;
/// Behind some help stands when the change counts (settings::later)
const LATER: &str = "After restart";
const BANNED: [&str; 22] = [
    "you", "your", "it", "its", "here", "this", "that", "these", "one", "itself", "nobody", "everyone", "anyone", "somebody", "goes", "shown up", "makes",
    "lets", "please", "can", "is", "are",
];

fn wrong(name: &str, help: &str) -> Option<String> {
    let own = help.strip_suffix(LATER).map_or(help, |h| h.trim_end_matches(". "));
    let words: Vec<String> = own.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect();
    let banned = words.iter().find(|w| BANNED.contains(&&***w));
    let why = match () {
        () if own.chars().count() > LETTERS => "too long for the line".into(),
        () if words.len() > WORDS => format!("{} words", words.len()),
        () if banned.is_some() => format!("the word {:?}", banned?),
        () if own.ends_with('.') || own.contains('!') => "a sentence".into(),
        () if !own.is_empty() && own.eq_ignore_ascii_case(name) => "says the name again".into(),
        () => return None,
    };
    Some(format!("{name}: {help:?}: {why}"))
}

fn assert_good(all: &[(String, String)]) {
    let bad: Vec<_> = all.iter().filter_map(|(name, help)| wrong(name, help)).collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

fn said(rows: &[Row]) -> Vec<(String, String)> {
    rows.iter().map(|r| (r.label.as_deref().unwrap_or_default().to_owned(), r.help.to_string())).collect()
}

/// Each `"help": "..."` or `.help("...")` of a file, below the last name
fn in_file(file: &Path) -> Vec<(String, String)> {
    let text = std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    let text = text.split("#[cfg(test)]").next().unwrap_or_default();
    let quoted = |l: &str, from: &str| l.split_once(from)?.1.split_once('"').map(|(said, _)| said.to_owned());
    let mut name = String::new();
    let mut all = Vec::new();
    for l in text.lines() {
        name = quoted(l, "\"label\": \"").or_else(|| quoted(l, "\"name\": \"")).unwrap_or(name);
        all.extend(["\"help\": \"", ".help(\"", "help: \""].into_iter().find_map(|from| quoted(l, from)).map(|help| (name.clone(), help)));
    }
    all
}

#[test]
fn every_page_of_settings() {
    let h = installed();
    let mut all = Vec::new();
    walk(&h, |_, row, _| all.extend(said(std::slice::from_ref(row))));
    for at in 0..=RECEIVERS.len() {
        all.extend(said(&osd_page::page(&h, at).rows));
    }
    for page in [crate::adding::page(&h), crate::aircraft::add(&h), crate::adding::current(&Home { draft: Some(Craft::default()), ..installed() })] {
        all.extend(said(&page.rows));
    }
    assert!(all.iter().filter(|(_, help)| !help.is_empty()).count() > 60, "the settings file has the help");
    assert_good(&all);
}

/// Also what is off in the simulator, and what a computer or another plugin sees
#[test]
fn every_manifest_and_service() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mods = [
        "mods/home",
        "mods/realview_wide",
        "mods/aircraft_list",
        "mods/update_blocker",
        "forks/analog",
        "forks/fpvos",
        "forks/tinkerglass/device/core/display",
    ];
    let mut files: Vec<_> = mods.iter().map(|m| root.join(m).join("mod.json")).collect();
    files.push(root.join("mods/home/sim/services.json"));
    for plugin in std::fs::read_dir(root.join("os/plugins")).unwrap() {
        let sources = std::fs::read_dir(plugin.unwrap().path().join("src")).into_iter().flatten().map(|f| f.unwrap().path());
        files.extend(sources.filter(|f| f.extension().is_some_and(|e| e == "rs") && !f.to_string_lossy().contains("test")));
    }
    let mut all: Vec<_> = files.iter().flat_map(|f| in_file(f)).collect();
    // those of HDZero without a row (settings::LEFT_OUT) are explained longer, on its own page
    let h = installed();
    let p = h.parts.find("open_ofdm").unwrap();
    all.extend(p.fields.iter().filter(|f| !crate::settings::is_left_out(p, f)).map(|f| (f.label.clone(), f.help.clone())));
    assert!(all.len() > 90, "{}", all.len());
    // the picture that a computer sends, and not a setting
    all.retain(|(_, help)| !help.starts_with("DJI menus, no drone connected"));
    assert_good(&all);
}

#[test]
fn a_bad_one_is_found() {
    let h = Home::default();
    assert_eq!(said(&crate::group::page(&h, crate::settings::Group::Sound).rows), []);
    for (name, help) in [("Video", "Turns the picture on so you can see it"), ("Blur", "blur"), ("Bandwidth", "Less range."), ("A", "a b c d e f g h i")] {
        assert!(wrong(name, help).is_some(), "{help}");
    }
    assert_eq!(wrong("Bandwidth", "Lower latency, less range. After restart"), None);
}
