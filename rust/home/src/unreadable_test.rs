//! Home's files that hold what the user has typed or chosen: over one that cannot be read nothing is written, and of a damaged one there is
//! a copy before the first write.

use std::fs;
use std::io;
use std::path::Path;

use home_ui::Key;

use crate::afresh::{File, Files, Is};
use crate::bar::Bar;
use crate::call::Secret;
use crate::first::{self, Focus, Line};
use crate::fleet::{self, Fleet};
use crate::home::{Home, Nav, Place, Wish};
use crate::list::{self, reach_test::installed};
use crate::look::Look;
use crate::notes::OnDisk;
use crate::osd_set::OsdSet;
use crate::testing::{Folder, Shapes};
use crate::tones::Tones;
use crate::transmitters::Transmitters;

type Store = Box<dyn Fn(&Path, &Path) -> io::Result<()>>;

/// One as Home writes it, a change that is loaded from what is there and written, and the two apart. Each with the root and the file
struct Kind {
    file: &'static str,
    whole: String,
    change: fn(&Path, &Path) -> io::Result<()>,
    of: File,
    late: fn(&Path, &Path) -> Store,
}

fn bar(root: &Path) -> Bar {
    let mut b = Bar::default();
    b.recorder.root = root.into();
    b.look_again();
    b
}

fn key(n: u8) -> Secret {
    Secret::new([n; 32]).unwrap()
}

fn kinds() -> [Kind; 5] {
    let list = "resume=0\ncraft=analog|R5|Kestrel\nown=1\ncraft=analog|F4|Merlin\n".to_owned();
    let osd = "clock=always\nplace=top\nhud=fpvos\n".to_owned();
    let radio = format!("radio=1|7|{}\nradio=2|9|{}\n", key(1).hex(), key(2).hex());
    [
        Kind {
            file: "data/home/aircraft",
            whole: list,
            change: |_, file| fleet::Fleet { hold: 3, ..fleet::load(file) }.numbered().store(file).map(drop),
            of: File::Drones,
            late: |_, file| {
                let f = fleet::load(file);
                Box::new(move |_, file| f.store(file).map(drop))
            },
        },
        Kind {
            file: "data/home/osd",
            whole: osd,
            change: |_, file| OsdSet::load(file).store(file),
            of: File::Osd,
            late: |_, file| {
                let set = OsdSet::load(file);
                Box::new(move |_, file| set.store(file))
            },
        },
        Kind {
            file: "data/analog/picture.conf",
            whole: "camera=2\n1=1 0 0\n2=0 3 0\n3=0 0 0\n4=0 0 0\n".into(),
            change: |root, _| Tones::load(root).step(0, 1).store(root),
            of: File::Picture,
            late: |root, _| {
                let t = Tones::load(root);
                Box::new(move |root, _| { t }.store(root))
            },
        },
        Kind {
            file: "data/open_ofdm/picture.conf",
            whole: Look([5, 110, 120, 100, 0]).text(),
            change: |root, _| bar(root).store_own(),
            of: File::Look,
            late: |root, _| {
                let b = bar(root);
                Box::new(move |_, _| b.store_own())
            },
        },
        Kind {
            file: "data/home/radios",
            whole: radio,
            change: |_, file| Transmitters::load(file).with(3, key(3)).store(file),
            of: File::Radios,
            late: |_, file| {
                let all = Transmitters::load(file).with(3, key(3));
                Box::new(move |_, file| all.clone().store(file))
            },
        },
    ]
}

fn folder(name: &str) -> Folder {
    let d = Folder::new(name);
    ["data/home", "data/analog", "data/open_ofdm"].iter().for_each(|f| fs::create_dir_all(d.path(f)).unwrap());
    d
}

fn beside(file: &Path, end: &str) -> std::path::PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(end);
    name.into()
}

