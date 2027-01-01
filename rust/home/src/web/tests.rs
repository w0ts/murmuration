use super::json_tests::is_json;
use super::*;
use crate::field::{tests::choice, Field, Kind};
use crate::home::Nav;
use crate::list::reach_test::installed;
use crate::logs::parse as parse_log;
use crate::movie::{Movie, State};
use crate::parts::tests::{part, parts};
use crate::parts::{Part, UPDATE_BLOCKER};
use crate::recordings::Card;
use crate::services::{Login, Phase, Service, ServiceRow, Services, Tone};

use crate::testing::Folder;
use crate::tile;

const SECRET: &str = "made-up-secret";

fn field(kind: Kind, key: &str, value: &str) -> Field {
    Field { kind, key: key.into(), label: key.into(), value: value.into(), live: true, ..Field::default() }
}

pub(super) fn of_core(id: &str, fields: Vec<Field>, rows: &[(&str, &str, &str)]) -> Service {
    let row =
        |(id, label, value): &(&str, &str, &str)| ServiceRow { id: (*id).into(), label: (*label).into(), value: (*value).into(), ..ServiceRow::default() };
    Service { id: id.into(), name: id.into(), phase: Phase::On, power_on: Some(true), fields, rows: rows.iter().map(row).collect(), ..Service::default() }
}

pub(super) fn number(key: &str, now: i32) -> Field {
    Field { max: 100, step: 10, unit: "%".into(), ..field(Kind::Number, key, &now.to_string()) }
}

/// 0 network, 1 airdrop, 2 airplay, 3 betaflight
pub(super) fn home() -> Home<'static> {
    let network = of_core(
        "network",
        vec![field(Kind::Text, "name", "attic"), field(Kind::Text, "ssid_2", "Zed Net"), field(Kind::Secret, "psk_2", "set")],
        &[("password", "Password", SECRET), ("use-2", "2  Zed Net", "Known"), ("signal", "Signal", "-50 dBm")],
    );
    let list = vec![
        network,
        of_core("airdrop", vec![], &[]),
        of_core("airplay", vec![], &[("forget", "Forget", "")]),
        of_core("betaflight", vec![], &[("yes", "Yes", "")]),
    ];
    let login = Some(Login { user: "mia".into(), has_password: true });
    Home {
        parts: parts(vec![
            part("home", vec![choice("sound", "Wood", &["Wood", "Tick"]), number("panel_shade", 80)]),
            part("analog", vec![choice("picture_shape", "4:3", &["4:3", "16:9"])]),
        ]),
        services: Services { list, login, seen: true, there: true },
        ..Home::default()
    }
}

pub(super) fn row<'a>(p: &'a Page, label: &str) -> &'a Row<'a> {
    p.rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}"))
}

/// What was on the goggles only is on the web page, too
#[test]
fn nothing_is_for_the_goggles_only() {
    fn walk(folder: &std::path::Path, found: &mut Vec<String>, files: &mut usize) {
        for file in std::fs::read_dir(folder).unwrap().map(|f| f.unwrap().path()) {
            if file.is_dir() {
                if !["target", "node_modules"].iter().any(|n| file.ends_with(n)) {
                    walk(&file, found, files);
                }
                continue;
            }
            *files += 1;
            let text = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).to_lowercase();
            if text.contains(&["on goggles", "only"].join(" ")) {
                found.push(file.display().to_string());
            }
        }
    }
    let (mut found, mut files) = (vec![], 0);
    let top = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    ["rust", "os/plugins", "mods/home"].iter().for_each(|f| walk(&top.join(f), &mut found, &mut files));
    assert!(files > 200 && found.is_empty(), "{files}: {found:?}");
}

/// To somebody that has not logged in
fn show(h: &Home, place: Place, at: usize, said: &str) -> String {
    super::show(h, May::Change, place, at, said)
}

/// "Remote control" of the web page
pub(super) fn with_remote<'h>(mut h: Home<'h>, on: &str) -> Home<'h> {
    let page = of_core("airdrop", vec![field(Kind::Switch, "remote", on)], &[]);
    match h.services.list.iter().position(|s| s.id == "airdrop") {
        Some(i) => h.services.list[i] = page,
        None => h.services.list.push(page),
    }
    h
}

/// The same press as the browser asks for it
fn ask(h: &Home, may: May, place: Place, at: usize, label: &str, key: Key) -> Result<Vec<Wish>, &'static str> {
    let page = page(h, place, at);
    let r = row(&page, label);
    wishes(h, may, place, at, Seen { id: r.id, label, value: &r.value, mark: pages::mark(h, place, at) }, key)
}

/// Each file of its own: whoever takes the video does not get the place with it unasked
#[test]
fn a_recording_comes_with_its_sound_and_its_subtitles() {
    let folder = Folder::new("web-files");
    let card = folder.path("");
    let all = ["2026-12-28 20-14 Whoop.MOV", "2026-12-28 20-14 Whoop.WAV", "2026-12-28 20-14 Whoop.srt", "OFDM_0006.cells", "OFDM_0006.wav", "OFDM_0006.srt"];
    all.iter().for_each(|f| std::fs::write(card.join(f), b"x").unwrap());
    let of = |name: &str, parts| files(&card, &Clip { name: name.into(), when: 0, bytes: 1, parts });
    assert_eq!(of(all[0], 0), all[..3].iter().map(Path::new).collect::<Vec<_>>());
    assert_eq!(of(all[3], 1), [Path::new(all[3]), Path::new(all[5])], "what is called like a lossless one is not its sound");
}

/// All of them, day by day, as the goggles show them
#[test]
fn the_recordings_are_those_of_the_gallery() {
    let folder = Folder::new("web-clips");
    let dir = folder.path("");
    let day = 86_400;
    let now = 1_782_000_000;
    let clip = |name: &str, ago: i64, parts| Clip { name: name.into(), when: now - ago * day, bytes: 310_000_000, parts };
    let clips = [
        clip("100MEDIA/DJI_0009.MOV", 0, 0),
        clip("OpenOFDM/OFDM_0006.cells", 1, 2),
        clip("100MEDIA/a b#.MOV", 1, 0),
        clip("100MEDIA/DJI_0002.MOV", 70, 0),
        clip("100MEDIA/DJI_0001.MOV", 71, 0),
    ];
    let good = Movie { state: State::Good, ms: 65_000, ..Movie::default() };
    let movies = [good.clone(), good, Movie { state: State::Broken, ..Movie::default() }, Movie::default(), Movie::default()];
    let small = previews::file(&dir, &clips[0]);
    std::fs::write(&small, b"x").unwrap();
    let card = Card { folder: Path::new("/card/DCIM"), clips: &clips, total: 5, movies: &movies, previews: &dir, ..Card::default() };
    let h = Home { card, wall: now, ..Home::default() };
    let (said, g) = (show_clips(&h, May::Change, "", true), Gallery::new(&clips, now));
    assert!(is_json(&said), "{said}");
    // nothing but what the gallery says, and all of it, in its order
    let mut rest = &*said;
    let mut next = |wanted: String| rest = rest.split_once(&wanted).unwrap_or_else(|| panic!("no {wanted} in {rest}")).1;
    for group in &g.groups {
        group.month.iter().for_each(|m| next(format!("\"month\":\"{m}\"")));
        group.day.iter().for_each(|d| next(format!("\"day\":\"{d}\"")));
        for i in group.clips.clone() {
            next(format!("{{\"who\":\"{}\",\"time\":\"{}\"", gallery::who(&h, i), g.time(i)));
            gallery::length(&h, i).into_iter().for_each(|(long, plays)| next(format!("\"{}\":\"{long}\"", if plays { "long" } else { "bad" })));
        }
    }
    assert_eq!((said.matches("\"who\"").count(), said.matches("\"month\"").count()), (clips.len(), g.groups.iter().filter(|g| g.month.is_some()).count()));
    // Auto-record above them: Settings' row, and the page where it is to be pressed
    let above = format!("\"at\":\"{}/2\",\"rows\":[{{\"id\":20,\"label\":\"Auto-record, all receivers\",\"value\":\"Off\",\"turn\":1}}]", Place::Group as i32);
    assert!(said.starts_with(&format!("{{\"note\":\"5 on the card\",{above},\"beside\":true,\"more\":true,")), "{said}");
    assert!(ask(&h, May::Change, Place::Group, 2, "Auto-record, all receivers", Key::Right).is_ok());
    assert!(said.contains(&format!("\"picture\":\"{}\"", small.file_stem().unwrap().to_str().unwrap())) && said.matches("\"picture\"").count() == 1);
    assert!(said.contains("[\"OpenOFDM/OFDM_0006.cells\",\"OpenOFDM/OFDM_0006_2.cells\"]") && said.contains("[\"100MEDIA/a%20b%23.MOV\"]"), "{said}");
    // a lossless one, and one that was cut off
    assert!(
        said.matches("\"why\"").count() == 2
            && said.contains("\"why\":\"Lossless: export as MP4 first\"")
            && said.contains("\"why\":\"Incomplete or not a video\""),
        "{said}"
    );
    assert!(show_clips(&Home::default(), May::Change, "", false).contains("\"days\":[]"));
}

