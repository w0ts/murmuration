use super::*;
use crate::testing::{Betaflight, Folder};
use crate::values::Spot;

/// Goggles with nothing in the air and a flight controller on the line.
struct Bench {
    goggles: Folder,
    fc: Betaflight,
    line: Line,
    craft: Craft,
}

impl Bench {
    fn new() -> Self {
        let goggles = Folder::new("change");
        goggles.nothing_in_the_air();
        let fc = Betaflight::new();
        let mut line = Line::open(&fc.path).unwrap();
        let craft = Craft::read(&mut line).unwrap();
        Bench {
            goggles,
            fc,
            line,
            craft,
        }
    }
    fn change(&mut self, answered: Option<Question>) -> Change<'_> {
        Change {
            line: &mut self.line,
            root: &self.goggles.0,
            answered,
            touched: false,
        }
    }
    fn write(&mut self, to: &Values) -> Outcome {
        let craft = self.craft.clone();
        self.change(None).write(Some(&craft), &craft.values, to)
    }
    fn new_name(&self) -> Values {
        Values {
            name: Some("racer".into()),
            ..Values::default()
        }
    }
}

#[test]
fn everything_is_read() {
    let b = Bench::new();
    let c = &b.craft;
    assert_eq!(
        (c.identity.board.as_str(), c.voltage, c.has_vtx),
        ("F405", 1684, true)
    );
    assert_eq!(
        (c.bands.len(), c.powers.as_slice()),
        (5, &["25".into(), "200".into(), "600".into()][..])
    );
    assert_eq!(
        (c.mhz(5, 8), c.mhz(3, 4), c.mhz(9, 1), c.mhz(0, 0)),
        (5917, 0, 0, 0)
    );
    assert_eq!(c.values.name.as_deref(), Some("quad"));
    assert_eq!(c.only_shown(), None);
    assert!(b.fc.commands().is_empty(), "reading changes nothing");
}

#[test]
fn a_change_is_written_and_nothing_else() {
    let mut b = Bench::new();
    let before = b.fc.state().now.clone();
    let v = b.craft.values.set(Spot::Expo(1), 20).set(Spot::P(2), 51);
    let to = Values {
        name: Some("racer".into()),
        ..v
    };
    assert_eq!(b.write(&to), Ok(()));
    let state = b.fc.state();
    assert_eq!(state.now.name, b"racer");
    assert_eq!((state.now.rates[1][13], state.now.pids[0][6]), (20, 51));
    assert_eq!(
        (state.now.rates[0], state.now.vtx, state.now.battery),
        (before.rates[0], before.vtx, before.battery)
    );
    assert_eq!(state.saved.name, b"quad", "saving is a step of its own");
    drop(state);
    assert_eq!(b.fc.commands(), [SET_NAME, SET_RC_TUNING, SET_PID]);
    let now = values(&mut b.line).unwrap();
    assert_eq!(b.change(None).save(&now), Ok(()));
    assert_eq!(b.fc.state().saved.name, b"racer");
}

#[test]
fn a_vtx_change_arrives() {
    let mut b = Bench::new();
    let mut vtx = b.craft.values.vtx.clone().unwrap();
    (vtx.band, vtx.channel, vtx.power, vtx.pit) = (5, 3, 2, true);
    let to = Values {
        vtx: Some(vtx.clone()),
        ..Values::default()
    };
    assert_eq!(b.write(&to), Ok(()));
    assert_eq!(b.fc.state().now.vtx[1..7], [5, 3, 2, 1, 0x64, 0x16]);
    // not in the table: band E has no channel 4
    for (band, channel, power) in [(3, 4, 1), (6, 1, 1), (1, 9, 1), (1, 1, 4), (1, 1, 0)] {
        (vtx.band, vtx.channel, vtx.power) = (band, channel, power);
        let to = Values {
            vtx: Some(vtx.clone()),
            ..Values::default()
        };
        assert!(b.write(&to).unwrap_err().contains("not supported by VTX"));
    }
    assert_eq!(b.fc.commands().len(), 1);
}

#[test]
fn an_armed_aircraft_is_never_changed() {
    let mut b = Bench::new();
    b.fc.state().armed = true;
    let (to, seen) = (b.new_name(), b.craft.values.clone());
    assert!(b.write(&to).unwrap_err().contains("Drone armed"));
    for outcome in [
        b.change(None).save(&seen),
        b.change(None).calibrate(&seen),
        b.change(None).restart(),
        b.change(None).update_mode(),
    ] {
        assert!(outcome.unwrap_err().contains("armed"));
    }
    assert!(b.fc.commands().is_empty());
}

#[test]
fn it_is_asked_again_before_each_command() {
    let mut b = Bench::new();
    b.fc.state().arms_after = Some(SET_NAME);
    let to = Values {
        name: Some("racer".into()),
        ..b.craft.values.set(Spot::P(0), 50)
    };
    assert!(b.write(&to).unwrap_err().contains("armed"));
    assert_eq!(
        b.fc.commands(),
        [SET_NAME],
        "the second command was not sent"
    );
}