#[test]
fn nothing_is_written_over_what_cannot_be_read() {
    for k in kinds() {
        // longer than any of them can be, and what a power cut leaves
        for bad in [(k.whole.clone() + &"x=y\n".repeat(5000)).into_bytes(), vec![0; 200], b"nothing\n".to_vec()] {
            let d = folder("unreadable");
            let (root, file) = (d.path(""), d.path(k.file));
            fs::write(&file, &bad).unwrap();
            assert!((k.change)(&root, &file).is_err(), "{}", k.file);
            assert_eq!((fs::read(&file).unwrap(), k.of.on_disk(&root)), (bad.clone(), OnDisk::Spoilt), "{}", k.file);
            // afresh: it is there under another name, and a new one begins
            k.of.start_afresh(&root).unwrap();
            assert_eq!((fs::read(beside(&file, ".broken")).unwrap(), k.of.on_disk(&root)), (bad, OnDisk::Missing));
            (k.change)(&root, &file).unwrap();
            // a second time nothing goes: this one can be read
            let now = fs::read(&file).unwrap();
            k.of.start_afresh(&root).unwrap();
            assert_eq!(fs::read(&file).unwrap(), now);
            // the next damaged one takes the place of no other
            fs::write(&file, b"again\n").unwrap();
            k.of.start_afresh(&root).unwrap();
            assert_eq!(fs::read(beside(&file, ".broken2")).unwrap(), b"again\n");
            assert_ne!(fs::read(beside(&file, ".broken")).unwrap(), b"again\n");
        }
        // what the storage does not give: as a folder. It is not moved, either
        let d = folder("not-given");
        let (root, file) = (d.path(""), d.path(k.file));
        fs::create_dir(&file).unwrap();
        assert_eq!(k.of.on_disk(&root), OnDisk::Unreadable);
        assert!((k.change)(&root, &file).is_err() && k.of.start_afresh(&root).is_err() && file.is_dir(), "{}", k.file);
    }
}

/// Cut off: what is left of it counts
#[test]
fn of_a_damaged_one_there_is_a_copy() {
    for k in kinds() {
        let cut = k.whole.as_bytes()[..k.whole.len() - 3].to_vec();
        for bad in [cut.clone(), [k.whole.as_bytes(), &[0; 40]].concat(), [k.whole.as_bytes(), b"\xff\xfe\n"].concat()] {
            let d = folder("damaged");
            let (file, root) = (d.path(k.file), d.path(""));
            fs::write(&file, &bad).unwrap();
            assert!(matches!(k.of.on_disk(&root), OnDisk::Damaged(_)), "{}", k.file);
            (k.change)(&root, &file).unwrap();
            let copy = beside(&file, ".broken");
            assert_eq!(fs::read(&copy).unwrap(), bad, "{}", k.file);
            // the next writes are over a whole one
            (k.change)(&root, &file).unwrap();
            assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 2, "{}", k.file);
            // the same again has its copy, another one gets its own
            fs::write(&file, &bad).unwrap();
            (k.change)(&root, &file).unwrap();
            assert!(!beside(&file, ".broken2").exists());
            let other = &cut[..cut.len() - 1];
            fs::write(&file, other).unwrap();
            (k.change)(&root, &file).unwrap();
            assert_eq!((fs::read(&copy).unwrap(), fs::read(beside(&file, ".broken2")).unwrap()), (bad, other.to_vec()), "{}", k.file);
        }
        // an empty one has nothing to be kept
        let d = folder("empty");
        let file = d.path(k.file);
        fs::write(&file, "").unwrap();
        (k.change)(&d.path(""), &file).unwrap();
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "{}", k.file);
    }
}

/// Loaded before it could be read, written when it can be: what is on the disk is not in the memory
#[test]
fn what_was_not_known_is_never_written() {
    for k in kinds() {
        let d = folder("late");
        let (root, file) = (d.path(""), d.path(k.file));
        fs::create_dir(&file).unwrap();
        let store = (k.late)(&root, &file);
        fs::remove_dir(&file).unwrap();
        fs::write(&file, &k.whole).unwrap();
        assert!(store(&root, &file).is_err(), "{}", k.file);
        assert_eq!(fs::read_to_string(&file).unwrap(), k.whole);
    }
}

/// Good when it was loaded, and damaged since: the write looks at what is there now, not at what was
#[test]
fn what_is_damaged_later_is_not_written_over() {
    for k in kinds() {
        let begun = || {
            let d = folder("later");
            let (root, file) = (d.path(""), d.path(k.file));
            fs::write(&file, &k.whole).unwrap();
            let store = (k.late)(&root, &file);
            (d, root, file, store)
        };
        for bad in [vec![0; 200], b"nothing\n".to_vec(), (k.whole.clone() + &"x=y\n".repeat(5000)).into_bytes()] {
            let (_d, root, file, store) = begun();
            fs::write(&file, &bad).unwrap();
            assert!(store(&root, &file).is_err(), "{}", k.file);
            assert_eq!((fs::read(&file).unwrap(), beside(&file, ".broken").exists()), (bad, false), "{}", k.file);
        }
        // the storage does not give it any more
        let (_d, root, file, store) = begun();
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(store(&root, &file).is_err() && file.is_dir(), "{}", k.file);
        // cut off: there is a copy first
        let (_d, root, file, store) = begun();
        let cut = &k.whole.as_bytes()[..k.whole.len() - 3];
        fs::write(&file, cut).unwrap();
        store(&root, &file).unwrap();
        assert_eq!(fs::read(beside(&file, ".broken")).unwrap(), cut, "{}", k.file);
    }
}

