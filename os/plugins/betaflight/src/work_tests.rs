use super::*;
use crate::testing::{until, Betaflight, Folder};
use crate::values::Spot;

struct Bench {
    goggles: Folder,
    fc: Betaflight,
    work: Work,
}

fn connected(work: &Work) -> bool {
    work.seen().craft.is_some()
}

impl Bench {
    fn new() -> Self {
        let goggles = Folder::new("work");
        goggles.nothing_in_the_air();
        goggles.card();
        let work = Work::start(goggles.0.clone(), goggles.0.clone()).unwrap();
        let fc = Betaflight::new();
        fc.plug(&goggles);
        let b = Bench { goggles, fc, work };
        until("connected", || connected(&b.work));
        b
    }
    fn now(&self) -> Values {
        self.work.seen().craft.unwrap().values
    }
    fn order(&self, task: Task) -> Result<String, String> {
        let seen = self.work.seen();
        assert!(self.work.order(Order {
            task,
            answered: None,
            session: seen.session
        }));
        until("done", || self.work.seen().done > seen.done);
        self.work.seen().said.unwrap()
    }
    fn write(&self, to: Values) -> Result<String, String> {
        self.order(Task::Write(Box::new(Edit {
            from: self.now(),
            to,
            back: false,
        })))
    }
    fn save(&self) -> Result<String, String> {
        self.order(Task::Save(Box::new(self.now())))
    }
    fn put_back(&self) -> Result<String, String> {
        let kept = self.work.seen().kept.unwrap();
        self.order(Task::Write(Box::new(Edit {
            from: kept.now.with(&self.now()),
            to: kept.old,
            back: true,
        })))
    }
    fn finish(&self) -> Result<String, String> {
        let kept = self.work.seen().kept.unwrap();
        let begun = kept.begun.unwrap();
        self.order(Task::Write(Box::new(Edit {
            from: kept.now.with(&self.now()),
            to: begun.to,
            back: begun.back,
        })))
    }
    fn kept(&self) -> bool {
        self.work.seen().kept.is_some_and(|k| k.is_changed())
    }
    /// Without power it forgets what was not saved.
    fn power_off_and_on(&self) {
        self.fc.unplug(&self.goggles);
        self.fc.state().silent = true;
        until("gone", || !connected(&self.work));
        let mut state = self.fc.state();
        state.now = state.saved.clone();
        state.cli.power_off();
        state.silent = false;
        drop(state);
        self.fc.plug(&self.goggles);
        until("back", || connected(&self.work));
    }
}

fn named(name: &str) -> Values {
    Values {
        name: Some(name.into()),
        ..Values::default()
    }
}

#[test]
fn it_comes_and_goes() {
    let b = Bench::new();
    let first = b.work.seen().session;
    b.power_off_and_on();
    assert_eq!(b.work.seen().session, first + 1);
    let late = Order {
        task: Task::Save(Box::new(b.now())),
        answered: None,
        session: first,
    };
    b.work.order(late);
    until("refused", || b.work.seen().done == 1);
    assert!(b
        .work
        .seen()
        .said
        .unwrap()
        .unwrap_err()
        .contains("disconnected"));
    b.work.stop();
    assert!(b.fc.commands().is_empty());
}

#[test]
fn the_old_values_come_back_also_after_a_save_and_a_power_off() {
    let b = Bench::new();
    let old = b.now();
    b.write(named("racer")).unwrap();
    b.write(Values {
        rate_profile: Some(2),
        ..Values::default()
    })
    .unwrap();
    b.write(b.now().set(Spot::Expo(0), 40)).unwrap();
    assert!(b.kept());
    b.save().unwrap();
    b.power_off_and_on();
    assert_eq!(b.now().name.as_deref(), Some("racer"));
    b.put_back().unwrap();
    assert_eq!(b.now(), old);
    assert_eq!(
        b.fc.state().now.rates[2][1],
        1,
        "the profile that is not in use too"
    );
    assert!(b.kept(), "without power they would be gone again");
    b.save().unwrap();
    assert!(b.work.seen().kept.is_none(), "now they are back for good");
}

