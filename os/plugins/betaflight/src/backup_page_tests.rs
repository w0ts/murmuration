use tg_air::Air;
use tg_plugin::Page;

use super::*;
use crate::backup::About;
use crate::desk::Desk;
use crate::journal::Journal;
use crate::keep::{Begun, Kept};
use crate::testing::a_page;
use crate::values::Values;
use crate::work::Task;

fn fc() -> Identity {
    Identity {
        uid: "ab".into(),
        variant: "BTFL".into(),
        version: "4.5.1".into(),
        api: (1, 46),
        board: "F405".into(),
    }
}

fn entry(number: usize, version: &str) -> Entry {
    let of = Identity {
        version: version.into(),
        ..fc()
    };
    let about = About::of("Kestrel", &of, format!("2026-12-{number:02} 10:00"));
    Entry {
        file: format!("{number}.txt"),
        about,
    }
}

fn seen() -> Seen {
    let craft = crate::craft::Craft {
        identity: fc(),
        ..Default::default()
    };
    Seen {
        craft: Some(craft),
        session: 1,
        ..Seen::default()
    }
}

/// The page, as Home has room for it.
fn page(desk: &Desk, seen: &Seen) -> Page {
    let page = desk.page(seen, Air::Clear);
    a_page(&page);
    page
}

fn press(desk: &mut Desk, seen: &Seen, id: &str) -> Option<Task> {
    assert!(
        page(desk, seen).rows.iter().any(|r| r.id == id),
        "{id} is on {:?}",
        page(desk, seen)
    );
    desk.pressed(seen, Air::Clear, "", id).map(|yes| yes.task)
}

fn ids(page: &Page) -> Vec<&str> {
    page.rows.iter().map(|r| r.id.as_str()).collect()
}

#[test]
fn a_backup_is_asked_for() {
    let (mut desk, seen) = (Desk::default(), seen());
    press(&mut desk, &seen, "actions");
    press(&mut desk, &seen, "backup");
    assert!(
        page(&desk, &seen).note.contains("SD card") && page(&desk, &seen).note.contains("restarts")
    );
    assert_eq!(
        press(&mut desk, &seen, "yes"),
        Some(Task::Full(Full::Backup))
    );
    let busy = Seen {
        doing: "Full backup".into(),
        ..seen
    };
    assert_eq!(page(&desk, &busy).note, "Full backup");
}

#[test]
fn a_restore_is_chosen_shown_and_confirmed() {
    let mut desk = Desk::default();
    let mut seen = seen();
    press(&mut desk, &seen, "actions");
    assert_eq!(
        press(&mut desk, &seen, "backups"),
        Some(Task::Full(Full::List))
    );
    seen.backups = (1..=20)
        .map(|n| entry(n, if n == 2 { "4.4.0" } else { "4.5.3" }))
        .collect();
    desk.done(&Ok(String::new()), false);
    let mut found = vec![];
    for _ in 0..3 {
        found.extend(
            page(&desk, &seen)
                .rows
                .into_iter()
                .filter(|r| r.id.starts_with("backup.")),
        );
        press(&mut desk, &seen, "more");
    }
    assert_eq!(found.len(), 20, "all of them, in three pages");
    for wanted in ["backup.0", "backup.9", "backup.18", "backup.0"] {
        assert!(
            ids(&page(&desk, &seen)).contains(&wanted),
            "round and round: {wanted}"
        );
        press(&mut desk, &seen, "more");
    }
    press(&mut desk, &seen, "more");
    press(&mut desk, &seen, "more");
    assert_eq!(press(&mut desk, &seen, "backup.1"), None);
    assert_eq!(
        page(&desk, &seen).note,
        "For Betaflight 4.4, connected: 4.5.1"
    );
    press(&mut desk, &seen, "backup.0");
    assert_eq!(
        press(&mut desk, &seen, "yes"),
        Some(Task::Full(Full::Compare("1.txt".into())))
    );

    let items = (0..12)
        .map(|n| (format!("setting_{n}"), "1 to 2".into()))
        .collect();
    let plan = Plan::made("1.txt", entry(1, "4.5.3").about, items);
    seen.plan = Some(plan.clone());
    desk.done(&Ok(String::new()), false);
    desk.propose(&seen, Air::Clear);
    let first = page(&desk, &seen);
    assert!(first.note.starts_with("Propellers off!"));
    assert_eq!(
        (first.rows[0].label.as_str(), first.rows[1].value.as_str()),
        ("Backup Kestrel", "4.5.3, connected: 4.5.1")
    );
    assert!(!ids(&first).contains(&"yes"), "only after all of them");
    press(&mut desk, &seen, "more");
    assert_eq!(
        press(&mut desk, &seen, "yes"),
        Some(Task::Full(Full::Restore(Box::new(plan))))
    );
}

