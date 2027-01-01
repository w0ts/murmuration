//! The page of the recordings, and a computer at the cable that has the card and lets go of it.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::thread::sleep;
use std::time::Duration;

use home_pages::cable_card::{Shown, To};
use home_pages::clips;
use home_pages::gallery;
use home_pages::home::Place;
use home_pages::recorded_by::Who;
use home_pages::slot::{Is, CARD};
use home_ui::{Key, Screen};

use super::web::ask;
use super::{later, press, Air, World};
use crate::App;

const NODE: &str = "dev/block/mmcblk1p1";
const LENT: &str = "sys/kernel/config/usb_gadget/g1/functions/mass_storage.0/lun.0/file";
const CABLE: &str = "sys/class/android_usb/android0/state";
const ASKED: &str = "run/card_asked";

/// The page is open, and nothing is on it. The card is there and the cable is in
fn page(w: &World, lent: &str) -> App {
    let mut sector = [0; 512];
    sector[3..11].copy_from_slice(b"EXFAT   ");
    for (name, text) in [(NODE, &sector[..]), (LENT, lent.as_bytes()), (CABLE, b"CONFIGURED\n"), ("proc/332/comm", b"vold\n"), ("proc/mounts", b"")] {
        fs::create_dir_all(w.0.join(name).parent().unwrap()).unwrap();
        fs::write(w.0.join(name), text).unwrap();
    }
    w.away(ASKED);
    let mut app = w.calm(Air::Nothing);
    app.place = Place::Clips;
    app.recordings.clips.list.clear();
    app
}

/// The card's first sector is read beside
fn on(app: &mut App, ms: i64) {
    for _ in 0..ms / 100 {
        later(app, 100);
        sleep(Duration::from_millis(2));
    }
}

/// Whether it was asked for since the last time
fn was_asked(w: &World) -> bool {
    fs::remove_file(w.0.join(ASKED)).is_ok()
}

pub fn taken(w: &World) {
    let mut app = page(w, "/dev/block/vold/sdcard0\n");
    on(&mut app, 10_000);
    assert_eq!((app.recordings.slot.is, was_asked(w)), (Is::AtTheComputer, false), "the computer has it");
    w.put(LENT, "\n");
    on(&mut app, 2000);
    assert!(!was_asked(w), "vold may be at it");
    on(&mut app, 2000);
    assert!(was_asked(w), "without a press");
    on(&mut app, 10_000);
    assert!(!was_asked(w), "only once");
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    on(&mut app, 1000);
    assert!(app.recordings.slot.is == Is::Ready && !app.recordings.clips.list.is_empty() && app.recordings.slot_trouble.is_empty());

    // vold checks it, for longer than usual, long after the computer let go of it: no page calls that an error
    let mut app = page(w, "\n");
    on(&mut app, 12_000);
    assert!(was_asked(w));
    fs::create_dir_all(w.0.join("proc/11757")).unwrap();
    w.put("proc/11757/comm", "exfatfsck\n");
    for _ in 0..125 {
        on(&mut app, 200);
        let status = app.meter.take(app.now, app.recordings.slot).into_iter().map(|r| r.value).collect::<Vec<_>>();
        let trouble = app.recordings.slot_trouble;
        let said = app.with_home(|h| (gallery::empty(h, trouble), h.slot.brief()));
        assert_eq!((said, status.contains(&"Error".to_string())), (("Mounting SD card".into(), "Checking"), false));
    }
    assert!(app.recordings.slot_trouble.is_empty() && !was_asked(w));
    fs::remove_dir_all(w.0.join("proc/11757")).unwrap();
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    on(&mut app, 1000);
    assert!(app.recordings.slot.is == Is::Ready && !app.recordings.clips.list.is_empty());

    // it does not come: a press asks again
    let mut app = page(w, "\n");
    on(&mut app, 4000);
    assert!(was_asked(w));
    on(&mut app, 21_000);
    assert!(!app.recordings.slot_trouble.is_empty() && !was_asked(w), "{:?}", app.recordings.slot);
    press(&mut app, Key::Ok);
    assert!(was_asked(w) && app.recordings.slot_trouble.is_empty());

    by_itself(w);
    [NODE, LENT, CABLE, "proc/mounts"].iter().for_each(|f| w.away(f));
}