/// With the recordings comes how to get at the same folder from this computer, and where to switch it on
#[test]
fn the_recordings_say_where_the_shared_folder_is() {
    let mut h = home();
    assert!(!show_clips(&h, May::Change, "", false).contains("\"folder\""), "one that is not there");
    let folder =
        Service { name: "SMB share".into(), help: "For computers".into(), ..of_core("smbshare", vec![], &[("mac", "Mac", "smb://192.168.1.7/Goggles")]) };
    h.services.list.push(folder);
    let go = format!("{}/4", Place::Service as i32);
    let mut said = |phase, tone, text: &str, detail: &str, has_address: bool| {
        let s = &mut h.services.list[4];
        (s.phase, s.tone, s.text, s.detail) = (phase, tone, text.into(), detail.into());
        if !has_address {
            s.rows.clear();
        }
        let all = show_clips(&h, May::Change, "", false);
        assert!(is_json(&all), "{all}");
        all.split_once("\"folder\":{").unwrap().1.split_once('}').unwrap().0.to_owned()
    };
    let is = |share: &str, value: &str, help: &str| {
        format!("\"name\":\"SMB share\",\"share\":\"{share}\",\"value\":\"{value}\",\"help\":\"{help}\",\"go\":\"{go}\"")
    };
    assert_eq!(said(Phase::On, Tone::Good, "On", "smb://192.168.1.7", true), is("Goggles", "On", "smb://192.168.1.7"));
    assert_eq!(said(Phase::Off, Tone::Good, "", "", true), is("", "Off", ""));
    assert_eq!(said(Phase::On, Tone::Quiet, "Paused", "Drone armed", false), is("", "Paused", "Drone armed"));
}

#[test]
fn a_request() {
    let (part, system) = (Place::Part as i32, Place::System as i32);
    let press = Seen { id: 7, label: "a", value: "b", mark: None };
    let what = |word| What::Press { place: Place::Part, at: 2, seen: press, key: Key::Left, word };
    assert_eq!(parse(&format!("change\nleft\n{part}\n2\n7\na\nb\nw")), Some(Request { may: May::Change, is_guest: false, what: what("w") }));
    assert_eq!(parse(&format!("change\nleft\n{part}\n2\n7\na\nb\nw\n")), None);
    let what = what("");
    assert_eq!(parse(&format!("change\nleft\n{part}\n2\n7\na\nb")), Some(Request { may: May::Change, is_guest: false, what }));
    let what = What::Type { place: Place::System, at: 0, seen: press, text: "" };
    assert_eq!(parse(&format!("sure\ntype\n{system}\n0\n7\na\nb\n")), Some(Request { may: May::Sure, is_guest: false, what }));
    assert_eq!(parse("read\nlog\n1\n2\nhome").unwrap().what, What::Log(LogView { file: 1, level: Level::Error, who: "home".into() }));
    assert_eq!(parse("read\nfirst").unwrap().what, What::Page(None));
    assert_eq!(parse(&format!("read\npage\n{system}\n0")).unwrap().what, What::Page(Some((Place::System, 0))));
    let receivers = format!("read\npage\n{}\n0", Place::Receivers as i32);
    assert_eq!((parse("read\npage\n41\n0"), Place::General as i32), (parse(&receivers), 42), "the addresses from before still lead there");
    assert_eq!(parse("read\npage\n5\n0").unwrap().what, What::Page(Some((Place::New, 0))));
    assert_eq!(parse("read\npage\n0\n0").unwrap().what, What::Page(Some((Place::Home, 0))), "My drones");
    let closed = [Place::Logs, Place::Log, Place::RadioKey, Place::Clips, Place::Name, Place::Live].map(|p| format!("read\npage\n{}\n0", p as i32));
    let marked = Seen { mark: Some(0xab12), ..press };
    let what = What::Press { place: Place::Part, at: 2, seen: marked, key: Key::Left, word: "" };
    assert_eq!(parse(&format!("proven\nleft\n{part}\n2.ab12\n7\na\nb")), Some(Request { may: May::Proven, is_guest: false, what }));
    assert_eq!(parse("read\nclips").unwrap().what, What::Clips);
    let wrong = [
        "",
        "read\nclips\n1",
        &format!("change\nleft\n{part}\n2.x\n7\na\nb"),
        &format!("change\nleft\n{part}\n2.\n7\na\nb"),
        "read\npage\n999\n0",
        "read\nfirst\n1",
        "read\nlog\n0\n3\n",
        &format!("all\npage\n{system}\n0"),
        &format!("read\npage\n{system}\n-1"),
        &format!("change\nback\n{part}\n2\n7\na\nb"),
        &format!("sure\ntype\n{system}\n0\n7\na\nb\nc\nd"),
    ];
    for bad in closed.iter().map(|c| &**c).chain(wrong) {
        assert_eq!(parse(bad), None, "{bad:?}");
    }
}

#[test]
fn a_setting_as_on_the_goggles() {
    let h = home();
    let to = |v: &str| Ok(vec![Wish::Set(0, vec![("sound".into(), v.into())])]);
    assert_eq!(ask(&h, May::Change, Place::Group, 1, "Button sounds", Key::Right), to("Tick"));
    assert_eq!(ask(&h, May::Read, Place::Group, 1, "Button sounds", Key::Right), Err("Not now"));
    let id = row(&page(&h, Place::Group, 1), "Button sounds").id;
    let old = Seen { id, label: "Button sounds", value: "Off", mark: None };
    assert_eq!(wishes(&h, May::Change, Place::Group, 1, old, Key::Right), Err(CHANGED));
}

