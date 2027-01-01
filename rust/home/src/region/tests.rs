use super::*;
use crate::field::tests::choice;
use crate::testing::Folder;

const ALL: [&str; 4] = ["25 mW", "Up to 100 mW", "Up to 200 mW", "Up to 500 mW"];
const HEADER: &str = include_str!("../../../../forks/fpvos/include/fpvos_region.h");

pub(crate) fn here(djis: &str, hand: Option<Zone>) -> Here {
    Here { djis: djis.into(), hand, ..Here::default() }
}

/// With a file that is not as it was written
pub(crate) fn invalid(djis: &str) -> Here {
    Here { is_invalid: true, ..here(djis, None) }
}

/// DJI's file as the goggles have it
pub(crate) fn djis(country: &[u8; 2]) -> Vec<u8> {
    let mut bytes = vec![0u8; 0x60];
    bytes[..4].copy_from_slice(b"SDRH");
    bytes[0x52..0x54].copy_from_slice(country);
    bytes
}

#[test]
fn no_more_than_allowed() {
    for saved in ALL {
        let f = fit(&choice(POWER, saved, &ALL), 25);
        assert_eq!((&*f.value, f.choices.len(), &*f.help, f.next(true).as_deref()), ("25 mW", 1, LIMITED, Some("25 mW")), "{saved}");
        assert_eq!(fit(&f, 25), f);
        let there = choice(POWER, saved, &ALL);
        assert_eq!(fit(&there, 1000), there, "{saved}");
    }
    assert_eq!(fit(&choice(POWER, "Up to 500 mW", &ALL), 200).value, "Up to 200 mW");
    assert_eq!(fit(&choice(POWER, "25 mW", &ALL), 200).value, "25 mW");
}

/// The choices come back with a region that allows them, and what counts with them
#[test]
fn there_and_back() {
    let d = Folder::new("region-look");
    let (cali, hand) = (d.path("cp"), d.path("data/region"));
    fs::write(&cali, djis(b"CN")).unwrap();
    let (width, power) = (choice(WIDTH, "40 MHz", &["20 MHz", "40 MHz"]), choice(POWER, "Up to 500 mW", &ALL));
    let first = look(&cali, &hand);
    let cut = first.cut(&power);
    assert_eq!((&*cut.value, cut.choices.len(), first.country(), first.hand, first.cut(&width)), ("25 mW", 1, "CN", None, width));
    choose(&hand, Some(Zone::Usa)).unwrap();
    let second = look(&cali, &hand);
    assert_eq!((&second.cut(&power), second.hand, second.limits().mw), (&power, Some(Zone::Usa), 1000));
    choose(&hand, None).unwrap();
    choose(&hand, None).unwrap(); // it is gone already
    let third = look(&cali, &hand);
    assert_eq!((&*third.cut(&power).value, third.hand), ("25 mW", None));
    let unknown = look(&d.path("none"), &hand);
    assert_eq!((unknown.country(), &*unknown.cut(&power).value), ("unknown", "25 mW"));
    // why there is none stays as it is
    let none = choice(POWER, "fpvOS off", &[]);
    assert_eq!(third.cut(&none), none);
}

/// A folder that cannot be opened cannot be synced either: then it is not said to be done, and DJI's file counts
#[test]
fn it_outlasts_a_power_cut() {
    use std::os::unix::fs::PermissionsExt;
    let d = Folder::new("region-sync");
    let file = d.path("own/region");
    choose(&file, None).unwrap(); // no folder yet
    choose(&file, Some(Zone::Usa)).unwrap();
    let mode = |mode| fs::set_permissions(file.parent().unwrap(), fs::Permissions::from_mode(mode)).unwrap();
    mode(0o300);
    let (gone, was) = (choose(&file, None), file.exists());
    let (set, is) = (choose(&file, Some(Zone::Usa)), file.exists());
    mode(0o700);
    assert!(gone.is_err() && !was, "after the delete");
    assert!(set.is_err() && !is, "after the rename");
}