#[test]
fn an_interrupted_way_back_leads_to_the_first_values() {
    let first = |b: &Bench| {
        let old = b.work.seen().kept.unwrap().old;
        assert_eq!(old.name.as_deref(), Some("quad"));
        old.battery
    };
    for power in [false, true] {
        let mut b = Bench::new();
        let quad = b.now();
        let to = named("racer").with(&Values {
            battery: quad.set(Spot::Capacity, 2000).battery,
            ..Values::default()
        });
        b.write(to).unwrap();
        b.save().unwrap();
        // with its power on, the name is back already the second time
        for _ in 0..1 + u8::from(power) {
            b.cable_out_after(crate::msp::command::SET_NAME, Bench::put_back);
            assert_eq!(first(&b), quad.battery);
            if power {
                b.power_off_and_on();
            }
            b.restart_service();
            assert_eq!(first(&b), quad.battery);
        }
        b.put_back().unwrap();
        assert_eq!(b.now(), quad);
        // not kept for good yet: without power the saved ones return, and the first ones are still known
        b.power_off_and_on();
        assert_eq!(b.now().name.as_deref(), Some("racer"));
        assert_eq!(first(&b), quad.battery);
        b.put_back().unwrap();
        assert_eq!(b.now(), quad);
        b.save().unwrap();
        assert!(b.work.seen().kept.is_none());
    }
}

#[test]
fn without_a_save_a_power_off_puts_everything_back() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.power_off_and_on();
    assert_eq!(b.now().name.as_deref(), Some("quad"));
    assert!(!b.kept());
}

#[test]
fn half_a_change_can_be_put_back_too() {
    let b = Bench::new();
    let old = b.now();
    b.fc.state().ignores = Some(crate::msp::command::SET_PID);
    let to = named("racer").with(&Values {
        pids: old.set(Spot::P(0), 60).pids,
        ..Values::default()
    });
    assert!(b.write(to).unwrap_err().contains("PIDs"));
    assert_eq!(b.now().name.as_deref(), Some("racer"));
    b.put_back().unwrap();
    assert_eq!(b.now(), old);
}

#[test]
fn without_a_copy_nothing_is_written() {
    let b = Bench::new();
    // the copy's name is taken by a folder
    let uid = b.work.seen().craft.unwrap().identity.uid;
    let name = format!("old-{uid}-F405-BTFL-4.5.1-1.46.txt");
    std::fs::create_dir(b.goggles.0.join(name)).unwrap();
    assert!(b
        .write(named("racer"))
        .unwrap_err()
        .contains("Backup failed"));
    assert!(b.fc.commands().is_empty());
}

#[test]
fn another_firmware_is_not_written_to() {
    let b = Bench::new();
    b.fc.state().variant = *b"INAV";
    b.power_off_and_on();
    assert!(b.save().unwrap_err().contains("Read only"));
    assert!(b.fc.commands().is_empty());
}

// ---- in the middle: between any two commands the cable comes out, it arms, or the service ends

impl Bench {
    /// The cable comes out right after this command, and goes in again. The flight controller has its battery all the time.
    fn cable_out_after(&self, command: u8, order: impl FnOnce(&Self) -> Result<String, String>) {
        self.fc.state().falls_silent_after(Some(command));
        let said = order(self).unwrap_err();
        assert!(!said.contains("nothing"), "{said}");
        self.fc.unplug(&self.goggles);
        until("gone", || !connected(&self.work));
        self.fc.state().falls_silent_after(None);
        self.fc.plug(&self.goggles);
        until("back", || connected(&self.work));
    }
    /// The service, or the goggles, are switched off and on.
    fn restart_service(&mut self) {
        let new = Work::start(self.goggles.0.clone(), self.goggles.0.clone());
        let old = std::mem::replace(&mut self.work, new.unwrap());
        old.stop();
        until("connected", || connected(&self.work));
    }
    fn second_rate_profile_changed(&self) {
        self.write(Values {
            rate_profile: Some(2),
            ..Values::default()
        })
        .unwrap();
        self.write(self.now().set(Spot::Expo(0), 40)).unwrap();
        self.write(Values {
            rate_profile: Some(1),
            ..Values::default()
        })
        .unwrap();
    }
}