/// Nobody looks at the recordings here
fn by_itself(w: &World) {
    let home = |lends: &str| {
        let mut app = page(w, "\n");
        fs::create_dir_all(w.0.join("data/tinkerglass/state")).unwrap();
        w.put("data/tinkerglass/state/usb_card", lends);
        app.look_at_card();
        app.place = Place::Home;
        app
    };
    // it stays in the goggles: taken back without a word, once
    let mut app = home("goggles");
    on(&mut app, 2000);
    assert!(!was_asked(w), "vold may be at it");
    on(&mut app, 2000);
    assert!(was_asked(w));
    on(&mut app, 30_000);
    assert!(!was_asked(w), "only once");
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    on(&mut app, 1000);
    assert_eq!((app.recordings.slot.is, app.notice.as_str()), (Is::Ready, ""));
    // it did not come. On another page the computer gets it and lets go of it again: that is a new reason to ask
    let mut app = home("goggles");
    on(&mut app, 30_000);
    assert!(was_asked(w));
    app.place = Place::System;
    on(&mut app, 5000);
    w.put(LENT, "/dev/block/vold/sdcard0\n");
    on(&mut app, 3000);
    w.put(LENT, "\n");
    on(&mut app, 5000);
    assert!(!was_asked(w), "nobody wants it there");
    app.place = Place::Home;
    on(&mut app, 4000);
    assert!(was_asked(w), "a new eject");
    // the computer's by choice: only when somebody wants the recordings, as in a browser
    let mut app = home("computer");
    on(&mut app, 10_000);
    assert_eq!((app.recordings.slot.is, was_asked(w)), (Is::LetGo, false));
    app.place = Place::System;
    // what is not mounted has no files
    let folders = ["DCIM", "OpenOFDM"].map(|f| (w.0.join(f), w.0.join(format!("away-{f}"))));
    folders.iter().for_each(|(here, away)| fs::rename(here, away).unwrap());
    let list = ask(w, &mut app, "change\nclips");
    assert!(list.contains("Mounting SD card") && list.contains("\"more\":true"), "{list}");
    on(&mut app, 1000);
    assert!(was_asked(w));
    on(&mut app, 25_000);
    let list = ask(w, &mut app, "change\nclips");
    assert!(!was_asked(w) && list.contains("SD card not available. Unplug USB") && list.contains("\"more\":false"), "{list}");
    folders.iter().for_each(|(here, away)| fs::rename(away, here).unwrap());
    // the computer has it: nobody takes it away
    let mut app = home("goggles");
    w.put(LENT, "/dev/block/vold/sdcard0\n");
    on(&mut app, 10_000);
    ask(w, &mut app, "change\nclips");
    on(&mut app, 5000);
    assert_eq!((app.recordings.slot.is, was_asked(w)), (Is::AtTheComputer, false));
    // a drone may be in the air: nobody asks, and nobody says that it is about to come
    for air in [Air::Lost, Air::Armed] {
        let mut app = home("goggles");
        w.air(air);
        on(&mut app, 3000);
        app.place = Place::Home;
        on(&mut app, 10_000);
        folders.iter().for_each(|(here, away)| fs::rename(here, away).unwrap());
        let list = ask(w, &mut app, "change\nclips");
        folders.iter().for_each(|(here, away)| fs::rename(away, here).unwrap());
        assert!(list.contains("SD card ejected") && list.contains("\"more\":false"), "{air:?} {list}");
        on(&mut app, 3000);
        assert_eq!((app.recordings.slot.is, was_asked(w)), (Is::LetGo, false), "{air:?}");
    }
    w.away("data/tinkerglass/state/usb_card");
}