/// Whatever number there is, with whatever part or service, has a slider there and takes any of its steps
#[test]
fn every_number_slides() {
    let mut h = home();
    h.services.list.push(of_core("newcomer", vec![number("speed", 40)], &[]));
    h.parts.list[1].fields.push(number("gain", 100));
    let slide = |h: &Home, may, place, at, label: &str, to| {
        let page = page(h, place, at);
        let r = row(&page, label);
        slid(h, may, place, at, Seen { id: r.id, label, value: &r.value, mark: None }, to)
    };
    let display = Place::Group;
    let seen = show(&h, display, 0, "");
    assert!(seen.contains("\"label\":\"Panel darkness\"") && seen.contains("\"turn\":1,\"now\":80,\"min\":0,\"max\":100,\"step\":10"), "{seen}");
    assert_eq!(slide(&h, May::Change, display, 0, "Panel darkness", 20), Ok(vec![Wish::Set(0, vec![("panel_shade".into(), "20".into())])]));
    // from an end, too
    assert_eq!(slide(&h, May::Change, Place::Part, 1, "gain", 0), Ok(vec![Wish::Set(1, vec![("gain".into(), "0".into())])]));
    // what the picture has beside its settings: the camera's set, and a look of the user's own
    let tone = slide(&h, May::Change, Place::Part, 1, "Contrast", -7).unwrap();
    assert!(matches!(&tone[..], [Wish::Tones(t)] if t.now() == [0, -7, 0]), "{tone:?}");
    h.parts.list.push(part("open_ofdm", vec![choice("look", "Vivid", &["Vivid", "Custom"])]));
    let look = slide(&h, May::Change, Place::Part, 2, "Saturation", 40).unwrap();
    assert!(matches!(&look[..], [Wish::OwnLook(l), Wish::Set(2, _)] if l.0 == [0, 110, 40, 100, 0]), "{look:?}");
    let asked = slide(&h, May::Change, Place::Service, 4, "speed", 90).unwrap();
    assert!(matches!(&asked[..], [Wish::Ask { what: "set", a, b, .. }] if a == "speed" && b == "90"), "{asked:?}");
    for wrong in [-10, 110, 25, i32::MAX, i32::MIN] {
        assert_eq!(slide(&h, May::Change, display, 0, "Panel darkness", wrong), Err("Not in range"));
    }
    assert_eq!(slide(&h, May::Read, display, 0, "Panel darkness", 20), Err("Not now"));
    assert_eq!(slide(&h, May::Change, Place::Group, 1, "Button sounds", 1), Err(CHANGED), "no number");
    let id = row(&page(&h, display, 0), "Panel darkness").id;
    assert_eq!(slid(&h, May::Change, display, 0, Seen { id, label: "Panel darkness", value: "10%", mark: None }, 20), Err(CHANGED));
    let text = format!("change\nslide\n{}\n0\n7\na\n80%\n", display as i32);
    let seen = Seen { id: 7, label: "a", value: "80%", mark: None };
    assert_eq!(parse(&format!("{text}20")), Some(Request { may: May::Change, is_guest: false, what: What::Slide { place: display, at: 0, seen, to: 20 } }));
    assert_eq!([parse(&format!("{text}20\n")), parse(&format!("{text}x")), parse(text.trim_end())], [None, None, None]);
}

/// Auto-start of ELRS Backpack: free to who is logged in
#[test]
fn what_the_goggles_buttons_do() {
    let list = |h: &mut Home| h.services.list.push(of_core("backpack", vec![field(Kind::Text, "bind_phrase", "")], &[]));
    let mut h = home();
    list(&mut h);
    let all = [
        (Place::Power, 0, "Restart"),
        (Place::Power, 0, "Power off"),
        (Place::Service, 2, "Forget"),
        (Place::Service, 3, "Yes"),
        (Place::Service, 3, "betaflight"),
        (Place::Service, 4, "Auto-start"),
        (Place::Service, 4, "bind_phrase"),
        (Place::Service, 4, "Pair radio"),
    ];
    let (h, off) = (with_remote(h, "on"), {
        let mut h = home();
        list(&mut h);
        with_remote(h, "off")
    });
    let mut guest = with_remote(home(), "on");
    list(&mut guest);
    guest.is_guest = true;
    for (place, at, label) in all {
        let done = ask(&h, May::Sure, place, at, label, Key::Ok);
        assert_eq!(ask(&h, May::Change, place, at, label, Key::Ok), Err("Password required"), "{label}");
        for (may, why) in [(May::Change, LOG_IN), (May::Sure, LOG_IN), (May::Kept, "Password required")] {
            assert_eq!(ask(&guest, may, place, at, label, Key::Ok), Err(why), "{label}: {may:?}");
        }
        assert_eq!(ask(&guest, May::Proven, place, at, label, Key::Ok), done, "{label}: with the password as with a login");
        let page = page(&h, place, at);
        assert_eq!(done, Ok(crate::list::press(&h, &Nav { place, at, ..Nav::default() }, row(&page, label).id, Key::Ok)), "{label}: as there");
        assert_eq!(ask(&off, May::Sure, place, at, label, Key::Ok), done, "{label}: without a switch");
        assert_eq!(ask(&h, May::Read, place, at, label, Key::Ok), Err("Not now"), "{label}");
        let got = |h: &Home| objects(&show(h, place, at, ""), "rows").into_iter().find(|r| r.contains(&format!("\"label\":\"{label}\""))).unwrap().to_owned();
        assert!([&off, &h].iter().all(|h| !got(h).contains("\"off\"")), "{}", got(&h));
        let asks = got(&guest);
        assert!(asks.contains("\"sure\":1") && !asks.contains("\"once\"") && !asks.contains("\"off\""), "typed each time: {asks}");
    }
    // of the radio the browser gives the key, and what is typed is never shown again
    let seen = show(&h, Place::Service, 4, "");
    assert!(seen.contains("\"most\":64,\"secret\":\"\""), "{seen}");
}

#[test]
fn a_radio_s_key_is_typed() {
    let mut h = with_remote(home(), "on");
    h.services.list.push(of_core("backpack", vec![], &[]));
    let page = page(&h, Place::Service, 4);
    let r = row(&page, "Pair radio");
    let seen = Seen { id: r.id, label: "Pair radio", value: &r.value, mark: None };
    let give = |text: &str| typed(&h, May::Sure, Place::Service, 4, seen, text);
    assert_eq!(give(&"0a".repeat(32)), Ok(Wish::MakeKey(1)));
    for bad in ["", "0a", &"0".repeat(64), &"0x".repeat(32), &"0a".repeat(33)] {
        assert_eq!(give(bad), Err("Key: 64 digits, 0-9 and a-f"), "{bad}");
    }
}

/// What the goggles do not ask, and cannot be undone or ends the page
#[test]
fn what_is_asked_first() {
    let h = with_remote(home(), "on");
    let asks = |at, label: &str| {
        objects(&show(&h, Place::Service, at, ""), "rows").into_iter().find(|r| r.contains(&format!("\"label\":\"{label}\""))).unwrap().contains("\"ask\":")
    };
    assert!(asks(0, "network") && asks(0, "2  Zed Net") && asks(1, "airdrop") && asks(2, "Forget") && !asks(2, "airplay") && !asks(3, "Yes"));
}

/// A number means another drone when the list has changed: which one was seen has to be said
#[test]
fn only_the_drone_that_was_seen() {
    let of = |list: &str| with_remote(Home { fleet: crate::fleet::parse(list), craft: Some(0), ..installed() }, "on");
    let (h, later) = (of("craft=none||avata\ncraft=fpvos|CH 15|mini\n"), of("craft=fpvos|CH 15|mini\n"));
    for (place, label) in [(Place::Delete, "Remove"), (Place::Craft, "Move to top"), (Place::Craft, "Auto-connect")] {
        let at = usize::from(label == "Move to top");
        let h = Home { craft: Some(at), ..of("craft=none||avata\ncraft=fpvos|CH 15|mini\n") };
        let page = page(&h, place, at);
        let r = row(&page, label);
        let mark = pages::mark(&h, place, at);
        let seen = Seen { id: r.id, label, value: &r.value, mark };
        assert!(wishes(&h, May::Sure, place, at, seen, Key::Ok).is_ok(), "{label}");
        assert_eq!(wishes(&h, May::Sure, place, at, Seen { mark: None, ..seen }, Key::Ok), Err(CHANGED), "{label}");
        assert_eq!(wishes(&later, May::Sure, place, 0, Seen { mark: pages::mark(&h, place, 0), ..seen }, Key::Ok), Err(CHANGED), "{label}");
    }
    assert!(show(&h, Place::Craft, 0, "").contains("\"mark\":\""));
}

