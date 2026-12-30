use super::json_tests::is_json;
use super::*;
use crate::field::{tests::choice, Field, Kind};
use crate::list::reach_test::installed;
use crate::logs::parse as parse_log;
use crate::movie::{Movie, State};
use crate::parts::tests::{part, parts};
use crate::parts::Part;
use crate::recordings::Card;
use crate::services::{Login, Phase, ServiceRow, Services, Tone};

use crate::testing::Folder;

const SECRET: &str = "made-up-secret";

fn field(kind: Kind, key: &str, value: &str) -> Field {
    Field { kind, key: key.into(), label: key.into(), value: value.into(), live: true, ..Field::default() }
}

fn of_core(id: &str, fields: Vec<Field>, rows: &[(&str, &str, &str)]) -> Service {
    let row =
        |(id, label, value): &(&str, &str, &str)| ServiceRow { id: (*id).into(), label: (*label).into(), value: (*value).into(), ..ServiceRow::default() };
    Service { id: id.into(), name: id.into(), phase: Phase::On, power_on: Some(true), fields, rows: rows.iter().map(row).collect(), ..Service::default() }
}

fn number(key: &str, now: i32) -> Field {
    Field { max: 100, step: 10, unit: "%".into(), ..field(Kind::Number, key, &now.to_string()) }
}

/// 0 network, 1 airdrop, 2 airplay, 3 betaflight
fn home() -> Home<'static> {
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
            part("home", vec![choice("up_down", "Normal", &["Normal", "Swapped in menus"]), number("panel_shade", 80)]),
            part("analog", vec![choice("picture_shape", "4:3", &["4:3", "16:9"])]),
        ]),
        services: Services { list, login, seen: true, there: true },
        ..Home::default()
    }
}

fn row<'a>(p: &'a Page, label: &str) -> &'a Row<'a> {
    p.rows.iter().find(|r| r.label.as_deref() == Some(label)).unwrap_or_else(|| panic!("no {label}"))
}

/// The same press as the browser asks for it
fn ask(h: &Home, may: May, place: Place, at: usize, label: &str, key: Key) -> Result<Vec<Wish>, &'static str> {
    let page = page(h, place, at);
    let r = row(&page, label);
    wishes(h, may, place, at, Seen { id: r.id, label, value: &r.value }, key)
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
    let (said, g) = (show_clips(&h, "", true), Gallery::new(&clips, now));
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
    assert!(said.starts_with("{\"note\":\"5 on the card\",\"more\":true,"), "{said}");
    assert!(said.contains(&format!("\"picture\":\"{}\"", small.file_stem().unwrap().to_str().unwrap())) && said.matches("\"picture\"").count() == 1);
    assert!(said.contains("[\"OpenOFDM/OFDM_0006.cells\",\"OpenOFDM/OFDM_0006_2.cells\"]") && said.contains("[\"100MEDIA/a%20b%23.MOV\"]"), "{said}");
    // a lossless one, and one that was cut off
    assert!(
        said.matches("\"why\"").count() == 2
            && said.contains("\"why\":\"Lossless: export as MP4 first\"")
            && said.contains("\"why\":\"Incomplete or not a video\""),
        "{said}"
    );
    assert!(show_clips(&Home::default(), "", false).contains("\"days\":[]"));
}