#[test]
fn whole_ones_have_no_copy() {
    for k in kinds() {
        let d = folder("whole");
        let file = d.path(k.file);
        (k.change)(&d.path(""), &file).unwrap();
        fs::write(&file, &k.whole).unwrap();
        (k.change)(&d.path(""), &file).unwrap();
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1, "{}", k.file);
    }
}

/// What the lost drones kept for themselves would go with the next write, too
#[test]
fn with_a_damaged_list_the_drones_own_values_are_copied() {
    let d = folder("damaged-own");
    let (file, own) = (d.path("data/home/aircraft"), d.path("data/home/aircraft.own"));
    let values = "own=1\nof=analog|Kestrel\npicture=1\npicture.tones=0 2 -1\n";
    fs::write(&file, "resume=0\ncraft=analog|F4|Mer").unwrap();
    fs::write(&own, values).unwrap();
    fleet::load(&file).numbered().store(&file).unwrap();
    assert_eq!(fs::read_to_string(beside(&own, ".broken")).unwrap(), values);
}

/// The keys are for nobody else, in the copy either
#[test]
fn the_copy_of_the_keys_is_ours_alone() {
    use std::os::unix::fs::PermissionsExt;
    let d = folder("damaged-keys");
    let file = d.path("data/home/radios");
    fs::write(&file, "radio=1|7|5a").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    Transmitters::load(&file).with(3, key(3)).store(&file).unwrap();
    assert_eq!(fs::metadata(beside(&file, ".broken")).unwrap().permissions().mode() & 0o777, 0o600);
}

/// Without its list the first page is not the one of somebody who has no drone
#[test]
fn the_pages_say_so() {
    let words = |h: &Home| {
        let mut c = Shapes::default();
        // the plus has a tip only while it is chosen
        first::draw(&mut c, h, Focus { line: Line::Receiver, ..Focus::default() }, "", None);
        c.words().iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()
    };
    let has = |h: &Home, what: &str| words(h).iter().any(|w| w == what);
    let with = |is: Is| {
        let fleet = Fleet { own_file: fleet::OwnFile::NoList, ..Fleet::default() };
        let mut files = Files::default();
        files.0[File::Drones as usize] = is;
        Home { fleet, files, ..installed() }
    };
    assert!(has(&Home::default(), "Add drone") && !words(&Home::default()).iter().any(|w| w.contains("readable") || w.contains("damaged")));
    let nav = Nav { place: Place::New, ..Nav::default() };
    for (is, said) in [(Is::Unread, "Drones not readable"), (Is::Spoilt, "Drone list damaged")] {
        let h = with(is);
        assert!(has(&h, said) && !has(&h, "Add drone"), "{:?}", words(&h));
        let page = list::page(&h, &nav);
        assert_eq!(
            (&*page.note, page.rows.iter().filter(|r| !r.is_off).map(|r| r.label.as_deref().unwrap()).collect::<Vec<_>>()),
            (said, if is == Is::Spoilt { vec!["Start afresh"] } else { vec![] })
        );
        assert!(page.rows.iter().filter(|r| r.is_off).all(|r| list::press(&h, &nav, r.id, Key::Ok).is_empty()));
    }
    let cut = Home { fleet: Fleet { is_damaged: true, ..fleet::parse("craft=none||mini\n") }, ..installed() };
    assert!(has(&cut, "Drone list damaged") && has(&cut, "mini"));
    // the question: only as long as it is damaged
    let h = with(Is::Spoilt);
    let row = list::page(&h, &nav).rows.last().unwrap().id;
    assert_eq!(list::press(&h, &nav, row, Key::Ok), [Wish::Enter(Place::Afresh, 0)]);
    let ask = Nav { place: Place::Afresh, ..Nav::default() };
    let rows: Vec<_> = list::page(&h, &ask).rows.iter().map(|r| r.id).collect();
    assert_eq!(
        (list::press(&h, &ask, rows[0], Key::Ok), list::press(&h, &ask, rows[1], Key::Ok)),
        (vec![Wish::Leave], vec![Wish::Afresh(File::Drones), Wish::Leave])
    );
    assert!(list::page(&with(Is::Unread), &ask).rows.is_empty() && list::press(&with(Is::Unread), &ask, rows[1], Key::Ok).is_empty());
}