/// The first page of the goggles, as a list
#[test]
fn my_drones() {
    let mut h = with_remote(Home { fleet: crate::fleet::parse("craft=none||avata\ncraft=fpvos|CH 15|mini\n"), ..installed() }, "on");
    let seen = show(&h, Place::Home, 0, "");
    let rows = objects(&seen, "rows");
    let go = |i: usize| rows[i].split_once("\"go\":\"").unwrap().1.trim_end_matches('"').to_owned();
    assert_eq!([go(0), go(1), go(2)], [format!("{}/0", Place::Tile as i32), format!("{}/1", Place::Tile as i32), format!("{}/0", Place::New as i32)]);
    assert_eq!(rows.len(), 3 + h.receivers().len());
    // moved by one, and its page goes with it
    let done = ask(&h, May::Sure, Place::Tile, 0, "Move", Key::Right).unwrap();
    assert!(matches!(&done[..], [Wish::Keep(f), Wish::About(1)] if f.crafts[1].name == "avata"), "{done:?}");
    assert_eq!(ask(&h, May::Sure, Place::Tile, 0, "Move", Key::Left), Err(CHANGED), "it is the first one");
    let source = h.receivers()[0];
    let done = ask(&h, May::Sure, Place::Tile, tile::number(source), "Move", Key::Right).unwrap();
    assert!(matches!(&done[..], [Wish::Keep(f), Wish::About(n)] if f.order != h.fleet.order && *n == tile::number(source)), "{done:?}");
    // its channels are a list, without a scan
    h.craft = Some(1);
    let list = page(&h, Place::Channel, 1);
    assert_eq!(list.rows.iter().filter(|r| r.value == "Active").count(), 1);
    let label = list.rows[0].label.clone().unwrap().into_owned();
    let done = ask(&h, May::Sure, Place::Channel, 1, &label, Key::Ok).unwrap();
    assert!(matches!(&done[..], [Wish::Keep(f), Wish::Go(Place::Craft, _)] if f.crafts[1].channel == label), "{done:?}");
    assert!(show(&h, Place::Craft, 1, "").contains(&format!("\"go\":\"{}/1\"", Place::Channel as i32)));
    assert!(show(&h, Place::Channel, 1, "").contains("\"press\":\"Select\""));
}

/// Whatever row there is, on every page that a browser can come to: what is done is what a press there does
#[test]
fn every_row_of_every_page() {
    let mut presses = 0;
    for at in 0..5 {
        let mut h = with_remote(home(), "on");
        h.fleet = crate::fleet::parse("craft=none||avata\ncraft=fpvos|CH 15|mini\n");
        h.craft = Some(at);
        for place in Place::LISTS.into_iter().filter(|p| pages::is_page(*p) && *p != Place::Tile) {
            for r in &page(&h, place, at).rows {
                for key in [Key::Left, Key::Right, Key::Ok] {
                    let seen = Seen { id: r.id, label: r.label.as_deref().unwrap_or(""), value: &r.value, mark: pages::mark(&h, place, at) };
                    if let Ok(done) = wishes(&h, May::Proven, place, at, seen, key) {
                        presses += 1;
                        assert_eq!(done, crate::list::press(&h, &Nav { place, at, ..Nav::default() }, r.id, key), "{place:?} {:?}", r.label);
                    }
                }
            }
            assert!(!show(&h, place, at, "").contains(SECRET), "{place:?} {at}");
        }
    }
    assert!(presses > 60, "{presses}");
}

#[test]
fn the_password_once_more() {
    let h = home();
    let needs = Err("Password required");
    for (place, at, label) in [(Place::Service, 0, "network"), (Place::Service, 1, "airdrop"), (Place::System, 0, "User name"), (Place::Service, 0, "psk_2")] {
        assert_eq!(ask(&h, May::Change, place, at, label, Key::Ok), needs, "{label}");
        assert!(ask(&h, May::Sure, place, at, label, Key::Ok).is_ok(), "{label}");
    }
    assert!(ask(&h, May::Change, Place::Service, 2, "airplay", Key::Ok).is_ok());
    // the password itself wants the one before, whoever asks
    assert_eq!(ask(&h, May::Sure, Place::System, 0, "Password", Key::Ok), needs);
    let shown =
        |h: &Home, may| objects(&super::show(h, may, Place::System, 0, ""), "rows").into_iter().find(|r| r.contains("\"Password\"")).unwrap().to_owned();
    assert!(shown(&h, May::Sure).contains("\"sure\":1"));
    let network = |may| super::show(&h, may, Place::Service, 0, "").contains("\"sure\":1");
    assert!(network(May::Change) && !network(May::Sure), "who has logged in is not asked again");
    let page = page(&h, Place::System, 0);
    let r = row(&page, "Password");
    let seen = Seen { id: r.id, label: "Password", value: &r.value, mark: None };
    let give = |text: &str| typed(&h, May::Proven, Place::System, 0, seen, text);
    assert!(matches!(give("made up 1"), Ok(Wish::Type { typed: Typed::Password, key, text, .. }) if key == "password" && text == "made up 1"));
    assert!(give("made\tup 1").is_err() && give(&"a".repeat(64)).is_err());
    assert_eq!(give("made up"), Err("Password: 8 to 63 characters"));
    // where there is none yet, there is none to ask for
    let mut none = home();
    none.services.login = Some(Login { user: "mia".into(), has_password: false });
    assert!(ask(&none, May::Sure, Place::System, 0, "Password", Key::Ok).is_ok() && !shown(&none, May::Sure).contains("sure"));
}

/// The link opens the video without a password: only the web server gives it out, to who has logged in
#[test]
fn the_link_of_sharing() {
    let mut h = home();
    let view = choice("view", "With password", &["Off", "With password", "Open"]);
    let link = format!("http://attic.local/live/{SECRET}.mp4");
    h.services.list.push(Service { follows: true, power_on: None, ..of_core("share", vec![view], &[("link", "VLC, OBS", &link), ("new", "New link", "")]) });
    let seen = show(&h, Place::Service, 4, "");
    assert!(!seen.contains(SECRET) && seen.contains("\"from\":\"/live/link\"") && seen.contains("\"press\":\"Create\""), "{seen}");
    assert!(!show(&h, Place::Service, 0, "").contains("\"from\""));
    // shown on the goggles it is still only "Set" here, and the browser does not show it there
    h.uncovered = "link".into();
    assert_eq!(show(&h, Place::Service, 4, ""), seen);
    h.uncovered = "password".into();
    let network = show(&h, Place::Service, 0, "");
    assert!(!network.contains(SECRET) && network.contains("\"value\":\"Set\"") && !network.contains("****"), "{network}");
    for label in ["view", "New link"] {
        assert_eq!(ask(&h, May::Change, Place::Service, 4, label, Key::Ok), Err("Password required"));
        assert!(ask(&h, May::Sure, Place::Service, 4, label, Key::Ok).is_ok(), "{label}");
    }
    assert_eq!(ask(&h, May::Sure, Place::Service, 4, "VLC, OBS", Key::Ok), Err(CHANGED), "it is only shown");
}

