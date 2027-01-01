use super::*;
use crate::craft::Craft;
use crate::fc::{Band, Identity, Status};
use crate::keep::{Begun, Kept};
use crate::testing::{BATTERY, PIDS, RATES, VTX};
use crate::values::{Battery, Pids, VtxState};

fn seen() -> Seen {
    let values = Values {
        name: Some("quad".into()),
        vtx: Some(VtxState::read(&VTX).unwrap().vtx),
        battery: Battery::read(&BATTERY),
        rate_profile: Some(1),
        pid_profile: Some(3),
        rates: [(1, Rates::read(&RATES).unwrap())].into(),
        pids: [(3, Pids::read(&PIDS).unwrap())].into(),
    };
    let identity = Identity {
        uid: "ab".into(),
        variant: "BTFL".into(),
        version: "4.5.1".into(),
        api: (1, 46),
        board: "F405".into(),
    };
    let craft = Craft {
        identity,
        values,
        status: Status {
            pid_profiles: 4,
            ..Status::default()
        },
        has_vtx: true,
        bands: vec![
            Band {
                letter: 'A',
                mhz: vec![5865, 0, 5825],
            },
            Band {
                letter: 'B',
                mhz: vec![0; 3],
            },
            Band {
                letter: 'R',
                mhz: vec![5658, 5695, 5732],
            },
        ],
        powers: vec!["25".into(), "MAX".into()],
        ..Craft::default()
    };
    Seen {
        craft: Some(craft),
        session: 1,
        ..Seen::default()
    }
}

struct User {
    desk: Desk,
    seen: Seen,
    air: Air,
    name: &'static str,
}