#[test]
fn the_goggles_own_files_count_too() {
    let mut b = Bench::new();
    let to = b.new_name();
    let flying = b.goggles.data("data/analog/flying", "");
    assert!(b.write(&to).unwrap_err().contains("Drone armed"));
    std::fs::remove_file(flying).unwrap();
    b.goggles.dji("linked=0\narmed=-1\nlost=3\naloft=3");
    assert!(b.write(&to).unwrap_err().contains("lost while armed"));
    let (craft, other) = (b.craft.clone(), Some(Question::Lost(2)));
    assert!(b
        .change(other)
        .write(Some(&craft), &craft.values, &to)
        .is_err());
    assert!(b.fc.commands().is_empty());
    let right = Some(Question::Lost(3));
    assert_eq!(
        b.change(right).write(Some(&craft), &craft.values, &to),
        Ok(())
    );
}

#[test]
fn values_out_of_limits_are_not_sent() {
    let mut b = Bench::new();
    let to = b.craft.values.set(Spot::Super(0), 201);
    assert!(b.write(&to).unwrap_err().contains("invalid value"));
    assert!(b.fc.commands().is_empty());
}

#[test]
fn a_flight_controller_that_does_not_take_it_is_found_out() {
    let mut b = Bench::new();
    b.fc.state().ignores = Some(SET_NAME);
    let to = b.new_name();
    assert!(b
        .write(&to)
        .unwrap_err()
        .contains("rejected by flight controller"));
}

#[test]
fn what_was_changed_meanwhile_is_not_overwritten() {
    let mut b = Bench::new();
    b.fc.state().now.name = b"other".to_vec();
    let to = b.new_name();
    assert!(b.write(&to).unwrap_err().contains("changed meanwhile"));
    assert!(b.fc.commands().is_empty());
}

#[test]
fn values_of_another_profile_go_there_and_the_active_one_stays() {
    let mut b = Bench::new();
    let from = b.craft.values.clone();
    let rates = from.set(Spot::Expo(0), 33).rates.get(1).unwrap().clone();
    b.fc.state().now.rate_profile = 0;
    let now = values(&mut b.line).unwrap();
    let from = from.with(&now);
    let to = Values {
        rates: [(1, rates)].into(),
        ..Values::default()
    };
    let craft = b.craft.clone();
    assert_eq!(b.change(None).write(None, &from, &to), Ok(()));
    let state = b.fc.state();
    assert_eq!(
        (
            state.now.rate_profile,
            state.now.rates[1][1],
            state.now.rates[0][1]
        ),
        (0, 33, 1)
    );
    drop(state);
    // also when it goes wrong
    b.fc.state().ignores = Some(SET_RC_TUNING);
    assert!(b
        .change(None)
        .write(None, &from.with(&to), &craft.values)
        .is_err());
    assert_eq!(b.fc.state().now.rate_profile, 0);
}

#[test]
fn calibrating_waits_for_its_end() {
    let mut b = Bench::new();
    let seen = b.craft.values.clone();
    assert_eq!(b.change(None).calibrate(&seen), Ok(()));
    b.fc.state().has_level = false;
    assert!(b
        .change(None)
        .calibrate(&seen)
        .unwrap_err()
        .contains("No accelerometer"));
    assert_eq!(b.fc.commands(), [ACC_CALIBRATION]);
}

#[test]
fn restart_and_update_mode() {
    let mut b = Bench::new();
    assert_eq!(b.change(None).restart(), Ok(()));
    assert_eq!(b.change(None).update_mode(), Ok(()));
    assert_eq!(b.fc.state().changed, [(REBOOT, vec![0]), (REBOOT, vec![1])]);
}

#[test]
fn a_silent_one_is_told() {
    let mut b = Bench::new();
    b.fc.state().silent = true;
    let to = b.new_name();
    assert!(b.write(&to).unwrap_err().contains("not responding"));
}

/// Command 99 blocks arming and disarms an aircraft that is armed. Its number is nowhere in the commands.
#[test]
fn the_command_that_disarms_is_not_known() {
    let source = include_str!("msp.rs");
    let numbers = source
        .lines()
        .filter(|l| l.contains("pub const") && l.contains(": u8 = "));
    let numbers: Vec<_> = numbers.collect();
    assert!(numbers.len() > 20);
    assert!(numbers.iter().all(|l| !l.ends_with(" 99;")));
}

#[test]
fn nothing_is_written_when_another_profile_became_active() {
    for is_rates in [true, false] {
        let mut b = Bench::new();
        let mut state = b.fc.state();
        match is_rates {
            true => state.now.rate_profile = 2,
            false => state.now.pid_profile = 2,
        }
        drop(state);
        let to = b.new_name();
        assert!(b.write(&to).unwrap_err().contains("changed meanwhile"));
        assert!(b.fc.commands().is_empty());
    }
}