#[test]
fn both_links_of_sharing() {
    let mut h = home();
    let link = |n: u32| format!("http://attic.local/live/{SECRET}{n}.mp4");
    let rows = [("link", "Link", &*link(1)), ("new", "New link", ""), ("link-feed", "Link: feed", &*link(2)), ("new-feed", "New link: feed", "")];
    h.services.list.push(Service { follows: true, power_on: None, ..of_core("share", vec![], &rows) });
    let seen = show(&h, Place::Service, 4, "");
    assert!(!seen.contains(SECRET), "{seen}");
    for (_, from) in LINKS {
        assert!(seen.contains(&format!("\"from\":\"{from}\"")), "{seen}");
    }
    for label in ["New link", "New link: feed"] {
        assert_eq!(ask(&h, May::Change, Place::Service, 4, label, Key::Ok), Err("Password required"));
        assert!(ask(&h, May::Sure, Place::Service, 4, label, Key::Ok).is_ok(), "{label}");
    }
}

#[test]
fn what_a_browser_gets() {
    let h = home();
    let seen = show(&h, Place::Service, 0, "a \"b\"\n");
    assert!(seen.contains("\"said\":\"a \\\"b\\\"\\u000a\"") && seen.contains("\"press\":\"Join\"") && seen.matches("\"turn\"").count() == 2, "{seen}");
    assert!(seen.contains("\"secret\":\"\"") && seen.contains("-50 dBm") && !seen.contains(",}") && !seen.contains(",]"), "{seen}");
    assert!(show(&h, Place::Receivers, 0, "").contains(&format!("\"go\":\"{}/1\"", Place::Part as i32)));
    let setup = show(&h, Place::Service, 3, "");
    assert!(setup.contains("\"press\":\"Select\"") && !setup.contains("\"off\""), "{setup}");
}

#[test]
fn a_log_without_names() {
    let names = known_names(&home());
    assert_eq!(names, ["Zed Net", "attic"]);
    let hides = |line: &str| without_names(line, &names);
    assert_eq!(hides("joined Zed Net at 192.168.7.20:445, 13:42:03"), "joined […] at […]:445, 13:42:03");
    assert_eq!(hides("from aa:bb:cc:dd:ee:ff to fe80::1."), "from […] to […].");
    assert_eq!(hides("ssid=\"My House\" psk=x1 ok"), "ssid=[…] psk=[…] ok");
    assert_eq!(hides("unit 0AAAA0A00A000A is version 1.2.3"), "unit […] is version 1.2.3");
    assert_eq!(hides("ssid=\"é"), "ssid=[…]");
    for plain in ["ap_avg=967 max=1001 us", "é 5806 MHz: ok", "tg::log ERROR 12345678901", ""] {
        assert_eq!(hides(plain), plain);
    }
    let found = parse_log("2026-12-27T13:43:25.075Z W home[3448] on attic\n", Level::Info, "");
    let seen = show_log(&["All".into()], &LogView::default(), &found.names, &found.lines, &names);
    assert!(is_json(&seen), "{seen}");
    let at = here("2026-12-27", "13:43:25").join(" ");
    assert_eq!(seen, format!("{{\"logs\":[\"All\"],\"names\":[\"home\"],\"levels\":[\"Everything\",\"Warnings and errors\",\"Errors\"],\"all\":[\"All\"],\"file\":0,\"lines\":[[1,\"{at}\",\"home\",\"on […]\",\"2026-12-27 13:43:25\"]]}}"));
    // one without a time
    let plain = [Line { text: "a".into(), ..Line::default() }];
    assert!(show_log(&[], &LogView::default(), &[], &plain, &[]).ends_with("\"lines\":[[0,\"\",\"\",\"a\",\"\"]]}"));
}

/// The same cases as tinkerglass's filter has, for the names
#[test]
fn known_names_as_in_the_reports() {
    let cases = include_str!("../../../../forks/tinkerglass/host/core/test/private-cases.txt");
    let of = |kind: &str| cases.lines().filter_map(|l| l.split_once('\t')).filter(|(k, _)| *k == kind).map(|(_, l)| l).collect::<Vec<_>>();
    let names: Vec<_> = of("name").into_iter().map(String::from).collect();
    let named = of("named");
    assert!(names.len() > 4 && named.len() > 2);
    for case in named {
        let (line, left) = case.split_once('\t').unwrap();
        assert_eq!(without_names(line, &names).replace(HIDDEN, "(left out)"), left);
    }
}

#[test]
fn drones_are_known_too() {
    let mut h = home();
    h.fleet.crafts = crate::fleet::parse("craft=analog|R5|Made Up Whoop\npaired=1|0|madeupid9\ncraft=none||DJI\n").crafts;
    let names = known_names(&h);
    assert_eq!(without_names("Made Up Whoop (madeupid9) on DJI", &names), "[…] ([…]) on DJI");
}

/// As the browser reads it: each object of a list
fn objects<'t>(seen: &'t str, list: &str) -> Vec<&'t str> {
    let start = format!("\"{list}\":[");
    let from = seen.find(&start).unwrap_or_else(|| panic!("no {list}")) + start.len();
    // no text of these pages has a brace in it, and only the choices are a list in an object
    let end = seen[from..].find("}]").map_or(from, |i| from + i + 1);
    seen[from..end].split_terminator('}').map(|o| o.trim_start_matches([',', '{'])).collect()
}

/// From the sections into every page that is behind them, as a browser goes: each has what Home's own page has, row by row
fn assert_mirrored(h: &Home) -> usize {
    let mut next: Vec<(Place, usize)> = sections::of(h).into_iter().map(|(_, place, at)| (place, at)).collect();
    let mut done: Vec<(Place, usize)> = Vec::new();
    while let Some((place, at)) = next.pop() {
        if done.contains(&(place, at)) {
            continue;
        }
        done.push((place, at));
        let seen = show(h, place, at, "");
        let names: Vec<_> = objects(&seen, "sections").into_iter().map(|o| o.split('"').nth(3).unwrap().to_owned()).collect();
        assert_eq!(names, ["My drones".into()].into_iter().chain(sections::of(h).into_iter().map(|s| s.0)).collect::<Vec<_>>());
        let own = crate::list::page(h, &Nav { place, at, ..Nav::default() });
        let rows = objects(&seen, "rows");
        assert_eq!(rows.len(), own.rows.len(), "{place:?} {at}: a row is missing");
        for (row, got) in own.rows.iter().zip(rows) {
            let mut same = format!("\"id\":{},", row.id);
            // the user name stays on the goggles
            let value = if place == Place::System && row.label.as_deref() == Some("User name") { "Set" } else { &row.value };
            for (name, text) in [("label", row.label.as_deref().unwrap_or("")), ("help", &row.help), ("state", &row.state), ("value", value)] {
                if !text.is_empty() || ["label", "value"].contains(&name) {
                    pair(&mut same, name, text);
                }
            }
            assert!(got.starts_with(same.trim_end_matches(',')), "{place:?} {at}: {same} is {got}");
            let press = |key| crate::list::press(h, &Nav { place, at, ..Nav::default() }, row.id, key);
            let does = [Key::Ok, Key::Right, Key::Left].iter().any(|k| !press(*k).is_empty());
            let can = ["go", "turn", "press", "most"].iter().any(|what| got.contains(&format!("\"{what}\":")));
            let only_says = place == Place::Service && !row.value.is_empty() && matches!(press(Key::Ok)[..], [Wish::Ask { what: "press", .. }]);
            assert_eq!(can || only_says, does, "{place:?} {at} {:?}: it does something on the goggles, and here nothing says so", row.label);
            if row.turns {
                assert!(["\"turn\":1", "\"most\":"].iter().any(|what| got.contains(what)), "{got}");
            }
            // a door on the goggles is one here
            match &press(Key::Ok)[..] {
                [Wish::Enter(place, at)] if pages::is_page(*place) => next.push((*place, *at)),
                [Wish::OpenPart(i)] => next.push((Place::Part, *i)),
                _ => {}
            }
        }
    }
    done.len()
}