#[test]
fn an_interrupted_restore_goes_first() {
    let journal = Journal {
        saving: true,
        target: "a.txt".into(),
        before: "b.txt".into(),
        left_out: vec![],
    };
    let seen = Seen {
        restore: Some(journal),
        ..seen()
    };
    let mut desk = Desk::default();
    let first = page(&desk, &seen);
    assert_eq!(first.note, INTERRUPTED);
    assert_eq!(
        ids(&first),
        ["about", "verify", "again", "previous", "end_restore"]
    );
    for (id, task) in [
        ("verify", Full::Verify),
        ("again", Full::Compare("a.txt".into())),
        ("previous", Full::Compare("b.txt".into())),
        ("end_restore", Full::EndRestore),
    ] {
        press(&mut desk, &seen, id);
        assert_eq!(press(&mut desk, &seen, "yes"), Some(Task::Full(task)));
        desk.done(&Ok(String::new()), false);
    }
    let armed = desk.pressed(&seen, Air::Armed, "", "verify");
    assert_eq!(
        (armed, page(&desk, &seen).note.as_str()),
        (None, "Drone armed. Read only")
    );
}

#[test]
fn what_is_only_shown_has_no_yes() {
    let (mut desk, seen) = (Desk::default(), seen());
    press(&mut desk, &seen, "look");
    for (id, ..) in KINDS {
        press(&mut desk, &seen, id);
        let shown = page(&desk, &seen);
        assert!(shown.note.starts_with("View only"), "{shown:?}");
        assert_eq!(press(&mut desk, &seen, "fact.0"), None);
        press(&mut desk, &seen, "back");
    }
}

/// The rules of Home's own test, which only finds help that stands behind `.help(`.
#[test]
fn the_help_is_short() {
    const NOT: [&str; 14] = [
        "you", "your", "it", "its", "here", "this", "that", "these", "one", "makes", "lets", "can",
        "is", "are",
    ];
    let bad = |r: &Row| {
        let words: Vec<String> = r.help.split_whitespace().map(str::to_lowercase).collect();
        let is_long = words.len() > 8 || r.help.chars().count() > 62;
        is_long
            || r.help.ends_with('.')
            || words
                .iter()
                .any(|w| NOT.contains(&w.trim_matches(['.', ',', ':'])))
    };
    let mut rows = look_rows();
    rows.extend(
        Look::every_help()
            .into_iter()
            .map(|help| row("x", "x", "", help)),
    );
    rows.extend(backup_rows(&[entry(1, "4.5.1")], &fc()));
    let bad: Vec<_> = rows.iter().filter(|r| bad(r)).map(|r| &r.help).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// Nothing is there any more to press on, but how it ended has to be read.
#[test]
fn the_end_is_told_without_a_flight_controller() {
    let (mut desk, there) = (Desk::default(), seen());
    let gone = Seen::default();
    desk.done(
        &Err("Not known whether the settings were saved".into()),
        false,
    );
    assert_eq!(
        page(&desk, &gone).note,
        "Not known whether the settings were saved"
    );
    let named = Seen {
        missing: "USB serial chip not supported".into(),
        ..gone.clone()
    };
    assert_eq!(page(&desk, &named).note, "USB serial chip not supported");
    desk.clear();
    assert!(page(&desk, &gone)
        .note
        .starts_with("Connect flight controller"));
    // a change that comes without a backup says so
    let name = |n: &str| Values {
        name: Some(n.into()),
        ..Values::default()
    };
    let begun = Begun {
        to: name("b"),
        back: false,
    };
    let kept = Kept::before(None, &name("a"), begun).ended(&name("b"));
    let mut unsaved = Seen {
        kept: Some(kept),
        ..there
    };
    unsaved.craft.as_mut().unwrap().values = name("b");
    press(&mut desk, &unsaved, "save");
    assert!(page(&desk, &unsaved)
        .note
        .starts_with("No full backup since connecting."));
}