/// With the recordings comes how to get at the same folder from this computer, and where to switch it on
#[test]
fn the_recordings_say_where_the_shared_folder_is() {
    let mut h = home();
    assert!(!show_clips(&h, "", false).contains("\"folder\""), "one that is not there");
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
        let all = show_clips(&h, "", false);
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
    let press = Seen { id: 7, label: "a", value: "b" };
    let what = What::Press { place: Place::Part, at: 2, seen: press, key: Key::Left };
    assert_eq!(parse(&format!("change\nleft\n{part}\n2\n7\na\nb")), Some(Request { may: May::Change, what }));
    let what = What::Type { place: Place::System, at: 0, seen: press, text: "" };
    assert_eq!(parse(&format!("sure\ntype\n{system}\n0\n7\na\nb\n")), Some(Request { may: May::Sure, what }));
    assert_eq!(parse("read\nlog\n1\n2\nhome").unwrap().what, What::Log(LogView { file: 1, level: Level::Error, who: "home".into() }));
    assert_eq!(parse("read\nfirst").unwrap().what, What::Page(None));
    assert_eq!(parse(&format!("read\npage\n{system}\n0")).unwrap().what, What::Page(Some((Place::System, 0))));
    let receivers = format!("read\npage\n{}\n0", Place::Receivers as i32);
    assert_eq!((parse("read\npage\n41\n0"), Place::General as i32), (parse(&receivers), 42), "the addresses from before still lead there");
    assert_eq!(parse("read\npage\n5\n0").unwrap().what, What::Page(Some((Place::Status, 0))), "My drones was there");
    let closed = CLOSED.map(|p| format!("read\npage\n{}\n0", p as i32));
    assert_eq!(parse("read\nclips").unwrap().what, What::Clips);
    let wrong = [
        "",
        "read\nclips\n1",
        "read\npage\n0\n0",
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
    let to = |v: &str| Ok(vec![Wish::Set(0, vec![("up_down".into(), v.into())])]);
    assert_eq!(ask(&h, May::Change, Place::Controls, 0, "Swap joystick Up/Down", Key::Right), to("Swapped in menus"));
    assert_eq!(ask(&h, May::Read, Place::Controls, 0, "Swap joystick Up/Down", Key::Right), Err("Not now"));
    let id = row(&page(&h, Place::Controls, 0), "Swap joystick Up/Down").id;
    let old = Seen { id, label: "Swap joystick Up/Down", value: "Video" };
    assert_eq!(wishes(&h, May::Change, Place::Controls, 0, old, Key::Right), Err(CHANGED));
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
        slid(h, may, place, at, Seen { id: r.id, label, value: &r.value }, to)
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
    assert_eq!(slide(&h, May::Change, Place::Controls, 0, "Swap joystick Up/Down", 1), Err(CHANGED), "no number");
    let id = row(&page(&h, display, 0), "Panel darkness").id;
    assert_eq!(slid(&h, May::Change, display, 0, Seen { id, label: "Panel darkness", value: "10%" }, 20), Err(CHANGED));
    let text = format!("change\nslide\n{}\n0\n7\na\n80%\n", display as i32);
    let seen = Seen { id: 7, label: "a", value: "80%" };
    assert_eq!(parse(&format!("{text}20")), Some(Request { may: May::Change, what: What::Slide { place: display, at: 0, seen, to: 20 } }));
    assert_eq!([parse(&format!("{text}20\n")), parse(&format!("{text}x")), parse(text.trim_end())], [None, None, None]);
}

#[test]
fn nothing_starts() {
    let h = home();
    assert_eq!(ask(&h, May::Sure, Place::Power, 0, "Restart", Key::Ok), Err(NOT_HERE));
    assert_eq!(ask(&h, May::Sure, Place::Service, 3, "Yes", Key::Ok), Err(NOT_HERE));
    assert_eq!(ask(&h, May::Sure, Place::Service, 3, "betaflight", Key::Ok), Err(NOT_HERE));
    let seen = show(&h, Place::Part, 1, "");
    assert!(!seen.contains("\"label\":\"Open\"") && seen.contains("Show on Home"), "{seen}");
}

/// Whatever row there is, on every page that a browser can come to
#[test]
fn every_row_of_every_page() {
    let h = home();
    for place in Place::LISTS.into_iter().filter(|p| !CLOSED.contains(p)) {
        for at in 0..5 {
            for r in &page(&h, place, at).rows {
                for key in [Key::Left, Key::Right, Key::Ok] {
                    let seen = Seen { id: r.id, label: r.label.as_deref().unwrap_or(""), value: &r.value };
                    for w in wishes(&h, May::Sure, place, at, seen, key).unwrap_or_default() {
                        let fine = matches!(
                            w,
                            Wish::Set(..) | Wish::Keep(_) | Wish::KeepOsd(_) | Wish::Tones(_) | Wish::OwnLook(_) | Wish::Ask { .. } | Wish::Type { .. }
                        );
                        assert!(fine, "{place:?} {at} {:?}: {w:?}", r.label);
                    }
                }
            }
            assert!(!show(&h, place, at, "").contains(SECRET), "{place:?} {at}");
        }
    }
}

#[test]
fn the_password_once_more() {
    let h = home();
    let needs = Err("Password required");
    for (place, at, label) in [
        (Place::Service, 0, "network"),
        (Place::Service, 1, "airdrop"),
        (Place::System, 0, "Password"),
        (Place::System, 0, "User name"),
        (Place::Service, 0, "psk_2"),
    ] {
        assert_eq!(ask(&h, May::Change, place, at, label, Key::Ok), needs, "{label}");
        assert!(ask(&h, May::Sure, place, at, label, Key::Ok).is_ok(), "{label}");
    }
    assert!(ask(&h, May::Change, Place::Service, 2, "airplay", Key::Ok).is_ok());
    let page = page(&h, Place::System, 0);
    let r = row(&page, "Password");
    let seen = Seen { id: r.id, label: "Password", value: &r.value };
    assert_eq!(typed(&h, May::Sure, Place::System, 0, seen, "made up 1"), Ok((Typed::Password, "password".into())));
    assert!(typed(&h, May::Sure, Place::System, 0, seen, "made\tup 1").is_err());
    assert!(typed(&h, May::Sure, Place::System, 0, seen, &"a".repeat(64)).is_err());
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
    for label in ["view", "New link"] {
        assert_eq!(ask(&h, May::Change, Place::Service, 4, label, Key::Ok), Err("Password required"));
        assert!(ask(&h, May::Sure, Place::Service, 4, label, Key::Ok).is_ok(), "{label}");
    }
    assert_eq!(ask(&h, May::Sure, Place::Service, 4, "VLC, OBS", Key::Ok), Err(NOT_HERE));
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
    assert!(!show(&h, Place::Service, 3, "").contains("\"press\""));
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
    let end = seen[from..].find(']').map_or(seen.len(), |i| from + i);
    // no text of these pages has a brace in it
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
        assert_eq!(names, sections::of(h).iter().map(|s| s.0).collect::<Vec<_>>());
        let own = crate::list::page(h, &nav(place, at));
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
            let press = |key| crate::list::press(h, &nav(place, at), row.id, key);
            let does = [Key::Ok, Key::Right, Key::Left].iter().any(|k| !press(*k).is_empty());
            let can = ["go", "turn", "press", "most", "only"].iter().any(|what| got.contains(&format!("\"{what}\":")));
            let only_says = place == Place::Service && !row.value.is_empty() && matches!(press(Key::Ok)[..], [Wish::Ask { what: "press", .. }]);
            assert_eq!(can || only_says, does, "{place:?} {at} {:?}: it does something on the goggles, and here nothing says so", row.label);
            if row.turns {
                assert!(["\"turn\":1", "\"only\":", "\"most\":"].iter().any(|what| got.contains(what)), "{got}");
            }
            // a door on the goggles is one here
            match &press(Key::Ok)[..] {
                [Wish::Enter(place, at)] if !CLOSED.contains(place) => next.push((*place, *at)),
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
    assert!(show(&h, Place::Osd, 0, "").contains("OSD font, Betaflight"));
    // a radio is paired on the goggles only
    h.radios = vec![1];
    h.services.list[0].phase = Phase::Off;
    assert!(!show(&h, Place::Service, 0, "").contains("Pair radio"), "off");
    h.services.list[0].phase = Phase::On;
    let on = show(&h, Place::Service, 0, "");
    for (id, label, value) in [(1000, "Pair radio", ""), (1001, "Radio 1", "No signal")] {
        let row = objects(&on, "rows").into_iter().find(|r| r.contains(&format!("\"label\":\"{label}\""))).unwrap();
        assert!(row.contains("\"only\":\"On goggles only\"") && !row.contains("\"go\"") && !row.contains("\"press\""), "{row}");
        assert_eq!(wishes(&h, May::Sure, Place::Service, 0, Seen { id, label, value }, Key::Ok), Err(NOT_HERE));
    }
    // to be read only, as before
    let page = on;
    assert!(objects(&page, "rows").iter().all(|r| !r.contains("\"most\":") && !r.contains("\"turn\":") && !r.contains("\"press\":")), "{page}");
}

/// No link leads to the pages of a drone, and a request made by hand changes nothing on them: it would be the one that was last opened
/// on the goggles. Its buttons from the page may, while that page is open there
#[test]
fn a_drones_page_is_only_for_the_goggles() {
    let list = "craft=none||avata\ncraft=fpvos|CH 15|mini\n";
    let craft = |n| Home { fleet: crate::fleet::parse(list), craft: Some(n), ..installed() };
    let h = craft(1);
    assert_eq!(ask(&h, May::Sure, Place::Craft, 0, "Auto-connect", Key::Ok), Err(NOT_HERE));
    assert_eq!(ask(&h, May::Sure, Place::Craft, 0, "Receiver", Key::Ok), Err(NOT_HERE));
    // on all pages that a browser gets
    let mut drones = 0;
    for h in [craft(0), h] {
        for place in Place::LISTS {
            for at in 0..h.parts.list.len().max(3) {
                for row in &page(&h, place, at).rows {
                    let seen = Seen { id: row.id, label: row.label.as_deref().unwrap_or(""), value: &row.value };
                    for key in [Key::Left, Key::Right, Key::Ok] {
                        let all = crate::list::press(&h, &nav(place, at), row.id, key);
                        let changes = |w: &Wish| matches!(w, Wish::Keep(f) if f.crafts != h.fleet.crafts);
                        if all.iter().any(changes) {
                            drones += 1;
                            assert_eq!(wishes(&h, May::Sure, place, at, seen, key), Err(NOT_HERE), "{place:?} {:?}", row.label);
                        }
                    }
                }
            }
        }
    }
    assert!(drones > 5, "{drones}");
    // what is about no drone goes on
    let h = craft(0);
    assert!(ask(&h, May::Change, Place::Controls, 0, "Hold Back: stop receiver", Key::Ok).is_ok());
    assert!(ask(&h, May::Change, Place::Receivers, 0, "Auto-record, all receivers", Key::Ok).is_ok());
    let auto = crate::list::press(&h, &nav(Place::Craft, 0), row(&page(&h, Place::Craft, 0), "Auto-connect").id, Key::Ok);
    assert!(!auto.is_empty() && auto.iter().all(|w| crate::remote::may(&h, Place::Craft, 0, w)));
}

/// Power stands there, and nothing on it can be pressed
#[test]
fn what_only_the_goggles_do() {
    let h = installed();
    for row in objects(&show(&h, Place::Power, 0, ""), "rows") {
        assert!(row.contains("\"only\":\"On goggles only\"") && !row.contains("\"press\""), "{row}");
    }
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