/// A setting of Home is never missing on the web page
#[test]
fn nothing_is_missing() {
    let mut h = installed();
    let some = assert_mirrored(&h);
    let new = |key: &str| Field { label: format!("Made up {key}"), ..field(Kind::Switch, key, "on") };
    h.parts.list.iter_mut().for_each(|p| p.fields.push(new("brand_new")));
    h.parts.list.push(Part { id: "stranger".into(), name: "Stranger".into(), fields: vec![new("a"), new("b")], ..Part::default() });
    let kinds = [Kind::Switch, Kind::Choice, Kind::Number, Kind::Text].map(|k| field(k, "made_up", "1"));
    let own_page = vec![("made-up", "Made up", "1"), ("made-up-2", "Made up too", "")];
    h.services = Services { list: vec![of_core("betaflight", vec![], &[]), of_core("newcomer", kinds.into(), &own_page)], ..home().services };
    assert!(assert_mirrored(&h) > some + 1, "the new ones have pages");
    let general = show(&h, Place::General, 0, "");
    assert!(general.contains("Stranger") && general.contains("Made up brand_new"), "{general}");
    assert!(show(&h, Place::Sharing, 0, "").contains("newcomer"));
}

/// The browser gives a warning and a fault a shape of their own
#[test]
fn a_section_says_what_its_colour_means() {
    let sign = |phase| {
        let network = Service { id: "network".into(), name: "Wi-Fi".into(), phase, ..Service::default() };
        let h = Home { services: Services { list: vec![network], ..home().services }, ..Home::default() };
        let seen = show(&h, Place::Status, 0, "");
        assert!(is_json(&seen), "{seen}");
        let network = objects(&seen, "sections").into_iter().find(|s| s.contains("\"Wi-Fi\"")).unwrap_or_else(|| panic!("{seen}")).to_owned();
        assert!(network.contains("\"color\""), "{network}");
        ["Warning", "Fault"].into_iter().filter(|word| network.contains(&format!("\"sign\":\"{word}\""))).collect::<Vec<_>>()
    };
    assert_eq!([Phase::On, Phase::Waiting, Phase::Failed].map(sign), [vec![], vec!["Warning"], vec!["Fault"]]);
}

/// OSD and ELRS Backpack are pages of Receivers, with the rights they had; an address that somebody kept still opens the OSD
#[test]
fn what_moved_to_receivers() {
    let mut h = installed();
    h.services = Services { list: vec![of_core("backpack", vec![field(Kind::Text, "bind_phrase", "")], &[])], ..home().services };
    h.parts.list.retain(|p| p.id != "bfconfig");
    let seen = show(&h, Place::Receivers, 0, "");
    let names = objects(&seen, "sections").join(" ");
    assert!(!names.contains("OSD") && !names.contains("Drone Setup"), "{names}");
    let rows = objects(&seen, "rows");
    assert!(rows[0].contains("\"label\":\"OSD\"") && rows[0].contains(&format!("\"go\":\"{}/0\"", Place::Osd as i32)), "{rows:?}");
    assert!(rows[rows.len() - 2].contains(&format!("\"go\":\"{}/0\"", Place::Service as i32)), "{rows:?}");
    assert_eq!(show(&h, Place::Drone, 0, ""), seen, "no empty page");
    let kept = parse("read\npage\n36\n0").unwrap().what;
    assert_eq!(kept, What::Page(Some((Place::Osd, 0))));
    let osd = show(&h, Place::Osd, 0, "");
    assert!(osd.contains("OSD font, Betaflight"));
    let timeout = objects(&osd, "rows").into_iter().find(|r| r.contains("\"label\":\"OSD timeout\"")).unwrap();
    assert!(timeout.contains("\"3 s\""), "{timeout}");
    // its radios, too
    h.radios = vec![1];
    h.services.list[0].phase = Phase::Off;
    assert!(!show(&h, Place::Service, 0, "").contains("Pair radio"), "off");
    h.services.list[0].phase = Phase::On;
    let on = show(&h, Place::Service, 0, "");
    assert!(on.contains(&format!("\"go\":\"{}/1\"", Place::Radio as i32)), "{on}");
    let one = show(&h, Place::Radio, 1, "");
    assert!(one.contains(&format!("\"go\":\"{}/1\"", Place::RadioDelete as i32)) && one.contains("\"secret\":\"\""), "{one}");
    let h = with_remote(h, "on");
    assert_eq!(ask(&h, May::Sure, Place::RadioDelete, 1, "Delete", Key::Ok), Ok(vec![Wish::DropRadio(1)]));
}

/// Of a drone all that its page on the goggles does
#[test]
fn a_drones_page() {
    let list = "craft=none||avata\ncraft=fpvos|CH 15|mini\n";
    let craft = |n| with_remote(Home { fleet: crate::fleet::parse(list), craft: Some(n), ..installed() }, "on");
    let h = craft(1);
    for label in ["Auto-connect", "Receiver", "Move to top"] {
        let done = ask(&h, May::Sure, Place::Craft, 1, label, Key::Ok);
        assert!(matches!(done.as_deref(), Ok([Wish::Keep(f), ..]) if f.crafts != h.fleet.crafts), "{label}: {done:?}");
    }
    assert!(matches!(ask(&h, May::Sure, Place::Craft, 1, "Name", Key::Ok).as_deref(), Ok([Wish::Type { typed: Typed::Name, .. }])));
    let done = ask(&h, May::Sure, Place::Delete, 1, "Remove", Key::Ok);
    assert!(matches!(done.as_deref(), Ok([Wish::Keep(f), ..]) if f.crafts.len() == 1), "{done:?}");
    // a guest changes what is about no drone, with the password
    let h = Home { is_guest: true, ..with_remote(craft(0), "off") };
    for (place, label) in [(Place::General, "Hold Back: stop receiver"), (Place::Receivers, "Auto-record, all receivers")] {
        assert_eq!(ask(&h, May::Change, place, 0, label, Key::Ok), Err("Password required"), "{label}");
        assert!([May::Kept, May::Proven].iter().all(|may| ask(&h, *may, place, 0, label, Key::Ok).is_ok()), "{label}");
    }
    assert_eq!(ask(&h, May::Change, Place::Craft, 0, "Auto-connect", Key::Ok), Err(LOG_IN));
    assert_eq!(ask(&h, May::Kept, Place::Craft, 0, "Auto-connect", Key::Ok), Err("Password required"));
    assert!(ask(&h, May::Proven, Place::Craft, 0, "Auto-connect", Key::Ok).is_ok());
    let h = Home { is_guest: false, ..h };
    assert!(ask(&h, May::Sure, Place::Craft, 0, "Auto-connect", Key::Ok).is_ok());
}

