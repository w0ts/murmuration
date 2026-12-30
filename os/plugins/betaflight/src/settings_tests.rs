use super::*;

const DIFF: &str = "# version\n# Betaflight / X 4.5.1\nbatch start\n\ndefaults nosave\n\nboard_name F405\nmanufacturer_id MADE\nmcu_id 01\n\
signature \n\nfeature -TELEMETRY\nfeature GPS\nmap TAER1234\nserial 0 64 115200 57600 0 115200\naux 0 0 0 1700 2100 0 0\n\
resource MOTOR 1 B00\nvtxtable band 1 RACE R FACTORY 5658 5695\nvtxtable bands 1\nmmix reset\n\nset craft_name = a = b\n\n\
profile 0\n\nprofile 1\n\nset p_roll = 50\n\n# restore original profile selection\nprofile 1\n\nrateprofile 0\n\nset roll_srate = 70\n\
# restore\nrateprofile 0\n\n# save configuration\nsave";

fn after(lines: &str) -> String {
    format!("batch start\ndefaults nosave\n{lines}\nsave")
}

#[test]
fn each_setting_has_its_name() {
    let all = Settings::read(DIFF).0;
    let all: Vec<_> = all.iter().map(|(n, v)| format!("{n}: {v}")).collect();
    let want = [
        "PID profile 2: p_roll: 50",
        "PID profile in use: 2",
        "aux 0: 0 0 1700 2100 0 0",
        "craft_name: a = b",
        "feature GPS: on",
        "feature TELEMETRY: off",
        "map: TAER1234",
        "rate profile 1: roll_srate: 70",
        "rate profile in use: 1",
        "resource MOTOR 1: B00",
        "serial 0: 64 115200 57600 0 115200",
        "vtxtable band 1: RACE R FACTORY 5658 5695",
        "vtxtable bands: 1",
    ];
    assert_eq!(all, want);
}

#[test]
fn what_differs_is_named_with_both_values() {
    let to = Settings::read(&after("set a = 1\nset b = 2\nset c = 3"));
    let (diff, dump) = (
        after("set b = 5\nset d = 6"),
        after("set a = 1\nset b = 5\nset d = 6"),
    );
    let item = |a: &str, b: &str| (a.to_string(), b.to_string());
    // a has the wanted value as its default here: nothing to do
    let want = [
        item("b", "5 to 2"),
        item("c", "default to 3"),
        item("d", "6 to default"),
    ];
    assert_eq!(Settings::changes(&diff, &dump, &to), want);
    let same = after("set a = 1\nset b = 2\nset c = 3");
    assert!(Settings::changes(&same, &same, &to).is_empty());
}

#[test]
fn only_settings_are_ever_sent() {
    assert!(is_whole(DIFF) && !is_whole(&DIFF[..DIFF.len() - 1]) && !is_whole(""));
    let good = commands(DIFF).unwrap();
    assert_eq!(
        good[..3],
        ["batch start", "defaults nosave", "feature -TELEMETRY"]
    );
    // the list before the yes does not have these, so they are not sent
    for word in [
        "board_name",
        "manufacturer_id",
        "mcu_id",
        "signature",
        "save",
    ] {
        assert!(!good.iter().any(|c| c.starts_with(word)), "{word}");
    }
    let long = format!("set a = {}", "x".repeat(300));
    let odd = [
        "motor 0 2000",
        "bl",
        "flash_erase",
        "exit",
        "save",
        "defaults",
        "defaults nosave",
        "serialpassthrough 0",
        "msc",
        "dshotprog 0 1",
        "escprog",
        "set\u{1b}",
        "SET a = 1",
        &long,
    ];
    for line in odd {
        assert_eq!(commands(&after(line)), Err(line), "{line}");
    }
    assert!(
        commands("set a = 1\nsave").is_err(),
        "without the defaults first"
    );
    assert!(
        commands("batch start\ndefaults nosave\nset a = 1").is_err(),
        "cut"
    );
    assert!(commands("").is_err());
}

#[test]
fn what_no_keyboard_can_type_is_left_out_and_named() {
    let text = after("set craft_name = \u{e9}t\u{e9}\nset pilot_name = a#1\nset a = 1\nprofile 1\nset profile_name = who?");
    let sent = commands(&text).unwrap();
    assert_eq!(
        sent,
        ["batch start", "defaults nosave", "set a = 1", "profile 1"]
    );
    let hand = by_hand(&text);
    assert_eq!(
        hand,
        ["PID profile 2: profile_name", "craft_name", "pilot_name"]
    );
}
