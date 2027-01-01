use std::fs;

use super::*;
use crate::fleet::{load, parse, Fleet, OwnFile, Saved};
use crate::testing::Folder;

fn values(all: &[(&'static str, &str)]) -> Values {
    all.iter().map(|(k, v)| (*k, (*v).to_owned())).collect()
}

fn band(mhz: &str) -> Own {
    Own::default().with(What::Bandwidth, Some(values(&[("bandwidth", mhz)])))
}

fn craft(name: &str, own: Own) -> Craft {
    Craft { source: Source::Analog, channel: "R5".into(), name: name.into(), own, ..Craft::default() }
}

fn fleet(crafts: Vec<Craft>) -> Fleet {
    Fleet { crafts, ..Fleet::default() }.numbered()
}

fn mhz(f: &Fleet) -> Vec<&str> {
    f.crafts.iter().map(|c| c.own.get(What::Bandwidth).and_then(|v| v.get("bandwidth")).unwrap_or("-")).collect()
}

/// Kept, and there again after a restart
fn kept(d: &Folder, f: &Fleet) -> Fleet {
    f.store(&d.path("aircraft")).unwrap();
    load(&d.path("aircraft"))
}

/// Written by a version from before: the lines that it does not know are gone from the list, and it never touches the other file
fn older_writes(d: &Folder, change: impl Fn(String) -> String) {
    let text = fs::read_to_string(d.path("aircraft")).unwrap();
    let known: String = text.lines().filter(|l| !l.starts_with("own=")).map(|l| format!("{l}\n")).collect();
    fs::write(d.path("aircraft"), change(known)).unwrap();
}

#[test]
fn kept_and_read_again() {
    let d = Folder::new("own-kept");
    let picture = values(&[("tones", "0 2 -1"), ("sharpness", "3")]);
    let own = band("20 MHz").with(What::Picture, Some(picture)).with(What::Osd, Some(values(&[("battery", "change")])));
    let f = fleet(vec![craft("a", own), craft("b", Own::default()), craft("c|d", band("10 MHz"))]);
    assert_eq!(kept(&d, &f), f);
    assert_eq!(f.crafts.iter().map(|c| c.own.number).collect::<Vec<_>>(), [1, 0, 2]);
    let text = fs::read_to_string(d.path("aircraft.own")).unwrap();
    assert!(text.starts_with("own=1\nof=analog|a\nbandwidth=1\nbandwidth.bandwidth=20 MHz\npicture=1\npicture.tones=0 2 -1\n"), "{text}");
    // a list of which nothing is kept has no such file
    let e = Folder::new("own-none");
    kept(&e, &fleet(vec![craft("a", Own::default())]));
    assert!(!e.path("aircraft.own").exists());
}

/// Renamed, moved, removed, another receiver
#[test]
fn they_stay_with_their_drone() {
    let d = Folder::new("own-stay");
    let f = kept(&d, &fleet(vec![craft("a", band("10 MHz")), craft("a", band("20 MHz")), craft("b", Own::default())]));
    assert_eq!(mhz(&f), ["10 MHz", "20 MHz", "-"], "two with the same name");
    let f = kept(&d, &f.with(0, Craft { name: "z".into(), channel: "E1".into(), ..f.crafts[0].clone() }));
    assert_eq!(mhz(&f), ["10 MHz", "20 MHz", "-"]);
    let f = kept(&d, &f.moved(&[0, 1, 2], 1, 0));
    assert_eq!((mhz(&f), &*f.crafts[0].name), (vec!["20 MHz", "10 MHz", "-"], "a"));
    let f = kept(&d, &f.without(0));
    assert_eq!(mhz(&f), ["10 MHz", "-"]);
    // a new one with the name of the one that was removed has nothing of it
    let f = kept(&d, &f.with(2, craft("a", Own::default())));
    assert_eq!(mhz(&f), ["10 MHz", "-", "-"]);
    let text = fs::read_to_string(d.path("aircraft.own")).unwrap();
    assert_eq!(text.matches("own=").count(), 1, "{text}");
}

/// Whoever copies a drone, or its number in the file: the values belong to the first one, and get no second owner
#[test]
fn a_number_is_there_once() {
    let one = craft("a", Own { number: 3, ..band("20 MHz") });
    let f = fleet(vec![one.clone(), Craft { name: "b".into(), ..one }]);
    assert_eq!(f.crafts.iter().map(|c| c.own.number).collect::<Vec<_>>(), [3, 4]);
    let list = parse("craft=analog|R5|a\nown=3\ncraft=analog|R5|b\nown=3\ncraft=fpvos|CH 15|c\nown=3\n").crafts;
    let file = "own=3\nof=analog|a\nbandwidth=1\nbandwidth.bandwidth=20 MHz\n";
    assert_eq!(mhz(&Fleet { crafts: joined(list, file), ..Fleet::default() }), ["20 MHz", "-", "-"]);
    let of_another = parse("craft=fpvos|CH 15|a\nown=3\n").crafts;
    assert_eq!(joined(of_another, file)[0].own, Own::default(), "its receiver was another one");
}

#[test]
fn an_older_version_wrote_the_list() {
    let d = Folder::new("own-older");
    let f = fleet(vec![craft("a", band("20 MHz")), craft("b", band("10 MHz")), craft("b", band("20 MHz"))]);
    kept(&d, &f);
    older_writes(&d, |t| t);
    assert_eq!(mhz(&load(&d.path("aircraft"))), ["20 MHz", "-", "-"], "of two with one name nobody knows which");
    // renamed there, and another one has its name
    kept(&d, &fleet(vec![craft("a", band("20 MHz")), craft("c", Own::default())]));
    older_writes(&d, |t| t.replace("|a\n", "|x\n"));
    assert_eq!(mhz(&load(&d.path("aircraft"))), ["-", "-"]);
    // another receiver
    kept(&d, &fleet(vec![craft("a", band("20 MHz"))]));
    older_writes(&d, |t| t.replace("analog|R5|a", "fpvos|CH 15|a"));
    assert_eq!(mhz(&load(&d.path("aircraft"))), ["-"]);
}

#[test]
fn a_file_that_is_missing_or_broken() {
    let d = Folder::new("own-broken");
    let f = fleet(vec![craft("a", band("20 MHz")), craft("b", band("10 MHz"))]);
    let text = own_text(&d, &f);
    fs::remove_file(d.path("aircraft.own")).unwrap();
    let without = load(&d.path("aircraft"));
    assert_eq!((mhz(&without), without.crafts.len()), (vec!["-", "-"], 2));
    let with = |text: &[u8]| {
        fs::write(d.path("aircraft.own"), text).unwrap();
        load(&d.path("aircraft"))
    };
    assert_eq!(mhz(&with(&vec![b'x'; 20_000])), ["-", "-"], "longer than it may be");
    assert_eq!(mhz(&with(&[0xff, 0, b'=', 10, 7])), ["-", "-"]);
    // cut off anywhere: never a value that was not there, nor another drone's
    for n in 0..text.len() {
        let f = with(&text.as_bytes()[..n]);
        assert!(mhz(&f).iter().zip(["20 MHz", "10 MHz"]).all(|(is, was)| *is == "-" || was.starts_with(is)), "{n}: {:?}", mhz(&f));
    }
    // a number that is none: what follows belongs to nobody
    assert_eq!(mhz(&with(text.replace("own=2", "own=x").as_bytes())), ["20 MHz", "-"]);
    assert_eq!(mhz(&with(text.replace("own=2", "own=1").as_bytes())), ["20 MHz", "-"]);
}

fn own_text(d: &Folder, f: &Fleet) -> String {
    kept(d, f);
    fs::read_to_string(d.path("aircraft.own")).unwrap()
}

/// Of a later version: a value more, and a switch more
#[test]
fn what_is_not_known_stays() {
    let d = Folder::new("own-later");
    let f = fleet(vec![craft("a", band("20 MHz").with(What::Osd, Some(values(&[("size", "large")]))))]);
    let text = own_text(&d, &f).replace("osd.size=large\n", "osd.size=large\nosd.hud=fpvos\nvoice=1\nvoice.words=few\n");
    fs::write(d.path("aircraft.own"), &text).unwrap();
    let f = load(&d.path("aircraft"));
    assert_eq!(f.crafts[0].own.get(What::Osd).unwrap().get("hud"), Some("fpvos"));
    assert_eq!(own_text(&d, &f.with(0, Craft { name: "b".into(), ..f.crafts[0].clone() })), text.replace("|a\n", "|b\n"));
}

/// As much as there can be fits in both files, and the list stays one that older versions can read
#[test]
fn as_much_as_there_can_be() {
    let d = Folder::new("own-full");
    let all: Values = (0..30).fold(Values::default(), |v, i| v.with(&format!("a_setting_{i}"), "a value as long as one"));
    let own =
        What::ALL.into_iter().fold(Own::default(), |own, w| own.with(w, Some(if w == What::Osd { all.clone() } else { values(&[("tones", "-10 -10 -10")]) })));
    let f = fleet((0..MOST).map(|i| craft(&format!("a name with 24 letters {i}")[..24], own.clone())).collect());
    assert_eq!(kept(&d, &f), f);
    // what cannot be a line stays out, and does no harm to the others
    let odd = values(&[("a", "1\n own=9"), ("b=", "1"), ("", "1"), ("c", "2")]);
    assert_eq!(odd, values(&[("c", "2")]));
}

/// Too long, no text or no such lines: it stays as it is, and the list alone can be saved
#[test]
fn nobody_writes_over_what_cannot_be_read() {
    let d = Folder::new("own-unreadable");
    let f = fleet(vec![craft("a", band("20 MHz")), craft("b", Own::default())]);
    let text = own_text(&d, &f);
    let (list, own) = (d.path("aircraft"), d.path("aircraft.own"));
    let long = format!("{text}{}", "x=y\n".repeat(5000)).into_bytes();
    for bad in [long, [text.as_bytes(), &[0xff]].concat(), b"nothing\n".to_vec()] {
        f.store(&list).unwrap();
        fs::write(&own, &bad).unwrap();
        let read = load(&list);
        assert_eq!((read.own_file, mhz(&read), read.crafts[0].own.number), (OwnFile::Unreadable, vec!["-", "-"], 1));
        // a photo, a name: the list is saved, and still knows which values are whose
        let new = read.with(1, craft("c", band("10 MHz"))).numbered();
        new.store(&list).unwrap();
        assert_eq!((fs::read(&own).unwrap(), load(&list).crafts[1].name.as_str()), (bad.clone(), "c"));
        // one that knew its values before: not over it, either, and names are saved all the same. The values are still known
        let named = f.with(1, craft("d", Own::default()));
        assert_eq!((named.store(&list).unwrap(), mhz(&named), load(&list).crafts[1].name.as_str()), (Saved::ListOnly, vec!["20 MHz", "-"], "d"));
        assert_eq!((fs::read(&own).unwrap(), read.read_again(&list)), (bad, None));
        new.store(&list).unwrap();
        fs::write(&own, &text).unwrap();
        assert_eq!(mhz(&new.read_again(&list).unwrap()), ["20 MHz", "-"], "it can be read again");
        assert_eq!(load(&list).read_again(&list), None, "nothing to read again");
        fs::remove_file(&own).unwrap();
    }
    // the list itself cannot be read: whose they are is not known
    fs::write(&own, &text).unwrap();
    fs::write(&list, vec![b'x'; 5000]).unwrap();
    let none = load(&list);
    assert_eq!(none.own_file, OwnFile::NoList);
    assert!(none.with(0, craft("n", band("10 MHz"))).numbered().store(&list).is_err());
    assert_eq!((fs::read_to_string(&own).unwrap(), fs::read(&list).unwrap().len()), (text, 5000));
}