/// The plus and a drone's own name: who is not logged in saves nothing, and assigns none. A name from the air is text in the answer
#[test]
fn a_drone_added_by_its_own_name() {
    let mut h = with_remote(Home { fleet: crate::fleet::parse("craft=analog|R5|mini\n"), craft: Some(0), ..installed() }, "on");
    h.services.list.push(Service { phase: crate::services::Phase::On, ..of_core("backpack", vec![], &[]) });
    h.receiver.running = Some(crate::fleet::Craft { source: crate::channels::Source::Analog, channel: "F4".into(), ..Default::default() });
    h.receiver.picture = Some(true);
    let name = "<b>\"\\/../</b>";
    h.calls.own = crate::own_name::OwnName::new(name.as_bytes());
    let done = ask(&h, May::Sure, Place::New, 0, "Current drone", Key::Ok).unwrap();
    let [Wish::Draft(c), Wish::Go(Place::Current, 0)] = &done[..] else { panic!("{done:?}") };
    assert_eq!(c.name, name);
    h.draft = Some((**c).clone());
    let seen = show(&h, Place::Current, 0, "");
    assert!(is_json(&seen) && seen.contains("<b>\\\"\\\\/../</b>"), "{seen}");
    assert!(matches!(ask(&h, May::Sure, Place::Current, 0, "Save", Key::Ok).as_deref(), Ok([Wish::Keep(f), ..]) if f.crafts[1].own_name == h.calls.own));
    let assigns = |h: &Home, may| ask(h, may, Place::Craft, 0, "Linked now", Key::Ok);
    assert!(matches!(assigns(&h, May::Sure).as_deref(), Ok([Wish::Keep(f)]) if f.crafts[0].own_name == h.calls.own));
    // another name than the browser saw
    let page = page(&h, Place::Craft, 0);
    let (id, label, value) = (row(&page, "Linked now").id, "Linked now", row(&page, "Linked now").value.to_string());
    let seen = Seen { id, label, value: &value, mark: pages::mark(&h, Place::Craft, 0) };
    h.calls.own = crate::own_name::OwnName::new(b"Merlin");
    assert_eq!(wishes(&h, May::Sure, Place::Craft, 0, seen, Key::Ok), Err(CHANGED));
    for (place, label) in [(Place::New, "Current drone"), (Place::Current, "Save"), (Place::Craft, "Linked now")] {
        assert_eq!(ask(&h, May::Change, place, 0, label, Key::Ok), Err("Password required"), "{label}");
    }
    let guest = Home { is_guest: true, ..h };
    for (place, label) in [(Place::New, "Current drone"), (Place::Current, "Save"), (Place::Craft, "Linked now")] {
        assert!([May::Change, May::Kept].iter().all(|may| ask(&guest, *may, place, 0, label, Key::Ok).is_err()), "{label}");
        assert!(ask(&guest, May::Proven, place, 0, label, Key::Ok).is_ok(), "{label}");
    }
}

/// Off lets DJI's updater run again: with a login or the password typed for it, also where a guest may change plain settings
#[test]
fn a_guest_does_not_allow_updates() {
    let switch = |key: &str, label: &str| Field { label: label.into(), live: true, ..field(Kind::Switch, key, "on") };
    let with = |id: &str| Home { parts: parts(vec![part(id, vec![switch("block", "Block firmware updates"), switch("spoof", "Spoof")])]), ..Home::default() };
    let off = |h: &Home, may| ask(h, may, Place::Part, 0, "Block firmware updates", Key::Ok);
    let h = with(UPDATE_BLOCKER);
    assert_eq!(off(&h, May::Change), Err("Password required"));
    assert_eq!(off(&h, May::Sure), Ok(vec![Wish::Set(0, vec![("block".into(), "off".into())])]));
    let guest = Home { is_guest: true, ..h };
    assert_eq!([May::Change, May::Kept].map(|may| off(&guest, may)), [Err(LOG_IN), Err("Password required")]);
    assert!(off(&guest, May::Proven).is_ok());
    let lamp = Home { is_guest: true, ..with("lamp") };
    assert_eq!(off(&lamp, May::Change), Err("Password required"));
    assert!(off(&lamp, May::Proven).is_ok(), "another plugin's");
}

/// Over Wi-Fi a press needs the password, over the cable not. He sees every page, and is asked at each change
#[test]
fn a_guest_changes_nothing_without_the_password() {
    let guest = Home { is_guest: true, ..installed() };
    let may_all = [May::Change, May::Proven];
    for place in Place::LISTS.into_iter().filter(|p| pages::is_page(*p)) {
        for row in &page(&guest, place, 0).rows {
            let seen = Seen { id: row.id, label: row.label.as_deref().unwrap_or(""), value: &row.value, mark: pages::mark(&guest, place, 0) };
            for key in [Key::Ok, Key::Left, Key::Right] {
                let done = wishes(&guest, May::Change, place, 0, seen, key);
                assert!(done.as_deref().map_or(true, |all| *all == [Wish::Leave]), "{place:?} {:?}: {done:?}", row.label);
            }
            // also in the answer to the password: it counted for that change
            let said = may_all.map(|may| {
                let mut out = String::new();
                put_row(&mut out, &guest, may, place, 0, row);
                let is_change = ["\"turn\"", "\"press\"", "\"most\""].iter().any(|what| out.contains(what));
                !is_change || out.contains("\"sure\":1") || out.contains("\"press\":\"Cancel\"")
            });
            assert_eq!(said, [true, true], "{place:?} {:?}", row.label);
        }
    }
}

/// The page keeps a guest's for his next change. The one before a new password is asked each time, of everybody
#[test]
fn a_password_is_kept_for_a_guest_only() {
    let all = |is_guest, may| {
        let h = Home { is_guest, ..installed() };
        Place::LISTS.into_iter().filter(|p| pages::is_page(*p)).map(|p| super::show(&h, may, p, 0, "")).collect::<String>()
    };
    let guest = all(true, May::Change);
    assert!(guest.contains("\"sure\":1,\"once\":1"), "{guest}");
    assert!(!all(false, May::Sure).contains("\"once\""));
}

/// A page with one row only is not there either: its row is in the page above, an address that somebody kept leads there, and it can be
/// changed as before
#[test]
fn a_single_row_is_in_the_page_above() {
    let secret = field(Kind::Secret, "key", "attic");
    let mut h = Home { services: home().services, ..Home::default() };
    h.parts = crate::parts::tests::parts(vec![Part { id: "lamp".into(), name: "Lamp".into(), fields: vec![secret], ..Part::default() }]);
    let general = show(&h, Place::General, 0, "");
    assert_eq!(show(&h, Place::Part, 0, ""), general);
    // "Controls" had an address of its own
    assert_eq!(parse("read\npage\n48\n0"), parse(&format!("read\npage\n{}\n0", Place::General as i32)));
    assert!(parse("read\npage\n48\n0").is_some());
    assert!(general.contains("Lamp: ") && general.contains("\"secret\":\"\"") && !general.contains("attic"), "{general}");
    assert!(ask(&h, May::Change, Place::General, 0, "Hold Back: stop receiver", Key::Right).is_ok());
    let above = page(&h, Place::General, 0);
    let row = row(&above, "Lamp: key");
    let seen = Seen { id: row.id, label: "Lamp: key", value: &row.value, mark: None };
    let done = typed(&h, May::Change, Place::General, 0, seen, "new");
    assert!(matches!(&done, Ok(Wish::Type { typed: Typed::Part(0), key, text, .. }) if key == "key" && text == "new"), "{done:?}");
    // a section that is one page: its own address, and the old one leads there
    h.services.list = vec![of_core("betaflight", vec![field(Kind::Switch, "a", "on")], &[])];
    let old = show(&h, Place::Drone, 0, "");
    assert_eq!(old, show(&h, Place::Service, 0, ""));
    assert!(!old.contains("Drone Setup") && objects(&old, "sections").iter().any(|s| s.contains(&format!("\"go\":\"{}/0\"", Place::Service as i32))), "{old}");
}