impl User {
    fn new() -> Self {
        User {
            desk: Desk::default(),
            seen: seen(),
            air: Air::Clear,
            name: "",
        }
    }
    fn page(&self) -> Page {
        let page = self.desk.page(&self.seen, self.air);
        assert!(
            page.rows.len() < 12,
            "Home shows 12, the note is one: {page:?}"
        );
        for text in page
            .rows
            .iter()
            .flat_map(|r| [&r.label, &r.help, &r.state, &r.value])
            .chain([&page.note])
        {
            assert!(text.len() < 160, "{text}");
        }
        page
    }
    /// Only what is on the page can be pressed.
    fn press(&mut self, id: &str) -> Option<Yes> {
        let page = self.page();
        assert!(page.rows.iter().any(|r| r.id == id), "no {id} on {page:?}");
        self.desk.pressed(&self.seen, self.air, self.name, id)
    }
    fn go(&mut self, ids: &[&str]) {
        for id in ids {
            assert_eq!(self.press(id), None, "{id}");
        }
    }
    fn value(&self, id: &str) -> String {
        self.page()
            .rows
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .value
            .clone()
    }
    fn lines(&self) -> Vec<String> {
        let rows = self.page().rows;
        let items = rows.iter().filter(|r| r.id.starts_with("item."));
        items.map(|r| format!("{}: {}", r.label, r.value)).collect()
    }
    fn written(&mut self) -> (Values, Values) {
        match self.press("yes").unwrap().task {
            Task::Write(edit) => (edit.from, edit.to),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_channel_is_chosen_from_the_table_listed_and_written() {
    let mut u = User::new();
    u.go(&["vtx", "band"]);
    assert_eq!(u.value("band"), "R", "band B has no channel");
    u.go(&["channel", "channel", "power", "pit", "back", "write"]);
    assert_eq!(
        u.lines(),
        [
            "Channel: A1, 5865 MHz to R3, 5732 MHz",
            "VTX power: 25 mW to MAX",
            "Pit mode: off to on"
        ]
    );
    let (from, to) = u.written();
    assert_eq!(from, u.seen.craft.clone().unwrap().values);
    let vtx = to.vtx.clone().unwrap();
    assert_eq!((vtx.band, vtx.channel, vtx.power, vtx.pit), (3, 3, 2, true));
    assert_eq!(
        to,
        Values {
            vtx: Some(vtx),
            ..Values::default()
        }
    );
    assert!(u.desk.busy);
    assert_eq!(u.press("vtx"), None);
    assert!(
        u.desk.path.is_empty(),
        "nothing can be pressed while it writes"
    );
    u.desk.done(&Ok("Written and verified".into()), false);
    assert_eq!(u.page().note, "Written and verified");
}

#[test]
fn numbers_stay_in_their_limits() {
    let mut u = User::new();
    u.go(&[
        "pids",
        "pids.Pitch",
        "n.Pitch P",
        "much_more",
        "more",
        "less",
        "much_less",
        "much_less",
    ]);
    assert_eq!(u.value("more"), "37");
    for _ in 0..9 {
        u.go(&["much_less"]);
    }
    assert_eq!(
        (u.value("more").as_str(), u.page().note.as_str()),
        ("0", "Limit reached")
    );
    u.go(&[
        "back",
        "back",
        "back",
        "rates",
        "n.Throttle limit",
        "back",
        "write",
    ]);
    assert_eq!(
        u.lines(),
        [
            "Throttle limit, profile 2: off to scale",
            "Pitch P, profile 4: 47 to 0"
        ]
    );
    let (_, to) = u.written();
    assert_eq!((to.rates.iter().len(), to.pids.iter().len()), (1, 1));
    assert_eq!(to.battery, None);
}

#[test]
fn a_long_list_is_seen_to_its_end_before_yes() {
    let mut u = User::new();
    for axis in AXES {
        u.go(&["rates", &format!("rates.{axis}")]);
        for what in ["rate", "super rate", "expo"] {
            u.go(&[&format!("n.{axis} {what}"), "more", "back"]);
        }
        u.go(&["back", "back"]);
    }
    u.go(&["write"]);
    let first = u.lines();
    assert!(!u.page().rows.iter().any(|r| r.id == "yes"));
    u.go(&["more"]);
    assert_eq!((first.len(), u.lines().len()), (7, 2));
    assert!(u.press("yes").is_some());
}

#[test]
fn a_profile_is_asked_for_at_once() {
    let mut u = User::new();
    u.go(&["pids", "pid_profile"]);
    assert_eq!(u.lines(), ["PID profile: 4 to 1"]);
    u.go(&["no"]);
    assert_eq!(u.value("pid_profile"), "4");
    u.go(&[
        "pids.Roll",
        "n.Roll P",
        "more",
        "back",
        "back",
        "pid_profile",
    ]);
    assert_eq!(u.page().note, "Write or discard changes first");
    u.go(&["back", "write", "forget"]);
    assert_eq!(u.desk.draft, Values::default());
}

#[test]
fn a_name_comes_from_the_setting() {
    let mut u = User::new();
    u.go(&["name"]);
    assert!(u.page().note.starts_with("Enter"));
    u.name = "Dröhne";
    u.go(&["name"]);
    assert!(u.page().note.starts_with("Up to 16"));
    u.name = "racer";
    u.go(&["name", "write"]);
    assert_eq!(u.lines(), ["Craft name: quad to racer"]);
}

#[test]
fn nothing_goes_on_while_something_is_armed() {
    let mut u = User::new();
    u.name = "racer";
    u.go(&["name"]);
    u.air = Air::Armed;
    u.go(&["write"]);
    assert!(u.page().note.contains("armed"));
    u.air = Air::Clear;
    u.seen.craft.as_mut().unwrap().status.armed = true;
    u.go(&["write"]);
    assert!(u.page().note.contains("armed"));
    u.seen.craft.as_mut().unwrap().status.armed = false;
    u.go(&["write"]);
    u.air = Air::Armed;
    assert_eq!(u.press("yes"), None);
    assert!(!u.desk.busy);
}

#[test]
fn what_nobody_knows_is_part_of_the_question() {
    let mut u = User::new();
    u.air = Air::Ask(Question::Lost(1));
    u.go(&["actions", "restart"]);
    let yes = u
        .page()
        .rows
        .iter()
        .find(|r| r.id == "yes")
        .unwrap()
        .state
        .clone();
    assert_eq!(yes, "DJI drone lost while armed");
    let answered = u.press("yes").unwrap();
    assert_eq!(
        answered,
        Yes {
            task: Task::Restart,
            answered: Some(Question::Lost(1))
        }
    );
    // another question came up while this one was on the screen
    u.desk.done(&Ok(String::new()), false);
    u.go(&["restart"]);
    u.air = Air::Ask(Question::Lost(2));
    assert_eq!(u.press("yes"), None);
    assert!(u.page().note.contains("Drone status changed"));
}

#[test]
fn saving_and_putting_back_list_old_and_new() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let old = Values {
        name: Some("first".into()),
        ..now.clone()
    };
    u.seen.kept = Some(Kept {
        old: old.clone(),
        now,
        ..Kept::default()
    });
    u.go(&["save"]);
    assert_eq!(u.lines(), ["Craft name: first to quad"]);
    let shown = Box::new(u.seen.craft.clone().unwrap().values);
    assert_eq!(u.press("yes").unwrap().task, Task::Save(shown.clone()));
    u.desk.done(&Ok(String::new()), false);
    u.go(&["actions", "calibrate"]);
    assert!(u.page().note.starts_with("Calibration saves all values"));
    u.go(&["back", "put_back"]);
    assert_eq!(u.lines(), ["Craft name: quad to first"]);
    assert_eq!(u.written().1, old);
    u.desk.done(&Ok(String::new()), false);
    u.seen.kept.as_mut().unwrap().saved = true;
    assert!(!u.page().rows.iter().any(|r| r.id == "save"));
    u.go(&["actions", "calibrate"]);
    assert!(u.page().note.contains("Saves all unsaved settings"));
    assert_eq!(u.press("yes").unwrap().task, Task::Calibrate(shown));
}

#[test]
fn update_mode_says_the_way_out() {
    let mut u = User::new();
    u.go(&["actions", "update_mode"]);
    assert!(u
        .page()
        .note
        .contains("To exit: disconnect USB and battery"));
    assert_eq!(u.press("yes").unwrap().task, Task::UpdateMode);
}

#[test]
fn another_firmware_is_only_shown() {
    let mut u = User::new();
    u.seen.craft.as_mut().unwrap().identity.variant = "INAV".into();
    let page = u.page();
    assert_eq!(
        (page.rows.len(), page.note.as_str()),
        (1, "Not Betaflight. Read only")
    );
    u.seen.craft = None;
    assert!(u.page().note.starts_with("Connect"));
}

#[test]
fn what_stopped_in_the_middle_is_finished_or_put_back_first() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let to = Values {
        name: Some("first".into()),
        rate_profile: Some(0),
        ..Values::default()
    };
    let begun = Begun {
        to: to.clone(),
        back: true,
    };
    let kept = Kept::before(None, &now, begun);
    u.seen.kept = Some(kept.clone());
    let note = u.page().note;
    assert!(
        note.contains("interrupted. Active: rate profile 2, edited: 1"),
        "{note}"
    );
    u.go(&["actions", "calibrate"]);
    assert!(u.page().note.starts_with("Finish"));
    u.go(&["back", "rates", "rate_profile"]);
    assert!(u.page().note.starts_with("Finish"));
    u.go(&["back", "finish"]);
    assert_eq!(
        u.lines(),
        ["Craft name: quad to first", "Rate profile: 2 to 1"]
    );
    let Task::Write(edit) = u.press("yes").unwrap().task else {
        panic!("no write");
    };
    assert!(edit.back);
    assert_eq!(edit.to, kept.begun.unwrap().to);
}

#[test]
fn a_way_back_that_stopped_can_only_go_on() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let first = Values {
        name: Some("first".into()),
        ..Values::default()
    };
    let begun = Begun {
        to: first,
        back: true,
    };
    u.seen.kept = Some(Kept::before(None, &now, begun));
    let page = u.page();
    let label = |id: &str| page.rows.iter().find(|r| r.id == id).map(|r| &r.label[..]);
    assert_eq!(label("finish"), Some("Finish restore"));
    assert_eq!((label("put_back"), label("save")), (None, None));
    assert!(
        page.note.len() < 160 && !page.note.contains("or put"),
        "{}",
        page.note
    );
}