#[test]
fn a_later_part_that_changed_stops_the_first_one_too() {
    let mut b = Bench::new();
    b.fc.state().now.pids[0][0] = 99;
    let to = Values {
        name: Some("racer".into()),
        ..b.craft.values.set(Spot::I(0), 50)
    };
    let said = b.write(&to).unwrap_err();
    assert!(said.contains("PIDs of profile 1 was changed"), "{said}");
    assert!(b.fc.commands().is_empty());
}

#[test]
fn what_was_not_seen_is_not_saved() {
    let mut b = Bench::new();
    let seen = b.craft.values.clone();
    // a number that has no row of its own
    b.fc.state().now.rates[1][6] = 60;
    for outcome in [b.change(None).save(&seen), b.change(None).calibrate(&seen)] {
        assert!(outcome.unwrap_err().contains("Rates of profile 2"));
    }
    b.fc.state().now.rate_profile = 0;
    let said = b.change(None).save(&seen).unwrap_err();
    assert!(said.contains("Rate profile was changed"), "{said}");
    assert!(b.fc.commands().is_empty());
}

#[test]
fn from_2026_6_on_the_battery_is_only_shown() {
    for api in [48, 49] {
        let goggles = Folder::new("change");
        goggles.nothing_in_the_air();
        let fc = Betaflight::new();
        fc.state().api = api;
        let mut line = Line::open(&fc.path).unwrap();
        let craft = Craft::read(&mut line).unwrap();
        assert_eq!((craft.only_shown(), &craft.values.battery), (None, &None));
        assert!(craft.battery.is_some());
        let mut b = Bench {
            goggles,
            fc,
            line,
            craft,
        };
        let to = b.craft.values.set(Spot::P(0), 50);
        assert_eq!(b.write(&to), Ok(()));
        assert_eq!(b.fc.commands(), [SET_PID]);
    }
}

#[test]
fn a_profile_that_the_transmitter_chose_stays() {
    let mut b = Bench::new();
    b.fc.state().switches_after = Some((SET_NAME, 3));
    let to = b.new_name();
    assert_eq!(b.write(&to), Ok(()));
    assert_eq!(b.fc.commands(), [SET_NAME]);
    assert_eq!(b.fc.state().now.rate_profile, 3);
    // with rates still to be written: they do not go anywhere
    let mut b = Bench::new();
    b.fc.state().switches_after = Some((SET_NAME, 3));
    let to = Values {
        name: Some("racer".into()),
        ..b.craft.values.set(Spot::Expo(0), 9)
    };
    assert!(b.write(&to).unwrap_err().contains("changed meanwhile"));
    assert_eq!(b.fc.commands(), [SET_NAME]);
    assert_eq!(b.fc.state().now.rate_profile, 3);
}

#[test]
fn values_of_two_other_profiles_and_a_third_one_active() {
    let mut b = Bench::new();
    let rates = b.craft.values.set(Spot::Expo(0), 33);
    let rates = rates.rates.get(1).unwrap().clone();
    let to = Values {
        rates: [(2, rates.clone()), (3, rates)].into(),
        rate_profile: Some(0),
        ..Values::default()
    };
    assert_eq!(b.write(&to), Ok(()));
    let state = b.fc.state();
    let expos: Vec<u8> = state.now.rates.iter().map(|r| r[1]).collect();
    assert_eq!((state.now.rate_profile, expos), (0, vec![1, 1, 33, 33]));
}

#[test]
fn a_choice_that_was_not_taken_over_is_left_too() {
    let mut b = Bench::new();
    let rates = b.craft.values.set(Spot::Expo(0), 33);
    let rates = rates.rates.get(1).unwrap().clone();
    // armed right after the first block: the second profile is not chosen any more
    b.fc.state().arms_after = Some(SET_RC_TUNING);
    let to = Values {
        rates: [(2, rates.clone()), (3, rates)].into(),
        ..Values::default()
    };
    assert!(b.write(&to).unwrap_err().contains("armed"));
    assert_eq!(b.fc.commands(), [SELECT_SETTING, SET_RC_TUNING]);
    // ignored: it goes back from the one before
    let mut b = Bench::new();
    let from = b.craft.values.clone();
    let mine = [2, 3];
    b.fc.state().now.rate_profile = 2;
    assert_eq!(b.change(None).settle(true, &from, &from, &mine), Ok(()));
    assert_eq!(b.fc.state().now.rate_profile, 1);
    b.fc.state().now.rate_profile = 0;
    assert_eq!(b.change(None).settle(true, &from, &from, &mine), Ok(()));
    assert_eq!(b.fc.state().now.rate_profile, 0, "somebody else's");
}
