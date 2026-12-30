use std::time::Instant;

use super::*;
use crate::msp::command::EEPROM_WRITE;
use crate::testing::{until, Betaflight, Folder};
use crate::values::Values;
use crate::work::{Edit, Full, Order, Seen, Task, Work};

const ANGLE: &str = "set small_angle = 180";
const DELAY: &str = "set failsafe_delay = 20";

struct Bench {
    goggles: Folder,
    fc: Betaflight,
    work: Work,
}

fn saved(fc: &Betaflight) -> Vec<String> {
    let all = fc.state().cli.saved.clone();
    all.into_values().filter(|l| l != "feature -GPS").collect()
}

impl Bench {
    /// With one setting that is not the default.
    fn new() -> Self {
        let goggles = Folder::new("full");
        goggles.nothing_in_the_air();
        goggles.card();
        let fc = Betaflight::new();
        fc.state().cli.has(ANGLE);
        let work = Work::start(goggles.0.clone(), goggles.0.clone()).unwrap();
        fc.plug(&goggles);
        let b = Bench { goggles, fc, work };
        b.until_connected();
        b
    }
    fn until_connected(&self) {
        until("connected", || self.seen().craft.is_some());
    }
    fn seen(&self) -> Seen {
        self.work.seen()
    }
    fn start(&self, task: Task) -> u32 {
        let seen = self.seen();
        let order = Order {
            task,
            answered: None,
            session: seen.session,
        };
        assert!(self.work.order(order));
        seen.done
    }
    fn order(&self, task: Task) -> Result<String, String> {
        let done = self.start(task);
        until("done", || self.seen().done > done);
        self.seen().said.unwrap()
    }
    fn full(&self, task: Full) -> Result<String, String> {
        self.order(Task::Full(task))
    }
    fn write(&self, name: &str) -> Result<String, String> {
        let from = self.seen().craft.unwrap().values;
        let to = Values {
            name: Some(name.into()),
            ..Values::default()
        };
        self.order(Task::Write(Box::new(Edit {
            from,
            to,
            back: false,
        })))
    }
    fn file(&self) -> String {
        self.full(Full::List).unwrap();
        self.seen().backups[0].file.clone()
    }
    fn compare(&self, file: &str) -> Result<String, String> {
        self.full(Full::Compare(file.into()))
    }
    fn restore(&self) -> Result<String, String> {
        let plan = self.seen().plan.expect("a plan");
        self.full(Full::Restore(Box::new(plan)))
    }
    /// What the flight controller keeps without power.
    fn saved(&self) -> Vec<String> {
        saved(&self.fc)
    }
    /// A backup with one setting, and then another one instead.
    fn changed(&self) -> String {
        self.full(Full::Backup).unwrap();
        let mut state = self.fc.state();
        state.cli.now.clear();
        state.cli.has(DELAY);
        drop(state);
        self.file()
    }
    /// The cable goes back in, its battery was on all the time.
    fn plug_again(&self) {
        self.fc.unplug(&self.goggles);
        self.plug_again_from_out();
    }
    /// Long enough out for everybody to see it.
    fn connect_again(&self) {
        self.fc.unplug(&self.goggles);
        self.fc.state().silent = true;
        until("gone", || self.seen().craft.is_none());
        self.plug_again_from_out();
        self.until_connected();
    }
    fn plug_again_from_out(&self) {
        self.fc.state().silent = false;
        self.fc.plug(&self.goggles);
    }
    fn lines(&self, file: &str) -> Vec<String> {
        let path = self
            .goggles
            .0
            .join("mnt/media_rw/sdcard0/Betaflight")
            .join(file);
        let text = std::fs::read_to_string(path).unwrap();
        text.lines().map(String::from).collect()
    }
}

#[test]
fn a_backup_has_everything_and_changes_nothing() {
    let b = Bench::new();
    assert!(!b.seen().backed);
    assert!(b
        .full(Full::Backup)
        .unwrap()
        .starts_with("Saved and compared"));
    let names = b.goggles.backups();
    assert_eq!(names.len(), 2, "{names:?}");
    let (diff, dump) = (b.lines(&names[0]), b.lines(&names[1]));
    assert!(names[1].ends_with("_dump.txt") && names[0].starts_with("quad_F405_4.5.1_"));
    let has = |all: &[String], l: &str| all.iter().any(|x| x == l);
    assert!(has(&diff, ANGLE) && has(&diff, "# Craft: quad") && !has(&diff, "set motor_kv = 1960"));
    assert!(has(&dump, ANGLE) && has(&dump, "set motor_kv = 1960"));
    assert_eq!(
        b.fc.state().cli.done,
        ["diff all", "diff all", "dump all", "dump all", "exit"]
    );
    assert!(b.fc.commands().is_empty() && b.seen().backed && b.seen().craft.is_some());
    assert_eq!(b.seen().session, 1, "its own restart is no new connection");
}