#[test]
fn a_cable_out_in_the_middle_keeps_the_old_values() {
    let mut b = Bench::new();
    let old = b.now();
    b.cable_out_after(crate::msp::command::SET_NAME, |b| b.write(named("racer")));
    assert_eq!(b.now().name.as_deref(), Some("racer"));
    assert!(b.kept());
    b.restart_service();
    assert!(b.kept());
    b.put_back().unwrap();
    assert_eq!(b.now(), old);
    assert!(!b.kept());
}

#[test]
fn old_values_of_another_firmware_are_never_written() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.save().unwrap();
    assert!(b.kept());
    b.fc.state().version = [4, 5, 2];
    b.power_off_and_on();
    assert!(b.work.seen().kept.is_none());
    b.write(named("second")).unwrap();
    // the ones of the first are still there for it
    b.save().unwrap();
    b.fc.state().version = [4, 5, 1];
    b.power_off_and_on();
    assert_eq!(
        b.work.seen().kept.unwrap().old.name.as_deref(),
        Some("quad")
    );
}

#[test]
fn armed_in_the_middle_of_putting_back_it_says_where_the_aircraft_is() {
    let b = Bench::new();
    let old = b.now();
    b.second_rate_profile_changed();
    b.fc.state().arms_after = Some(crate::msp::command::SET_RC_TUNING);
    let said = b.put_back().unwrap_err();
    assert_eq!(
        b.fc.state().now.rate_profile,
        2,
        "nothing is written to an armed one"
    );
    assert!(said.contains("Active: rate profile 3, edited: 2"), "{said}");
    assert!(said.contains("Drone armed"), "{said}");
    let mut state = b.fc.state();
    (state.arms_after, state.armed) = (None, false);
    drop(state);
    b.put_back().unwrap();
    assert_eq!(b.now(), old);
    assert!(!b.kept());
}

#[test]
fn half_done_is_never_called_nothing() {
    let b = Bench::new();
    b.fc.state().arms_after = Some(crate::msp::command::SET_NAME);
    let to = named("racer").with(&Values {
        battery: b.now().set(Spot::Capacity, 900).battery,
        ..Values::default()
    });
    let said = b.write(to).unwrap_err();
    assert!(said.contains("Changed: Craft name"), "{said}");
    assert!(said.contains("Not saved"), "{said}");
    assert!(!said.contains("nothing") && said.len() < 160, "{said}");
}

#[test]
fn putting_back_after_a_save_can_be_finished_after_any_break() {
    use crate::msp::command::{SELECT_SETTING, SET_NAME, SET_RC_TUNING};
    for command in [SET_NAME, SELECT_SETTING, SET_RC_TUNING] {
        let mut b = Bench::new();
        let old = b.now();
        b.write(named("racer")).unwrap();
        b.second_rate_profile_changed();
        b.save().unwrap();
        b.cable_out_after(command, Bench::put_back);
        assert!(b.save().unwrap_err().contains("Finish"));
        assert!(b
            .order(Task::Calibrate(Box::new(b.now())))
            .unwrap_err()
            .contains("Finish"));
        b.restart_service();
        b.finish().unwrap();
        assert_eq!(b.now(), old, "after {command}");
        let state = b.fc.state();
        assert_eq!(
            (state.now.rates[2][1], &state.now.name[..]),
            (1, &b"quad"[..])
        );
        drop(state);
        assert!(b.work.seen().kept.unwrap().begun.is_none());
    }
}

#[test]
fn a_power_off_in_the_middle_leaves_nothing_wrong() {
    let b = Bench::new();
    b.fc.state().arms_after = Some(crate::msp::command::SET_NAME);
    let to = named("racer").with(&Values {
        battery: b.now().set(Spot::Capacity, 900).battery,
        ..Values::default()
    });
    b.write(to).unwrap_err();
    assert!(b.work.seen().kept.unwrap().begun.is_some());
    let mut state = b.fc.state();
    (state.arms_after, state.armed) = (None, false);
    drop(state);
    b.power_off_and_on();
    assert!(b.work.seen().kept.is_none(), "all old values are back");
}

