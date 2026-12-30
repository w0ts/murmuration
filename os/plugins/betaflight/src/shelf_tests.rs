use super::*;
use crate::fc::Identity;
use crate::testing::Folder;

const DIFF: &str = "batch start\ndefaults nosave\nset small_angle = 180\nsave";

fn about(craft: &str, date: &str) -> About {
    let fc = Identity {
        board: "F405".into(),
        version: "4.5.1".into(),
        ..Identity::default()
    };
    About::of(craft, &fc, date.into())
}

fn shelf(goggles: &Folder) -> Shelf {
    goggles.card();
    let shelf = Shelf::open(&goggles.0).unwrap();
    shelf.prepare().unwrap();
    shelf
}

#[test]
fn both_lists_are_there_and_no_other_file() {
    let goggles = Folder::new("shelf");
    let shelf = shelf(&goggles);
    let one = shelf
        .save(
            &about("Kestrel", "2026-12-30 00:21"),
            DIFF,
            "set a = 1\nsave",
        )
        .unwrap();
    let stem = "Kestrel_F405_4.5.1_2026-12-30_00-21";
    assert_eq!(one, format!("{stem}.txt"));
    assert_eq!(
        goggles.backups(),
        [format!("{stem}.txt"), format!("{stem}_dump.txt")]
    );
    assert_eq!(shelf.load(&one).unwrap().diff, DIFF);
    // a second one in the same minute takes no name away
    let two = shelf
        .save(&about("Kestrel", "2026-12-30 00:21"), DIFF, "save")
        .unwrap();
    assert_eq!(two, format!("{stem}-2.txt"));
    shelf
        .save(&about("Merlin", "2026-12-31 08:00"), DIFF, "save")
        .unwrap();
    fs::write(shelf.folder.join("other.txt"), "somebody else's").unwrap();
    let names: Vec<_> = shelf.list().unwrap().into_iter().map(|e| e.file).collect();
    assert_eq!(
        names,
        ["Merlin_F405_4.5.1_2026-12-31_08-00.txt", &two, &one].map(String::from)
    );
    assert!(
        shelf.load("other.txt").is_err()
            && shelf.load("../x.txt").is_err()
            && shelf.load("no.txt").is_err()
    );
}

#[test]
fn without_a_card_or_when_it_goes_nothing_is_left() {
    let goggles = Folder::new("shelf");
    goggles.no_card();
    let why = Shelf::open(&goggles.0).err().unwrap();
    assert_eq!(why, "No SD card");
    let shelf = shelf(&goggles);
    goggles.no_card();
    assert_eq!(
        shelf.save(&about("x", "d"), DIFF, "save").unwrap_err(),
        "No SD card"
    );
    assert!(goggles.backups().is_empty());
    assert!(shelf.prepare().is_err());
}

#[test]
fn a_card_that_takes_nothing_is_told() {
    use std::os::unix::fs::PermissionsExt;
    let goggles = Folder::new("shelf");
    let shelf = shelf(&goggles);
    let may = |mode| fs::set_permissions(&shelf.folder, fs::Permissions::from_mode(mode)).unwrap();
    may(0o500);
    let said = shelf.save(&about("x", "d"), DIFF, "save");
    may(0o700);
    assert_eq!(said.unwrap_err(), "SD card write error");
    assert!(goggles.backups().is_empty());
    let full = io::Error::from(ErrorKind::StorageFull);
    assert_eq!(shelf.told(&full), "SD card full");
    goggles.put("proc/mounts", "/dev/x /mnt/media_rw/sdcard0 exfat ro 0 0\n");
    assert_eq!(
        Shelf::open(&goggles.0).err().unwrap(),
        "SD card write error"
    );
}

#[test]
fn what_a_pulled_card_left_is_cleared() {
    let goggles = Folder::new("shelf");
    let shelf = shelf(&goggles);
    fs::write(shelf.folder.join("a_dump.txt.part"), "half").unwrap();
    fs::write(shelf.folder.join("keep.part"), "not ours").unwrap();
    shelf.prepare().unwrap();
    assert_eq!(goggles.backups(), ["keep.part"]);
}