#[test]
fn the_first_change_of_a_connection_makes_one() {
    let b = Bench::new();
    b.write("racer").unwrap();
    assert_eq!(b.goggles.backups().len(), 2);
    b.write("other").unwrap();
    assert_eq!(b.goggles.backups().len(), 2, "only before the first");
    // changes that are not saved: a restart now would lose them
    assert!(b
        .full(Full::Backup)
        .unwrap_err()
        .contains("Save or restore changes first"));
    let now = b.seen().craft.unwrap().values;
    b.order(Task::Save(Box::new(now))).unwrap();
    b.connect_again();
    assert!(!b.seen().backed);
    b.write("third").unwrap();
    assert_eq!(b.goggles.backups().len(), 4);
    let last = b.file();
    assert!(last.starts_with("other_"), "{last}");
}

#[test]
fn without_a_card_nothing_is_changed() {
    let b = Bench::new();
    b.goggles.no_card();
    let said = b.write("racer").unwrap_err();
    assert_eq!(said, "Backup failed: No SD card. Nothing changed");
    assert!(
        b.fc.commands().is_empty() && b.fc.state().cli.done.is_empty(),
        "it was not even restarted"
    );
    assert_eq!(
        b.full(Full::Backup).unwrap_err(),
        "Backup failed: No SD card"
    );
    assert_eq!(b.full(Full::List).unwrap_err(), "No SD card");
}

#[test]
fn armed_or_in_doubt_the_command_line_stays_shut() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    let before = b.fc.state().cli.done.len();
    b.fc.state().armed = true;
    assert!(b
        .restore()
        .unwrap_err()
        .contains("Drone armed. Nothing changed"));
    assert!(b.full(Full::Backup).unwrap_err().contains("Drone armed"));
    b.fc.state().armed = false;
    b.goggles.dji("linked=1\narmed=1\nlost=0");
    assert!(b.full(Full::Backup).unwrap_err().contains("armed"));
    assert_eq!(b.fc.state().cli.done.len(), before);
}

#[test]
fn a_restore_shows_writes_reads_back_and_saves() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    let plan = b.seen().plan.unwrap();
    let item = |a: &str, b: &str| (a.to_string(), b.to_string());
    let want = [
        item("small_angle", "25 to 180"),
        item("failsafe_delay", "20 to default"),
    ];
    assert_eq!(plan.items, want);
    assert_eq!(b.saved(), [DELAY], "comparing changes nothing");
    assert_eq!(b.restore().unwrap(), "Restored and verified");
    assert_eq!(b.saved(), [ANGLE]);
    assert!(b.seen().restore.is_none() && b.seen().plan.is_none());
    // what was there before is on the card too, and nothing else is to do
    assert_eq!(b.goggles.backups().len(), 4);
    assert!(b.compare(&file).unwrap().contains("Nothing to restore"));
    assert!(!b.fc.commands().contains(&EEPROM_WRITE));
}

#[test]
fn what_is_not_taken_is_not_saved() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    b.fc.state().cli.refuses = Some("set small");
    let said = b.restore().unwrap_err();
    assert_eq!(said, "Rejected: set small_angle. Nothing changed");
    b.fc.state().cli.refuses = None;
    b.fc.state().cli.ignores = Some("set small");
    b.compare(&file).unwrap();
    let said = b.restore().unwrap_err();
    assert_eq!(said, "Not accepted: small_angle. Nothing changed");
    assert_eq!(b.saved(), [DELAY]);
    assert!(b.seen().restore.is_none() && b.seen().craft.is_some());
    // another program changed something after the list was shown
    b.fc.state().cli.ignores = None;
    b.compare(&file).unwrap();
    b.fc.state().cli.has("set motor_kv = 2000");
    assert!(b
        .restore()
        .unwrap_err()
        .contains("Changed since the comparison: motor_kv. Nothing changed"));
    assert!(b.saved().contains(&"set motor_kv = 2000".into()));
}

#[test]
fn another_board_or_version_is_refused() {
    let b = Bench::new();
    b.full(Full::Backup).unwrap();
    let file = b.file();
    b.fc.state().version = [4, 4, 1];
    b.connect_again();
    let done = b.fc.state().cli.done.len();
    assert_eq!(
        b.compare(&file).unwrap_err(),
        "For Betaflight 4.5, connected: 4.4.1"
    );
    assert_eq!(b.fc.state().cli.done.len(), done);
}