/// Over the cable and in a trusted network nobody has to know it
#[test]
fn the_user_name_stays_on_the_goggles() {
    let mut h = home();
    let at = h.services.list.len();
    h.services.list.push(of_core(FOLDER, vec![], &[("name", "Login", "mia")]));
    for (place, at) in [(Place::System, 0), (Place::Service, at)] {
        let shown = show(&h, place, at, "");
        assert!(!shown.contains("mia") && shown.contains("\"value\":\"Set\""), "{shown}");
    }
}

/// Another region only through the page with the warning; back to DJI's at once
#[test]
fn the_region_of_fpvos() {
    use crate::region::{tests::here, Zone};
    let with = |hand| Home { parts: parts(vec![Part { region: Some(here("CN", hand)), ..part("fpvos", vec![]) }]), ..Home::default() };
    let h = with(None);
    let seen = show(&h, Place::Part, 0, "");
    let (page_of, ask_of) = (format!("\"go\":\"{}/0\"", Place::Region as i32), format!("\"go\":\"{}/1\"", Place::RegionAsk as i32));
    assert!(seen.contains("\"value\":\"DJI: CN\"") && seen.contains(&page_of) && !seen.contains("Set by hand"), "{seen}");
    let seen = show(&h, Place::Region, 0, "");
    assert!(is_json(&seen) && seen.contains(&ask_of) && !seen.contains("\"press\""), "{seen}");
    assert_eq!(ask(&h, May::Sure, Place::Region, 0, "USA and Canada", Key::Ok), Err(CHANGED), "a press there is no answer");
    let seen = show(&h, Place::RegionAsk, 1, "");
    assert!(seen.contains("Local rules: pilot") && seen.contains(&page_of) && seen.contains("\"press\":\"Confirm\""), "{seen}");
    let asks = with_word(seen.clone(), "a1");
    assert!(is_json(&asks) && asks.ends_with(",\"word\":\"a1\"}") && !seen.contains("\"word\""), "{asks}");
    let yes = |may, at, label: &str| ask(&h, may, Place::RegionAsk, at, label, Key::Ok);
    assert_eq!(yes(May::Read, 1, "Set USA and Canada"), Err("Not now"));
    assert_eq!(yes(May::Change, 1, "Set USA and Canada"), Err("Password required"));
    assert_eq!(yes(May::Sure, 1, "Set USA and Canada"), Ok(vec![Wish::Region(Some(Zone::Usa)), Wish::Leave]));
    let h = Home { parts: parts(vec![Part { region: Some(crate::region::tests::invalid("US")), ..part("fpvos", vec![]) }]), ..Home::default() };
    let seen = show(&h, Place::Region, 0, "");
    assert!(is_json(&seen) && seen.contains("Region file invalid: 25 mW, 5725-5850 MHz") && !seen.contains("Selected"), "{seen}");
    let h = with(Some(Zone::Usa));
    let seen = show(&h, Place::Part, 0, "");
    assert!(seen.contains("Set by hand. DJI: CN") && seen.contains("\"value\":\"USA and Canada\""), "{seen}");
    assert_eq!(ask(&h, May::Sure, Place::Region, 0, "DJI region file: CN", Key::Ok), Ok(vec![Wish::Region(None)]));
    // a guest of a trusted network types the password for it, both ways
    let h = Home { is_guest: true, ..h };
    for (place, label) in [(Place::Region, "DJI region file: CN"), (Place::RegionAsk, "Set Europe")] {
        assert_eq!([May::Change, May::Kept].map(|may| ask(&h, may, place, 0, label, Key::Ok)), [Err(LOG_IN), Err("Password required")], "{label}");
        assert!(ask(&h, May::Proven, place, 0, label, Key::Ok).is_ok(), "{label}");
    }
}

/// A drone's photo: by the rules of the other changes of a drone
#[test]
fn a_photo_is_read_and_who_may_send_it() {
    let got = sent_photo(b"sure\nphoto\n3.1f\nTGP1\n\xff\n").unwrap();
    let wanted = Photo { may: May::Sure, is_guest: false, at: 3, mark: Some(0x1f), picture: b"TGP1\n\xff\n" };
    assert_eq!(got, wanted, "line ends in the picture are of the picture");
    assert!(sent_photo(b"change\nguest\nphoto\n3\nx").unwrap().is_guest);
    for bad in [&b"sure\nphoto\n3"[..], b"sure\nphoto\n-1\nx", b"no\nphoto\n3\nx", b"sure\nclips\n3\nx", b"sure\nphoto\n\xff\nx", b"sure\nphoto\n3.x\nx", b""] {
        assert_eq!(sent_photo(bad), None, "{bad:?}");
    }
    assert!(is_photo(b"read\nphoto\n") && is_photo(b"read\nguest\nphoto\n1") && !is_photo(b"read\npage\nphoto\n") && !is_photo(b"read\nphoto"));

    let fleet = || crate::fleet::parse("craft=analog|R5|mia \"2\"\npicture=0123456789abcdef\ncraft=none||mini\n");
    let on = |is: &str| with_remote(Home { fleet: fleet(), craft: Some(0), ..installed() }, is);
    let h = on("on");
    let mark = pages::mark(&h, Place::Picture, 0);
    let page = |h: &Home, may| super::show(h, may, Place::Picture, 0, "");
    let own = page(&h, May::Sure);
    assert!(is_json(&own) && own.contains("\"photo\":{\"name\":\"mia \\\"2\\\"\"") && own.contains("\"picture\":\"0123456789abcdef\"}"), "{own}");
    assert!(own.contains("Remove photo") && !own.contains("Retake photo"), "the camera is on the goggles: {own}");
    assert!(takes_photo(&h, May::Sure, 0, mark).is_ok());
    assert_eq!(takes_photo(&h, May::Read, 0, mark), Err("Not now"));
    for (at, mark) in [(0, None), (0, mark.map(|m| m ^ 1)), (1, mark)] {
        assert_eq!(takes_photo(&h, May::Sure, at, mark), Err(CHANGED));
    }
    let guest = Home { is_guest: true, ..on("on") };
    assert_eq!([May::Change, May::Kept].map(|may| takes_photo(&guest, may, 0, mark)), [Err(LOG_IN), Err("Password required")]);
    assert!(takes_photo(&guest, May::Proven, 0, mark).is_ok());
    let beside = |h: Home<'static>| Home {
        receiver: crate::home::Receiver {
            running: Some(crate::fleet::Craft { source: crate::channels::Source::Analog, ..crate::fleet::Craft::default() }),
            ..h.receiver.clone()
        },
        ..h
    };
    assert!(takes_photo(&beside(on("on")), May::Sure, 0, mark).is_ok());
    let guest_beside = Home { is_guest: true, ..beside(on("on")) };
    assert!(guest_beside.receives().is_some() && takes_photo(&guest_beside, May::Change, 0, mark).is_err());
    assert!(takes_photo(&guest_beside, May::Proven, 0, mark).is_ok());
    let seen = page(&guest, May::Change);
    assert!(is_json(&seen) && seen.contains("\"sure\":1},\"beside\"") && !seen.contains("\"off\"") && !seen.contains("0123456789abcdef"), "{seen}");
    // removed by the same rules
    let row = |h: &Home, may| {
        let r = super::page(h, Place::Picture, 0).rows.pop().unwrap();
        wishes(h, may, Place::Picture, 0, Seen { id: r.id, label: "Remove photo", value: &r.value, mark }, Key::Ok)
    };
    assert_eq!(row(&guest, May::Change), Err(LOG_IN));
    let Ok(all) = row(&h, May::Sure) else { panic!() };
    assert!(matches!(&all[..], [Wish::Keep(f)] if f.crafts[0].picture.is_empty()));
    assert_eq!(takes_photo(&on("off"), May::Sure, 0, mark).err(), rights::off(&on("off"), Place::Picture, 0, &all));
}