#[test]
fn the_old_one_stays_when_saving_fails() {
    use std::os::unix::fs::PermissionsExt;
    let d = Folder::new("region-kept");
    let file = d.path("own/region");
    choose(&file, Some(Zone::Europe)).unwrap();
    let mode = |mode| fs::set_permissions(file.parent().unwrap(), fs::Permissions::from_mode(mode)).unwrap();
    for m in [0o500, 0o300] {
        mode(m);
        let set = choose(&file, Some(Zone::Usa));
        mode(0o700);
        assert!(set.is_err() && chosen(&file) == Some(Zone::Europe), "{m:o}");
    }
    fs::create_dir(file.with_extension("new")).unwrap();
    assert!(choose(&file, Some(Zone::Usa)).is_err() && chosen(&file) == Some(Zone::Europe));
    fs::remove_dir(file.with_extension("new")).unwrap();
    choose(&file, Some(Zone::Usa)).unwrap();
    assert_eq!(chosen(&file), Some(Zone::Usa));
}

#[test]
fn only_the_file_that_was_written_here_counts() {
    let d = Folder::new("region-hand");
    let (file, copy) = (d.path("deep/region"), d.path("copy"));
    assert_eq!(chosen(&file), None);
    for zone in Zone::ALL {
        choose(&file, Some(zone)).unwrap();
        assert_eq!(chosen(&file), Some(zone));
    }
    choose(&file, Some(Zone::Usa)).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    fs::copy(&file, &copy).unwrap();
    assert_eq!(chosen(&copy), None, "a copy");
    fs::remove_file(&file).unwrap();
    fs::copy(&copy, &file).unwrap();
    assert_eq!(chosen(&file), None, "brought back");
    let ino = fs::metadata(&file).unwrap().ino();
    let at: i64 = text.trim_end().rsplit(' ').next().unwrap().parse().unwrap();
    let put = |text: String| fs::write(&file, text).unwrap();
    put(format!("USA and Canada\n{ino} {}\n", at - 3600));
    assert_eq!(chosen(&file), None, "written over the old one, later");
    put(format!("USA and Canada\n{ino} {}\n", at + 3600));
    assert_eq!(chosen(&file), None, "from the future");
    for bad in ["", "\n", "USA and Canada", "USA and Canada\n", "USA and Canada\nx y\n"] {
        put(bad.into());
        assert_eq!(chosen(&file), None, "{bad:?}");
    }
    for name in ["Mars", "usa and canada", "DJI region file", ""] {
        put(format!("{name}\n{ino} {at}\n"));
        assert_eq!(chosen(&file), None, "{name:?}");
    }
    put("U".repeat(5000));
    assert_eq!(chosen(&file), None);
    // where it cannot be saved nothing counts, and it says so
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(choose(&file, Some(Zone::Usa)).is_err() && chosen(&file).is_none());
}

#[test]
fn the_channels() {
    let channels = |h: &Here| Source::Fpvos.about().channels[0].iter().map(|c| h.limits().width(c.mhz)).collect::<Vec<_>>();
    let wide = choice(WIDTH, "40 MHz", &["20 MHz", "40 MHz"]);
    for (country, hand, widths, said) in [
        ("DE", None, [20, 40, 40, 40], "CH 23: 20 MHz"),
        ("US", None, [20, 40, 40, 20], "CH 23, CH 15: 20 MHz"),
        ("CN", None, [20, 40, 40, 20], "CH 23, CH 15: 20 MHz"),
        ("", None, [20, 40, 40, 20], "CH 23, CH 15: 20 MHz"),
        ("CN", Some(Zone::Europe), [20, 40, 40, 40], "CH 23: 20 MHz"),
        ("DE", Some(Zone::Other), [20, 40, 40, 20], "CH 23, CH 15: 20 MHz"),
    ] {
        let h = here(country, hand);
        assert_eq!((channels(&h), &*h.narrows(&wide)), (widths.to_vec(), said), "{country} {hand:?}");
    }
    let h = here("CN", None);
    assert_eq!((h.note(5839), h.note(5805), h.note(5900)), ("Region limit: 20 MHz wide", "", "Outside region band"));
    assert_eq!((&*h.narrows(&choice(WIDTH, "20 MHz", &[])), &*h.narrows(&choice(POWER, "40 MHz", &[]))), ("", ""));
}

#[test]
fn as_the_manifest_has_it() {
    let text = include_str!("../../../../forks/fpvos/mod.json");
    assert!(ALL.iter().all(|c| milliwatts(c).is_some()));
    // only its session has them (fpvos/held.rs)
    assert!([POWER, WIDTH].iter().all(|key| !text.contains(&format!("\"{key}\": {{"))));
    // Home shows every setting of the manifest. The authors' "FCC power" is none of ours: the region says it (layer/manifest.json)
    assert!(!text.contains("fcc_power"));
}