/// After each command of a backup the cable comes out once; the battery stays on.
#[test]
fn a_cable_out_during_a_backup_leaves_no_file() {
    for after in 1..=4 {
        let b = Bench::new();
        b.fc.state().cut_after = Some(after);
        let done = b.start(Task::Full(Full::Backup));
        until("cut", || b.fc.state().silent);
        b.fc.unplug(&b.goggles);
        b.fc.state().silent = false;
        b.fc.plug(&b.goggles);
        until("done", || b.seen().done > done);
        let said = b.seen().said.unwrap().unwrap_err();
        assert!(said.starts_with("Backup failed: "), "{said}");
        assert!(b.goggles.backups().is_empty(), "{after}");
        b.until_connected();
        assert!(
            !b.fc.state().cli.is_open(),
            "it does not stay in its command line"
        );
        assert_eq!(b.saved(), [ANGLE]);
        b.full(Full::Backup).unwrap();
    }
}

/// The same for each command of a restore. The flight controller has the old settings or the new ones, never a mixture, and
/// the page says which.
#[test]
fn a_cable_out_during_a_restore_is_told() {
    let commands = {
        let b = Bench::new();
        let file = b.changed();
        b.compare(&file).unwrap();
        let before = b.fc.state().cli.done.len();
        b.restore().unwrap();
        let state = b.fc.state();
        state.cli.done[before..].to_vec()
    };
    let save = commands.iter().position(|c| c == "save").unwrap() + 1;
    assert!(commands.len() > save && save > 8, "{commands:?}");
    for after in 1..=save {
        let b = Bench::new();
        let file = b.changed();
        b.compare(&file).unwrap();
        let before = b.fc.state().cli.done.len();
        b.fc.state().cut_after = Some(before + after);
        let done = b.start(Task::Full(Full::Restore(Box::new(b.seen().plan.unwrap()))));
        until("cut", || b.fc.state().silent);
        b.plug_again();
        until("done", || b.seen().done > done);
        b.until_connected();
        let said = b.seen().said.unwrap();
        println!("{after} {:?}: {said:?}", commands[after - 1]);
        assert!(!b.fc.state().cli.is_open());
        if after < save {
            assert!(said.unwrap_err().ends_with("Nothing changed"));
            assert_eq!(b.saved(), [DELAY]);
            assert!(b.seen().restore.is_none());
        } else {
            // saved without an answer, and found again at once
            assert_eq!(said.unwrap(), "Restored and verified");
            assert_eq!(b.saved(), [ANGLE]);
        }
    }
}

/// The service ends in the middle, as when the goggles go off, and comes again.
struct Later {
    goggles: Folder,
    fc: Betaflight,
}

fn journal(saving: bool, target: &str, before: &str) -> Journal {
    Journal {
        saving,
        target: target.into(),
        before: before.into(),
        left_out: vec![],
    }
}

fn later(b: Bench, journal: &Journal) -> Bench {
    let uid = b.seen().craft.unwrap().identity.uid;
    let Bench { goggles, fc, work } = b;
    work.stop();
    journal.store(&goggles.0, &uid).unwrap();
    let Later { goggles, fc } = Later { goggles, fc };
    let work = Work::start(goggles.0.clone(), goggles.0.clone()).unwrap();
    let b = Bench { goggles, fc, work };
    b.until_connected();
    b
}

#[test]
fn an_interrupted_restore_is_told_after_a_new_start() {
    let b = Bench::new();
    let file = b.changed();
    let b = later(b, &journal(false, &file, ""));
    until("told", || b.seen().said.is_some());
    assert!(b
        .seen()
        .said
        .unwrap()
        .unwrap_err()
        .contains("The settings from before are active"));
    assert!(b.seen().restore.is_none());

    // while it was saved: nobody knows, so it is compared
    b.full(Full::Backup).unwrap();
    let before = b.file();
    assert_ne!(before, file);
    let b = later(b, &journal(true, &file, &before));
    assert!(b.seen().restore.is_some());
    assert_eq!(
        b.write("racer").unwrap_err(),
        "Check the interrupted restore first"
    );
    let said = b.full(Full::Verify).unwrap_err();
    assert!(
        said.contains("not saved. The settings from before are active"),
        "{said}"
    );
    assert!(b.seen().restore.is_none());

    // neither one nor the other: the way back is the state from before
    let b = later(b, &journal(true, &file, &before));
    b.fc.state().cli.has("set motor_kv = 2000");
    let said = b.full(Full::Verify).unwrap_err();
    assert!(
        said.contains("different: small_angle, failsafe_delay, motor_kv"),
        "{said}"
    );
    assert!(b.seen().restore.is_some());
    b.compare(&before).unwrap();
    assert_eq!(b.restore().unwrap(), "Restored and verified");
    assert_eq!(b.saved(), [DELAY]);

    let b = later(b, &journal(true, &file, &before));
    b.full(Full::EndRestore).unwrap();
    assert!(b.seen().restore.is_none());
}

