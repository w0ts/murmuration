use super::*;

/// Files in place of devices, gone when it is dropped
struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Made {
    fn new(what: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("home-pad-{}-{what}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("boot_id"), "b1\n").unwrap();
        let made = Self(folder);
        // the numbers are others than the usual ones
        [(1, "bmi_touch"), (2, GOGGLES), (7, JOYSTICK)].iter().for_each(|(i, name)| made.add(*i, name));
        made
    }

    fn add(&self, i: usize, name: &str) {
        fs::write(self.0.join(format!("event{i}")), []).unwrap();
        fs::write(self.0.join(format!("event{i}.name")), format!("{name}\n")).unwrap();
    }

    fn at(&self) -> Devices {
        Devices::at(&self.0)
    }

    fn got(&self, i: usize) -> Vec<(u16, u16, i32)> {
        let all = fs::read(self.0.join(format!("event{i}"))).unwrap();
        assert_eq!(all.len() % EVENT, 0);
        all.chunks(EVENT).map(|one| event(one.try_into().unwrap())).collect()
    }

    fn presses(&self, i: usize, code: u16, value: i32) {
        let mut file = OpenOptions::new().append(true).open(self.0.join(format!("event{i}"))).unwrap();
        file.write_all(&[bytes(EV_KEY, code, value), bytes(EV_SYN, 0, 0)].concat()).unwrap();
    }
}

fn tapped(code: u16) -> Vec<(u16, u16, i32)> {
    vec![(EV_KEY, code, 1), (EV_SYN, 0, 0), (EV_KEY, code, 0), (EV_SYN, 0, 0)]
}

#[test]
fn as_tinkerglass_has_them() {
    let header = std::fs::read_to_string(concat!(env!("TG_SRC"), "/device/sdk/tg_contract.h")).unwrap();
    for (key, device, code) in BUTTONS {
        let name = format!("{key:?}").to_uppercase();
        assert!(header.lines().any(|l| l == format!("#define TG_KEY_{name}_CODE {code}")), "{name}");
        let number = if device == GOGGLES { "event0" } else { "event3" };
        assert!(header.lines().any(|l| l == format!("#define TG_KEY_{name}_DEV \"{number}\"")), "{name}");
    }
    let contract = std::fs::read_to_string(concat!(env!("TG_SRC"), "/contract/device.json")).unwrap();
    assert!(contract.contains(&format!("\"key_hold_ms\": {TAP_MS},")));
}

/// Up says "down" (103 is the kernel's KEY_UP), and so on: the joystick is built in turned
#[test]
fn each_button_on_its_device_down_and_up() {
    for (key, i, code) in [(Key::Up, 7, 108), (Key::Down, 7, 103), (Key::Left, 7, 106), (Key::Right, 7, 105), (Key::Ok, 2, 28), (Key::Back, 2, 158)] {
        let made = Made::new(&format!("each-{key:?}"));
        let mut says = vec![];
        let ask = format!("{} {}\n", key.number(), tg::now() + 1000);
        let began = tg::now();
        listen(ask.as_bytes(), &mut says, &mut Tapper::open(made.at(), &made.0.join("mark")).unwrap()).unwrap();
        assert!(tg::now() - began >= TAP_MS);
        assert_eq!((says, made.got(i)), (vec![DONE], tapped(code)), "{key:?}");
        assert!(made.got(1).is_empty() && made.got(9 - i).is_empty(), "{key:?}: on another device, too");
    }
}

#[test]
fn what_is_not_tapped() {
    let made = Made::new("not");
    let says = |ask: String| {
        let mut says = vec![];
        let done = listen(ask.as_bytes(), &mut says, &mut Tapper::open(made.at(), &made.0.join("mark")).unwrap());
        (done.is_ok(), says)
    };
    let soon = || tg::now() + 1000;
    assert_eq!(says(format!("5 {}\n", tg::now() - 1)), (true, vec![NOT]), "too late");
    for i in [2, 7] {
        let down = made.0.join(format!("event{i}.down"));
        fs::write(&down, []).unwrap();
        assert_eq!(says(format!("5 {}\n1 {}\n", soon(), soon())), (true, vec![NOT, NOT]), "a button of event{i} is down");
        fs::remove_file(down).unwrap();
    }
    // held is none of ours, nor is what nobody knows
    assert_eq!(says(format!("{} {}\n", Key::Exit.number(), soon())), (false, vec![FAILED]));
    for bad in ["8 1\n", "ok 1\n", "5\n", "\n"] {
        assert_eq!(says(bad.into()), (false, vec![]), "{bad:?}");
    }
    assert!(made.got(2).is_empty() && made.got(7).is_empty());
}

/// Without the names nothing is written anywhere
#[test]
fn only_the_named_devices() {
    let made = Made::new("names");
    fs::remove_file(made.0.join("event7.name")).unwrap();
    assert!(Tapper::open(made.at(), &made.0.join("mark")).is_err());
    let mut watch = Watch::new(made.at());
    watch.look(0);
    assert!(!watch.sees());
    // DJI's program was started again, and the joystick has another number
    made.add(12, JOYSTICK);
    assert!(watch.look(AGAIN_MS - 1).is_none() && watch.look(AGAIN_MS).is_some() && watch.sees());
    assert!(Tapper::open(made.at(), &made.0.join("mark")).is_ok());
}

#[test]
fn the_wearers_and_our_own() {
    let made = Made::new("watch");
    made.presses(2, 158, 1);
    let mut watch = Watch::new(made.at());
    assert!(watch.look(0).is_some(), "what was pressed before is not known");
    assert!(watch.look(50).is_none());
    // ours come back
    watch.expect(Key::Up, 100);
    made.presses(7, 108, 1);
    assert!(watch.look(150).is_none());
    made.presses(7, 108, 0);
    assert!(watch.look(200).is_none());
    // the wearer's: the same button, another one meanwhile, and only its end
    made.presses(7, 108, 1);
    assert!(watch.look(250).is_some());
    watch.expect(Key::Ok, 300);
    made.presses(2, 28, 1);
    made.presses(7, 105, 1);
    assert!(watch.look(350).is_some());
    made.presses(2, 28, 0);
    assert!(watch.look(400).is_none());
    made.presses(7, 105, 0);
    assert!(watch.look(450).is_some());
    // ours never came: nothing of the wearer's is taken for it later
    watch.expect(Key::Ok, 500);
    assert!(watch.look(500 + OWN_MS).is_none());
    made.presses(2, 28, 1);
    assert!(watch.look(550 + OWN_MS).is_some());
    watch.expect(Key::Ok, 2000);
    watch.forget();
    made.presses(2, 28, 1);
    assert!(watch.look(2050).is_some());
    // the Motion 3 comes, and is used
    made.add(9, MOTION[0]);
    assert!(watch.look(2000 + 2 * AGAIN_MS).is_some() && watch.look(2050 + 2 * AGAIN_MS).is_none());
    made.presses(9, 158, 1);
    assert!(watch.look(2100 + 2 * AGAIN_MS).is_some());
}

#[test]
fn what_was_lost_may_have_been_the_wearers() {
    let own = &mut VecDeque::new();
    assert!(Watch::is_wearers(own, (EV_SYN, SYN_DROPPED, 0)) && !Watch::is_wearers(own, (EV_SYN, 0, 0)));
}

#[test]
fn what_came_while_nobody_looked_has_its_time() {
    let made = Made::new("times");
    let mut watch = Watch::new(made.at());
    watch.open(100);
    assert_eq!(watch.look(5000), Some(100), "opened: nobody knows");
    let presses = |at: i64| {
        let mut one = bytes(EV_KEY, 105, 1);
        one[..8].copy_from_slice(&(at / 1000).to_ne_bytes());
        one[8..16].copy_from_slice(&(at % 1000 * 1000).to_ne_bytes());
        OpenOptions::new().append(true).open(made.0.join("event7")).unwrap().write_all(&one).unwrap();
    };
    [6200, 7345].iter().for_each(|at| presses(*at));
    assert_eq!((watch.look(20_000), watch.look(20_050)), (Some(7345), None));
    // without a time, or with one of another clock, it is now
    [0, 99_000_000].iter().for_each(|at| presses(*at));
    assert_eq!(watch.look(21_000), Some(21_000));
}

/// Whatever is in the mark: only one of ours is let go, once, and only in the start of the goggles that it is about. The mark is empty then
#[test]
fn what_the_mark_says() {
    for (text, on, code) in [("b1 omc_keys 108\n", 7, 108), ("b1 gpio_keys 158\n", 2, 158)] {
        let made = Made::new(&format!("mark-{code}"));
        let mark = made.0.join("mark");
        fs::write(&mark, text).unwrap();
        assert!(Mark::is_set(&mark));
        drop(Tapper::open(made.at(), &mark).unwrap());
        drop(Tapper::open(made.at(), &mark).unwrap());
        assert_eq!((made.got(on), Mark::is_set(&mark)), (vec![(EV_KEY, code, 0), (EV_SYN, 0, 0)], false));
    }
    for text in [
        "b1 omc_keys 28\n",
        "b1 bmi_touch 1\n",
        "b1 omc",
        "\n",
        "b1 ../event1 28",
        "omc_keys 108\n",
        "b0 omc_keys 108\n",
        "b1b omc_keys 108\n",
        "b1 omc_keys 108",
    ] {
        let made = Made::new("mark-bad");
        let mark = made.0.join("mark");
        fs::write(&mark, text).unwrap();
        Tapper::open(made.at(), &mark).unwrap();
        assert!([1, 2, 7].iter().all(|i| made.got(*i).is_empty()) && !Mark::is_set(&mark), "{text:?}");
    }
    // DJI's program was started again: the joystick is another one, and nothing is down on it
    let made = Made::new("mark-gone");
    let mark = made.0.join("mark");
    fs::write(&mark, "b1 omc_keys 108\n").unwrap();
    fs::remove_file(made.0.join("event7.name")).unwrap();
    assert!(Tapper::open(made.at(), &mark).is_err() && !Mark::is_set(&mark));
}
