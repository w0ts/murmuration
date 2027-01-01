use super::*;
use crate::field::tests::choice;
use crate::field::{Field, Kind};
use crate::own_set::Own;
use crate::parts::tests::{part, parts};
use crate::testing::Folder;

fn analog() -> Parts {
    let switch = |key: &str| Field { kind: Kind::Switch, key: key.into(), value: "on".into(), ..Field::default() };
    parts(vec![part(
        "analog",
        vec![
            choice("bandwidth", "10 MHz", &["10 MHz", "20 MHz"]),
            switch("temporal_filter"),
            Field { kind: Kind::Number, key: "sharpness".into(), max: 4, step: 1, ..Field::default() },
        ],
    )])
}

fn drone(band: &str, picture: &[(&'static str, &str)]) -> Craft {
    let picture = picture.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
    let mut own = Own::default();
    own.number = 7;
    let own = own.with(What::Bandwidth, Some(Values::default().with("bandwidth", band))).with(What::Picture, Some(picture));
    Craft { source: Source::Analog, own, ..Craft::default() }
}

const RUN: Run = Run { boot: "b1", engine: "analog", channel: "R5" };

#[test]
fn as_the_receiver_reads_it() {
    let said = Said::of(&drone("20 MHz", &[("tones", "0 2 -1"), ("temporal_filter", "0"), ("sharpness", "3")]), &analog());
    let text = "boot=b1\nsource=analog\nchannel=R5\ndrone=7\nbandwidth=20 MHz\ntemporal_filter=0\nsharpness=3\ntones=0 2 -1\nend=1\n";
    assert_eq!(said.text(Source::Analog, RUN), text);
}

#[test]
fn one_bad_value_stays_out_alone() {
    let said = |band: &str, picture: &[(&'static str, &str)]| Said::of(&drone(band, picture), &analog());
    let bad = said("40 MHz", &[("tones", "0 11 0"), ("temporal_filter", "yes"), ("sharpness", "3"), ("antennas", "Best"), ("grain_level", "Low")]);
    assert_eq!((bad.band, bad.picture.iter().collect::<Vec<_>>()), (None, vec![("sharpness", "3")]));
    assert!(["", "1 2", "1 2 3 4", "a b c", "1  2 3"].iter().all(|t| said("", &[("tones", t)]).picture == Values::default()));
}

#[test]
fn for_this_run_only() {
    let d = Folder::new("drone-file");
    let root = d.path("");
    std::fs::create_dir_all(d.path("run/radio")).unwrap();
    assert_eq!(told(&root, Source::Analog, RUN), None);
    let said = Said { drone: 7, band: Some("20 MHz".into()), picture: Values::default() };
    store(&root, Source::Analog, RUN, &said).unwrap();
    let is = told(&root, Source::Analog, RUN).unwrap();
    assert_eq!((is.drone, is.band.as_deref()), (7, Some("20 MHz")));
    for other in [Run { boot: "b2", ..RUN }, Run { boot: "", ..RUN }, Run { engine: "fpvos", ..RUN }, Run { channel: "R6", ..RUN }] {
        assert_eq!(told(&root, Source::Analog, other), None, "{other:?}");
    }
    for n in 0..is.text.len() {
        d.put("run/radio/drone", &is.text[..n], 1);
        assert_eq!(told(&root, Source::Analog, RUN), None, "half written: {n}");
    }
    assert!(store(&root, Source::Analog, Run { boot: "", ..RUN }, &said).is_err());
    clear(&root).unwrap();
    clear(&root).unwrap();
    assert!(!path(&root).exists());
}