#[test]
fn what_was_refused_before_the_first_command_changes_no_copy() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    let kept = b.work.seen().kept;
    b.fc.state().armed = true;
    let said = b.write(named("other")).unwrap_err();
    assert_eq!(said, "Drone armed. Nothing changed");
    assert_eq!(b.work.seen().kept, kept);
}

#[test]
fn what_the_transmitter_changes_is_read_again() {
    let b = Bench::new();
    let mut state = b.fc.state();
    (state.now.rate_profile, state.now.rates[2][1]) = (2, 44);
    drop(state);
    until("read again", || b.now().rate_profile == Some(2));
    assert_eq!(b.now().get(Spot::Expo(0)), Some(44));
}

#[test]
fn a_profile_changed_and_not_seen_again_is_not_saved() {
    let mut b = Bench::new();
    b.write(b.now().set(Spot::Expo(0), 40)).unwrap();
    b.fc.state().now.rate_profile = 2;
    b.restart_service();
    let said = b.save().unwrap_err();
    assert!(said.contains("Rates of profile 2 not read"), "{said}");
    assert!(!b.fc.commands().contains(&crate::msp::command::EEPROM_WRITE));
    // once active, it is known, also after another change of the profile
    for profile in [1, 2] {
        b.fc.state().now.rate_profile = profile;
        until("read", || b.now().rate_profile == Some(profile));
    }
    b.save().unwrap();
    assert_eq!(b.fc.state().saved.rates[1][1], 40);
}

#[test]
fn another_profile_after_a_save_keeps_the_first_values() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.save().unwrap();
    let to = Values {
        rate_profile: Some(2),
        ..Values::default()
    };
    b.write(to).unwrap();
    let old = b.work.seen().kept.unwrap().old;
    assert_eq!(
        (old.name.as_deref(), old.rate_profile),
        (Some("quad"), Some(1))
    );
}

#[test]
fn a_refused_change_after_a_save_keeps_the_first_values() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.save().unwrap();
    b.fc.state().ignores = Some(crate::msp::command::SET_NAME);
    b.write(named("third")).unwrap_err();
    let old = b.work.seen().kept.unwrap().old;
    assert_eq!(old.name.as_deref(), Some("quad"));
}

#[test]
fn a_save_without_an_answer_may_have_been_one() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.cable_out_after(crate::msp::command::EEPROM_WRITE, Bench::save);
    let kept = b.work.seen().kept.unwrap();
    assert_eq!(kept.tried.unwrap().name.as_deref(), Some("racer"));
    assert_eq!(kept.stored, None);
    b.put_back().unwrap();
    assert!(b.kept(), "without power the other name would come back");
    b.save().unwrap();
    assert!(b.work.seen().kept.is_none());
}

#[test]
fn a_damaged_copy_is_told_and_stays() {
    let mut b = Bench::new();
    b.write(named("racer")).unwrap();
    let files = || std::fs::read_dir(&b.goggles.0).unwrap().flatten();
    let copy = files().map(|f| f.path());
    let copy = copy
        .into_iter()
        .find(|p| p.extension().is_some_and(|e| e == "txt"));
    let copy = copy.unwrap();
    std::fs::write(&copy, "betaflight 1\nsum 00000000\n").unwrap();
    b.restart_service();
    assert!(b.work.seen().said.unwrap().unwrap_err().contains("damaged"));
    assert!(copy.with_extension("bad").exists() && !copy.exists());
}

#[test]
fn a_refused_save_is_none() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    let kept = b.work.seen().kept;
    b.fc.state().refuses = Some(crate::msp::command::EEPROM_WRITE);
    assert!(b.save().unwrap_err().contains("Not saved"));
    assert_eq!(b.work.seen().kept, kept);
}

#[test]
fn a_way_back_whose_save_had_no_answer_stays_open() {
    let b = Bench::new();
    b.write(named("racer")).unwrap();
    b.save().unwrap();
    b.put_back().unwrap();
    b.cable_out_after(crate::msp::command::EEPROM_WRITE, Bench::save);
    let kept = b.work.seen().kept.unwrap();
    assert!(kept.is_changed() && !kept.saved);
    b.save().unwrap();
    assert!(b.work.seen().kept.is_none());
}