#[test]
fn a_service_that_is_switched_off_stops_before_the_save() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    let plan = b.seen().plan.unwrap();
    b.start(Task::Full(Full::Restore(Box::new(plan))));
    let start = Instant::now();
    let Bench { goggles, fc, work } = b;
    work.stop();
    assert!(start.elapsed() < RETURNS / 2);
    assert_eq!(saved(&fc), [DELAY]);
    drop(goggles);
}

/// Another program left it there: it may hold changes.
#[test]
fn a_command_line_of_somebody_else_is_left_alone() {
    let b = Bench::new();
    b.fc.state().silent = true;
    until("gone", || b.seen().craft.is_none());
    b.fc.state().cli.enter();
    b.fc.state().silent = false;
    until("told", || b.seen().missing.contains("CLI mode"));
    assert!(b.fc.state().cli.is_open() && b.fc.state().cli.done.iter().all(|c| c == "!"));
}

/// Two in a row: the second has nothing to change, and the first is not offered again.
#[test]
fn a_comparison_counts_for_its_own_file_only() {
    let b = Bench::new();
    let one = b.changed();
    b.full(Full::Backup).unwrap();
    let all = {
        b.full(Full::List).unwrap();
        b.seen().backups
    };
    let two = all.iter().find(|e| e.file != one).unwrap().file.clone();
    b.compare(&one).unwrap();
    assert!(b.seen().plan.is_some());
    assert!(b.compare(&two).unwrap().contains("Nothing to restore"));
    assert!(b.seen().plan.is_none());
    b.compare(&one).unwrap();
    b.goggles.no_card();
    b.compare(&two).unwrap_err();
    assert!(b.seen().plan.is_none());
}

/// Set from a computer: no command line takes it, so the rest is restored and the page names it.
#[test]
fn a_name_that_cannot_be_typed_stops_nothing() {
    for name in ["Kes\u{e9}trel", "race #1", "who?", "# Check: 1"] {
        let b = Bench::new();
        b.fc.state().cli.has(&format!("set craft_name = {name}"));
        let file = b.changed();
        b.compare(&file).unwrap();
        let plan = b.seen().plan.unwrap();
        let hand = (
            "craft_name".to_string(),
            "not possible, set by hand".to_string(),
        );
        assert!(plan.items.contains(&hand), "{name}: {:?}", plan.items);
        assert_eq!(
            b.restore().unwrap(),
            "Restored and verified, except 1 to set by hand"
        );
        assert_eq!(b.saved(), [ANGLE]);
    }
}

/// The settings of the second try are on the card too, and the way back is still the one from before the first.
#[test]
fn a_second_try_keeps_the_present_settings_as_well() {
    let b = Bench::new();
    let file = b.changed();
    b.full(Full::Backup).unwrap();
    b.full(Full::List).unwrap();
    let before = b
        .seen()
        .backups
        .iter()
        .find(|e| e.file != file)
        .unwrap()
        .file
        .clone();
    let b = later(b, &journal(true, &file, &before));
    b.fc.state().cli.has("set motor_kv = 2000");
    let count = b.goggles.backups().len();
    b.compare(&file).unwrap();
    b.fc.state().cli.refuses = Some("set small");
    assert!(b.restore().is_err());
    let all = b.goggles.backups();
    assert_eq!(all.len(), count + 2);
    let has = |f: &String| b.lines(f).contains(&"set motor_kv = 2000".to_string());
    assert!(all.iter().any(has));
    assert_eq!(b.seen().restore.unwrap().before, before);
}

/// After the save the card is gone: it was saved, and nobody has looked at it.
#[test]
fn a_restore_that_cannot_be_checked_says_so() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    let done = b.start(Task::Full(Full::Restore(Box::new(b.seen().plan.unwrap()))));
    until("saved", || b.saved() == [ANGLE]);
    b.goggles.no_card();
    until("done", || b.seen().done > done);
    let said = b.seen().said.unwrap().unwrap_err();
    assert_eq!(said, "No SD card. Saved, not verified yet");
    assert!(b.seen().restore.is_some());
}

