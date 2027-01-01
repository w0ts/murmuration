use super::*;
use crate::fleet::parse;

const LIST: &str = "craft=analog|R5|Kestrel 5\nown_name=KESTREL\ncraft=analog|R5|whoop\ncraft=analog|F4|twin a\nown_name=TWIN\ncraft=analog|E1|twin b\nown_name=TWIN\ncraft=fpvos|CH 15|Martin\nown_name=KESTREL\ncraft=none||mini\ncraft=analog|A1|alone\ncraft=analog|A2|named\nown_name=NAMED\n";

fn name(text: &str) -> Option<OwnName> {
    OwnName::new(text.as_bytes())
}

fn on(source: Source, channel: &str, tile: &str, heard: &str) -> Option<String> {
    let f = parse(LIST);
    let running = Craft { source, channel: channel.into(), name: tile.into(), ..Craft::default() };
    which(&f, &running, name(heard)).map(|i| f.crafts[i].name.clone())
}

fn analog(channel: &str, tile: &str, heard: &str) -> String {
    on(Source::Analog, channel, tile, heard).unwrap_or_default()
}

#[test]
fn the_craft_name_comes_first() {
    assert_eq!(analog("R5", "whoop", "KESTREL"), "Kestrel 5", "another tile was started");
    assert_eq!(analog("E8", "", "KESTREL"), "Kestrel 5", "on any channel");
    assert_eq!(on(Source::Fpvos, "CH 15", "", "KESTREL").as_deref(), Some("Martin"), "of the receiver that runs");
    assert_eq!(on(Source::Dji, "", "mini", ""), None);
}

#[test]
fn two_with_one_craft_name() {
    assert_eq!(analog("E1", "twin b", "TWIN"), "twin b", "the one whose tile was started");
    assert_eq!([analog("E1", "", "TWIN"), analog("E1", "whoop", "TWIN")], ["", ""], "else nobody knows");
}

#[test]
fn a_name_that_no_drone_has() {
    assert_eq!(analog("R5", "whoop", "NEW"), "whoop", "it has none in the list, so it may be that one");
    assert_eq!([analog("R5", "Kestrel 5", "NEW"), analog("A2", "", "NEW")], ["", ""], "that one is called otherwise");
}

#[test]
fn the_tile_and_never_the_channel() {
    assert_eq!(analog("R5", "Kestrel 5", ""), "Kestrel 5");
    assert_eq!(analog("E8", "Kestrel 5", ""), "Kestrel 5", "it was changed to another channel in flight");
    assert_eq!(analog("A1", "gone", ""), "", "its tile is no longer there");
    // a guest may be on it
    assert_eq!([analog("A1", "", ""), analog("A1", "", "GUEST"), analog("A2", "", "")], ["", "", ""], "the only one on that channel");
    assert_eq!([analog("R5", "", ""), analog("E8", "", "")], ["", ""], "two on that channel, and none");
}

#[test]
fn once_for_each_link() {
    let (a, b) = (name("A"), name("B"));
    let n = Named::begin(None).hears(None).hears(a);
    assert_eq!(n.name, a);
    assert_eq!(n.hears(b).hears(a).hears(b).name, a, "two that take turns");
    assert_eq!(n.hears(None).name, a, "silent, and still that one");
    assert_eq!(n.hears(None).hears(b).name, b);
    assert_eq!(Named::begin(a).hears(b).name, a, "it was heard before the start");
}

#[test]
fn whose_they_are() {
    let on = On { at: 0, name: "Kestrel 5".into(), has: [false, true, false], waits: false };
    assert_eq!(whose(Some(&on), Some(What::Picture)), "Kestrel 5");
    assert_eq!([whose(Some(&on), Some(What::Osd)), whose(Some(&on), None), whose(None, Some(What::Picture))], [ALL_DRONES; 3]);
}