#[test]
fn another_active_profile_ends_the_question() {
    let mut u = User::new();
    u.go(&[
        "pids",
        "pids.Roll",
        "n.Roll P",
        "more",
        "back",
        "back",
        "back",
        "write",
    ]);
    u.desk.moved();
    let page = u.page();
    assert!(page.note.starts_with("Active profile changed"));
    assert!(!page.rows.iter().any(|r| r.id == "yes" || r.id == "write"));
}

#[test]
fn a_battery_of_a_battery_profile_is_only_shown() {
    let mut u = User::new();
    let craft = u.seen.craft.as_mut().unwrap();
    craft.battery = craft.values.battery.take();
    u.go(&["battery"]);
    assert!(u.page().note.contains("read only"));
    assert_eq!(u.value("n.Capacity"), "1500 mAh");
    u.go(&["n.Capacity"]);
    assert!(u.page().rows.iter().all(|r| r.id != "more"));
    assert_eq!(u.desk.draft, Values::default());
}

#[test]
fn half_a_change_can_always_be_finished_or_restored() {
    for id in ["finish", "put_back"] {
        let mut u = User::new();
        u.name = "racer";
        u.go(&["name", "write"]);
        let (from, to) = u.written();
        let begun = Begun { to, back: false };
        let mut kept = Kept::before(None, &from, begun);
        kept.now.name = Some("racer".into());
        u.seen.kept = Some(kept);
        u.desk.done(&Err("Drone armed".into()), true);
        assert!(!u.page().rows.iter().any(|r| r.id == "write"));
        // also with a new draft beside it
        u.go(&["name", "vtx", "channel", "back", id]);
        assert!(u.press("yes").is_some(), "{id}");
    }
    // nothing was sent: the draft is still there for another try
    let mut u = User::new();
    u.name = "racer";
    u.go(&["name", "write"]);
    u.written();
    u.desk
        .done(&Err("Drone armed. Nothing changed".into()), false);
    u.go(&["write"]);
    assert_eq!(u.lines(), ["Craft name: quad to racer"]);
}