const TELEMETRY: &str = "feature TELEMETRY";

/// Telemetry is in the backup, and not in the build of now.
fn without_telemetry(is_2025: bool) -> (Bench, String) {
    let b = Bench::new();
    b.fc.state().cli.has(TELEMETRY);
    let file = b.changed();
    let mut state = b.fc.state();
    (state.cli.no_telemetry, state.cli.is_2025) = (true, is_2025);
    drop(state);
    (b, file)
}

/// The rest is restored, and the User reads what is not there.
#[test]
fn what_the_build_lacks_is_named() {
    for is_2025 in [false, true] {
        let (b, file) = without_telemetry(is_2025);
        b.compare(&file).unwrap();
        let said = b.restore().unwrap();
        assert_eq!(
            said,
            "Restored and verified, except not in this Betaflight build: feature TELEMETRY"
        );
        assert_eq!(b.saved(), [ANGLE]);
        assert!(b.seen().restore.is_none());
    }
}

/// From 2025.12 on Betaflight names what a build lacks, so the list before the yes says it too.
#[test]
fn a_comparison_marks_what_the_build_lacks() {
    let (b, file) = without_telemetry(true);
    b.compare(&file).unwrap();
    let items = b.seen().plan.unwrap().items;
    let lacks = (
        TELEMETRY.to_string(),
        "not in this Betaflight build".to_string(),
    );
    assert!(items.contains(&lacks), "{items:?}");
    b.restore().unwrap();
    // nothing else differs: no restore is offered again and again
    let said = b.compare(&file).unwrap();
    assert_eq!(
        said,
        "Same settings as the backup, except not in this Betaflight build: feature TELEMETRY"
    );
    assert!(b.seen().plan.is_none());
}

/// Both have it off: nothing is missing, whatever the command line said.
#[test]
fn what_is_off_in_both_is_not_missed() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    assert_eq!(b.restore().unwrap(), "Restored and verified");
}

#[test]
fn a_restore_does_not_name_the_board() {
    let b = Bench::new();
    let file = b.changed();
    b.compare(&file).unwrap();
    let before = b.fc.state().cli.done.len();
    b.restore().unwrap();
    let sent = b.fc.state().cli.done[before..].to_vec();
    let is_name = |c: &String| c.starts_with("board_name") || c.starts_with("manufacturer_id");
    assert!(!sent.iter().any(is_name), "{sent:?}");
}

/// The cable came out of one flight controller, and another one waits in its command line: it may hold somebody's changes.
#[test]
fn the_way_out_of_a_command_line_is_only_for_the_same_one() {
    let b = Bench::new();
    let uid = b.seen().craft.unwrap().identity.uid;
    let mark = b.goggles.0.join(OPEN);
    for (marked, is_left) in [
        ("ffffffffffffffffffffffff", false),
        ("", false),
        (&uid, true),
    ] {
        b.fc.state().silent = true;
        until("gone", || b.seen().craft.is_none());
        b.fc.state().cli.enter();
        std::fs::write(&mark, marked).unwrap();
        b.fc.state().silent = false;
        if is_left {
            b.until_connected();
            assert!(!b.fc.state().cli.is_open() && !mark.exists());
            continue;
        }
        until("told", || b.seen().missing.contains("CLI mode"));
        assert!(b.fc.state().cli.is_open() && mark.exists());
        assert!(!b.fc.state().cli.done.iter().any(|c| c == "exit"));
        b.fc.state().cli.power_off();
        b.until_connected();
        // what is known of the other one stays
        assert!(mark.exists());
    }
}

/// Changes from before the cable came out: a backup would lose them, and without one nothing new is written.
#[test]
fn unsaved_changes_of_an_earlier_connection_stop_a_new_one() {
    let b = Bench::new();
    b.write("racer").unwrap();
    b.connect_again();
    assert!(!b.seen().backed && b.seen().kept.is_some());
    let count = b.fc.commands().len();
    let said = b.write("other").unwrap_err();
    assert_eq!(said, crate::state::UNSAVED);
    assert_eq!(b.fc.commands().len(), count);
    // the way back is open, and then the next one has its backup
    let kept = b.seen().kept.unwrap();
    let edit = Edit {
        from: kept.now.clone(),
        to: kept.old,
        back: true,
    };
    b.order(Task::Write(Box::new(edit))).unwrap();
    let files = b.goggles.backups().len();
    b.write("other").unwrap();
    assert_eq!(b.goggles.backups().len(), files + 2);
}