/// "SD card on USB plugged" and "Hand SD card to computer now": what tgd is asked for, with one that only notes it
pub fn over_usb(w: &World) {
    const TGD: &str = "vendor/tinkerglass/current/bin/tgd";
    const TOLD: &str = "run/tgd_told";
    fs::create_dir_all(w.0.join(TGD).parent().unwrap()).unwrap();
    fs::create_dir_all(w.0.join("data/tinkerglass/state")).unwrap();
    let says = |code: u8| {
        let told = w.0.join(TOLD);
        w.put(TGD, &format!("#!/bin/sh\necho \"$*\" >>'{}'\necho 'no answer'\nexit {code}\n", told.display()));
        fs::set_permissions(w.0.join(TGD), fs::Permissions::from_mode(0o755)).unwrap();
    };
    let told = || {
        let text = fs::read_to_string(w.0.join(TOLD)).unwrap_or_default();
        w.away(TOLD);
        text
    };
    says(0);
    let mut app = page(w, "\n");
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    on(&mut app, 2000);
    assert!(app.cable_card() == Shown { lends: false, can_give: true, away: false }, "it stays in the goggles unless chosen otherwise");
    w.put("data/tinkerglass/state/usb_card", "computer");
    app.look_at_card();
    assert!(app.cable_card() == Shown { lends: true, can_give: true, away: false }, "what somebody chose before stays");
    app.card_over_usb(To::Once);
    assert_eq!(told(), "usb card once\n");
    app.card_over_usb(To::Goggles);
    assert_eq!(told(), "usb card goggles\n");
    w.put("data/tinkerglass/state/usb_card", "goggles");
    app.look_at_card();
    assert!(!app.cable_card().lends);
    w.away("data/tinkerglass/state/usb_card");

    says(1);
    app.card_over_usb(To::Goggles);
    assert_eq!((told().as_str(), app.notice.as_str()), ("usb card goggles\n", "No answer"));

    // a copy over the network: tgd sees the open file, and what it says is told
    app.card_over_usb(To::Once);
    assert_eq!((told().as_str(), app.notice.as_str()), ("usb card once\n", "No answer"));

    // others would lose it in the middle of a flight; the setting itself takes it from nobody
    w.air(Air::StateUnknown);
    later(&mut app, 3000);
    app.card_over_usb(To::Once);
    assert_eq!((told().as_str(), app.notice.as_str()), ("", "Not available: DJI drone on"));
    app.card_over_usb(To::Computer);
    assert_eq!(told(), "usb card computer\n");
    [NODE, LENT, CABLE, "proc/mounts", TGD].iter().for_each(|f| w.away(f));
}

/// Whether the web page's warning says that positions go with the recordings: by what is on the card, and never read while something flies
pub fn positions(w: &World) {
    const LATER: &str = "own/OpenOFDM/OFDM_0001.srt";
    const DJIS: &str = "own/DCIM/100MEDIA/DJI_0102.MOV";
    let mut app = page(w, "\n");
    // a card with one of Analog's and a lossless one
    ["own/DCIM/100MEDIA", "own/OpenOFDM"].iter().for_each(|d| fs::create_dir_all(w.0.join(d)).unwrap());
    let copy = |from: &str, to: &str| fs::copy(w.0.join(from), w.0.join(to)).unwrap();
    copy("DCIM/100MEDIA/DJI_0101.MOV", "own/DCIM/100MEDIA/DJI_0101.MOV");
    copy("OpenOFDM/OFDM_0001.cells", "own/OpenOFDM/OFDM_0001.cells");
    app.places.card = w.0.join("own/DCIM");
    let list = clips::load(&app.places.card).list;
    let analog = list.iter().find(|c| !c.is_beside()).unwrap();
    app.recordings.by.is_made_of(Who { engine: "analog".into(), ..Who::default() }, analog, &analog.movie(&app.places.card)).unwrap();
    w.put("proc/mounts", &format!("x {CARD} exfat rw 0 0\n"));
    // the card is listed again and again while Home is seen
    app.screen = Screen::unseen(c"home");
    app.place = Place::Home;
    let says = |app: &mut App| app.with_home(|h| !h.card.no_positions);
    assert!(says(&mut app), "nobody has looked");
    on(&mut app, 8000);
    assert!(!app.recordings.clips.list.is_empty() && !says(&mut app));
    app.recordings.clips.total += 1;
    assert!(says(&mut app), "one that is not in the list");
    app.recordings.clips.total -= 1;
    // a lossless one keeps its name
    w.put(LATER, "1\n00:00:00,000 --> 00:00:01,000\n20:14:05  HDZero R1  12.500000, 7.250000\n\n");
    on(&mut app, 8000);
    assert!(says(&mut app));
    app.place = Place::Service;
    assert!(says(&mut app), "on the page of the warning, too");
    w.away(LATER);
    app.recordings.positions.forget();
    w.air(Air::Armed);
    on(&mut app, 8000);
    assert!(says(&mut app) && app.recordings.positions.lacks_some(&app.recordings.clips.list), "not read in the air");
    w.air(Air::Nothing);
    on(&mut app, 8000);
    assert!(!says(&mut app), "without going to Home");
    // DJI's own, or one that nobody can tell about
    app.place = Place::Home;
    copy("DCIM/100MEDIA/DJI_0102.MOV", DJIS);
    on(&mut app, 8000);
    assert!(says(&mut app) && !app.recordings.positions.lacks_some(&app.recordings.clips.list));
    w.away(DJIS);
    on(&mut app, 8000);
    assert!(!says(&mut app));
    fs::remove_dir_all(w.0.join("own")).unwrap();
    w.away("proc/mounts");
}