#[test]
fn a_profile_that_nobody_read_is_not_saved() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let old = Values {
        rates: now.rates.with(0, Rates::read(&RATES).unwrap()),
        name: Some("first".into()),
        ..now.clone()
    };
    u.seen.kept = Some(Kept {
        old,
        now,
        ..Kept::default()
    });
    u.go(&["save"]);
    assert_eq!(
        u.page().note,
        "Rates of profile 1 not read yet. Select that profile first"
    );
}

#[test]
fn a_save_without_an_answer_is_listed_again() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let old = Values {
        name: Some("first".into()),
        ..now.clone()
    };
    let kept = Kept {
        old,
        now,
        ..Kept::default()
    };
    u.seen.kept = Some(kept.perhaps_saved());
    u.go(&["save"]);
    assert_eq!(u.lines(), ["Craft name: first to quad"]);
}

#[test]
fn after_a_save_without_an_answer_nothing_is_left_out() {
    let mut u = User::new();
    let now = u.seen.craft.clone().unwrap().values;
    let old = Values {
        name: Some("first".into()),
        ..now.clone()
    };
    let kept = Kept {
        old,
        now: now.clone(),
        ..Kept::default()
    };
    let kept = kept.perhaps_saved();
    // then another change
    let now = now.set(Spot::P(0), 50);
    u.seen.craft.as_mut().unwrap().values = now.clone();
    u.seen.kept = Some(Kept { now, ..kept });
    u.go(&["save"]);
    assert_eq!(
        u.lines(),
        ["Craft name: first to quad", "Roll P, profile 4: 45 to 50"]
    );
}

/// Before anything is chosen: the page says why, and the two ways on stay.
#[test]
fn unsaved_changes_from_before_go_first() {
    let name = |n: &str| Values {
        name: Some(n.into()),
        ..Values::default()
    };
    let begun = Begun {
        to: name("racer"),
        back: false,
    };
    let mut seen = seen();
    let before = seen.craft.as_ref().unwrap().values.clone();
    seen.kept = Some(Kept::before(None, &before, begun).ended(&name("racer")));
    seen.craft.as_mut().unwrap().values.name = Some("racer".into());
    let mut desk = Desk::default();
    let mut press = |seen: &Seen, id: &str| desk.pressed(seen, Air::Clear, "other", id);
    for id in ["name", "rates", "rate_profile"] {
        assert_eq!(press(&seen, id), None);
    }
    press(&seen, "back");
    let page = desk.page(&seen, Air::Clear);
    let has = |id: &str| page.rows.iter().any(|r| r.id == id);
    assert!(has("save") && has("put_back") && !has("write"));
    for id in ["name", "vtx", "pit"] {
        desk.pressed(&seen, Air::Clear, "other", id);
    }
    let page = desk.page(&seen, Air::Clear);
    assert_eq!(page.note, crate::state::UNSAVED);
    desk.pressed(&seen, Air::Clear, "", "back");
    for id in ["save", "put_back"] {
        desk.pressed(&seen, Air::Clear, "", id);
        let page = desk.page(&seen, Air::Clear);
        assert!(page.rows.iter().any(|r| r.id == "yes"), "{id}: {page:?}");
        desk.pressed(&seen, Air::Clear, "", "no");
    }
    // with a backup of this connection everything goes on
    seen.backed = true;
    desk.pressed(&seen, Air::Clear, "other", "name");
    assert!(desk
        .page(&seen, Air::Clear)
        .rows
        .iter()
        .any(|r| r.id == "write"));
}