/// It is written here and read there
#[test]
fn the_same_as_the_receiver() {
    let lists = [("1W", ONE_WATT.join(" ")), ("EU", EUROPE.into())];
    assert!(lists.iter().all(|(name, list)| HEADER.contains(&format!("#define FPVOS_REGION_{name} {list:?}\n"))));
    let names: Vec<_> = Zone::ALL.iter().zip(["DE", "US", "--"]).map(|(z, cc)| format!("{{ {:?}, {cc:?} }}", z.name())).collect();
    assert!(HEADER.contains(&format!("k_fpvos_region_hand[] = {{ {} }};", names.join(", "))));
    assert!(HEADER.contains(&format!("#define FPVOS_REGION_SLACK_S {SLACK_S}\n")) && HEADER.contains("#define FPVOS_REGION_FILE \"region\"\n"));
    for z in Zone::ALL {
        let l = z.limits();
        assert!(HEADER.contains(&format!("(fpvos_region){{ {}, {}, {} }}", l.mw, l.from, l.to)), "{z:?}");
    }
    assert_eq!(
        (CHOSEN, Zone::of("GB"), Zone::of("PR"), Zone::of("G")),
        (&*format!("{}/fpvos/region", home_ui::contract::PATH_DATA), Zone::Europe, Zone::Usa, Zone::Other)
    );
    let folder = FILE.strip_suffix("/cp_nvram.bin").unwrap();
    let paths = std::fs::read_to_string(concat!(env!("TG_SRC"), "/device/sdk/tg_contract.h")).unwrap();
    assert!(paths.contains(&format!("#define TG_PATH_RADIO_CALIBRATION {folder:?}")));
}

/// DJI's may be looser than what was chosen
#[test]
fn the_lowest_with_an_invalid_file() {
    let d = Folder::new("region-invalid");
    let (cali, file) = (d.path("cp"), d.path("region"));
    let now = || look(&cali, &file);
    for cc in [b"US", b"DE", b"CN"] {
        fs::write(&cali, djis(cc)).unwrap();
        let none = now();
        assert_eq!((none.is_invalid, none.limits(), none.counts()), (false, none.djis_limits(), "DJI region file"), "{cc:?}");
        for bad in ["", "Europe", "Europe\n", "Europe\n1 2\n"] {
            fs::write(&file, bad).unwrap();
            let r = now();
            assert_eq!((r.is_invalid, r.hand, r.limits(), r.counts()), (true, None, Zone::Other.limits(), "lowest limits"), "{cc:?} {bad:?}");
        }
        choose(&file, Some(Zone::Europe)).unwrap();
        assert_eq!((now().is_invalid, now().limits(), now().counts()), (false, Zone::Europe.limits(), "Europe"));
        choose(&file, None).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(now().is_invalid, "not even a file");
        fs::remove_dir(&file).unwrap();
        std::os::unix::fs::symlink(&file, &file).unwrap();
        assert!(now().is_invalid, "it cannot be read");
        fs::remove_file(&file).unwrap();
    }
    assert!(HEADER.contains("k_fpvos_region_bad = { \"region file invalid\", \"--\" };"));
    let r = here("US", Some(Zone::Usa));
    assert_eq!(Here { is_invalid: true, ..r }.limits(), Zone::Other.limits());
}

#[test]
fn where_the_goggles_are() {
    let d = Folder::new("region");
    let file = d.path("cp_nvram.bin");
    let most = |file: &Path| Zone::of(&country(file).unwrap_or_default()).limits().mw;
    assert_eq!(most(&file), 25, "no file");
    for (cc, mw) in [(b"US", 1000), (b"ca", 1000), (b"PR", 1000), (b"DE", 25), (b"CN", 25), (b"U1", 25), (b"\0\0", 25)] {
        fs::write(&file, djis(cc)).unwrap();
        assert_eq!(most(&file), mw, "{cc:?}");
    }
    let mut bytes = djis(b"US");
    fs::write(&file, &bytes[..0x53]).unwrap();
    assert_eq!(most(&file), 25, "cut off");
    bytes[0] = b'X';
    fs::write(&file, &bytes).unwrap();
    assert_eq!(most(&file), 25, "another file");
}
