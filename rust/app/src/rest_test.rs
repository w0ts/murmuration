//! Made-up goggles: files for the pins, scripts for the service

use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;

use home_pages::dji_off::request;

use super::*;
use crate::run::tests::STARTS;

const MS: fn(u64) -> Duration = Duration::from_millis;

struct Goggles(Rest);

impl Goggles {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("home-rest-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for dir in ["run/radio", "data/analog", "system/bin", "sys/class/gpio/gpio0", "sys/bus/usb/devices/1-1"] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        let limits = Limits { look: MS(5), service: MS(1500), back: MS(100), most: MS(20_000) };
        let g = Self(Rest { data: root.clone(), system: root, boot: "b".into(), limits });
        g.put("sys/bus/usb/devices/1-1/idVendor", "2ca3\n");
        g.put("sys/bus/usb/devices/1-1/idProduct", "1020\n");
        g.put(RESET, "1");
        g.script("setprop", "echo \"$2\" >> $D/steps; [ \"$2\" = 1 ] && echo running > $D/state || echo stopped > $D/state");
        g.script("getprop", "cat $D/state");
        g.put("state", "running\n");
        g.put(REQUEST, &request("b", 0));
        g.linked("armed=-1");
        g
    }

    fn script(&self, name: &str, text: &str) {
        let path = self.0.system.join("system/bin").join(name);
        fs::write(&path, format!("#!/bin/sh\nD='{}'\n{text}\n", self.0.system.display())).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn put(&self, name: &str, text: &str) {
        fs::write(self.0.data.join(name), text).unwrap();
    }

    fn linked(&self, more: &str) {
        let (pid, at) = (std::process::id(), tg::since_power_on());
        self.put("run/radio/dji", &format!("boot=b\npid={pid}\nlinked=1\n{more}\nlost=0\nlosses=0\nat={at}\n"));
    }

    fn has(&self, name: &str) -> bool {
        self.0.data.join(name).exists()
    }

    fn steps(&self) -> String {
        self.0.text("steps").replace('\n', "")
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0.data);
    }
}

#[test]
fn off_until_home_wants_it_back() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for how in ["request", "want", "home"] {
        let g = Goggles::new(how);
        let looks = Cell::new(0);
        let end = g.0.off(&|| {
            // the service is off, and the radio is held: only now it is over
            if g.steps() == "0" && g.0.text(RESET) == "0" {
                looks.set(looks.get() + 1);
                assert!(g.has(MARK) && g.has(NOTE) && File::open(g.0.data.join(LOCK)).unwrap().try_lock_shared().is_err());
                match how {
                    "request" => fs::remove_file(g.0.data.join(REQUEST)).unwrap(),
                    "want" => g.put(WANT, "boot=b\nseq=1\nsource=analog\n"),
                    _ => return false,
                }
            }
            true
        });
        assert_eq!((end, looks.get() > 0, &*g.steps(), &*g.0.text(RESET)), (End::Back, true, "01", "1"), "{how}");
        assert!(!g.has(MARK) && !g.has(NOTE));
    }
}

#[test]
fn nothing_is_touched_when_anything_changed() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let changes: [(&str, fn(&Goggles)); 7] = [
        ("armed", |g| g.linked("armed=1")),
        ("Backpack says armed", |g| g.put("run/radio/flying", "1\n")),
        ("Analog's note says armed", |g| g.put("data/analog/flying", "1\n")),
        ("lost", |g| g.put("run/radio/dji", "boot=b\npid=1\nlinked=0\nlost=1\nlosses=1\n")),
        ("nothing known", |g| fs::remove_file(g.0.data.join("run/radio/dji")).unwrap()),
        ("another connection", |g| g.put(REQUEST, &request("b", 3))),
        ("taken back", |g| fs::remove_file(g.0.data.join(REQUEST)).unwrap()),
    ];
    for (why, change) in changes {
        let g = Goggles::new("refused");
        change(&g);
        assert_eq!((g.0.off(&|| true), &*g.steps(), &*g.0.text(RESET)), (End::Refused, "", "1"), "{why}");
        assert!(!g.has(MARK) && !g.has(NOTE), "{why}");
    }
    let g = Goggles::new("busy");
    let lock = g.0.lock().unwrap();
    assert_eq!((g.0.off(&|| true), &*g.steps()), (End::Refused, ""));
    drop(lock);
}

#[test]
fn the_way_back() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    // one before was killed
    let g = Goggles::new("left");
    g.0.mark().unwrap();
    g.put(RESET, "0");
    assert_eq!((g.0.back(), &*g.0.text(RESET), g.has(NOTE)), (End::Back, "1", false));
    // the service does not stop: nothing stays off
    let g = Goggles::new("no-stop");
    g.script("setprop", "echo \"$2\" >> $D/steps");
    assert_eq!((g.0.off(&|| true), &*g.0.text(RESET), g.has(NOTE)), (End::Failed, "1", false));
    // the radio does not come: the note stays, so no receiver begins
    let g = Goggles::new("not-back");
    g.put("sys/bus/usb/devices/1-1/idProduct", "0000\n");
    g.0.mark().unwrap();
    assert_eq!((g.0.back(), g.has(NOTE), g.steps().matches('1').count()), (End::NotBack, true, 3));
}

/// After the longest time it comes back by itself
#[test]
fn not_for_ever() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut g = Goggles::new("most");
    g.0.limits.most = MS(100);
    assert_eq!((g.0.off(&|| true), &*g.steps()), (End::Back, "01"));
}

/// Init is late: the service is asked to stop, runs on for a while, and stops only after we have given up
#[test]
fn a_late_stop_leaves_nothing_off() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut g = Goggles::new("late");
    g.0.limits.service = MS(200);
    // whoever resets the radio writes this pin, too
    fs::create_dir_all(g.0.system.join(POWER[0]).parent().unwrap()).unwrap();
    g.put(POWER[0], "untouched");
    // the word that was asked for last counts
    g.script(
        "setprop",
        "echo \"$2\" >> $D/steps; (sleep 1; [ \"$(tail -n 1 $D/steps)\" = 1 ] && echo running > $D/state || echo stopped > $D/state) >/dev/null 2>&1 &",
    );
    assert_eq!(g.0.off(&|| true), End::Failed);
    sleep(MS(1500));
    assert_eq!((&*g.steps(), g.0.text("state").trim(), g.has(NOTE)), ("01", "running", false));
    assert_eq!(g.0.text(POWER[0]), "untouched", "a reset, with DJI's service on");
}

/// The late stop comes, and the start behind it does not help: "running" was an old word, and the note has to stay
#[test]
fn an_old_word_does_not_take_the_note() {
    let _alone = STARTS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    for left in [false, true] {
        let mut g = Goggles::new("old-word");
        g.0.limits.service = MS(1500);
        g.script("setprop", "echo \"$2\" >> $D/steps; (sleep 0.3; echo stopped > $D/state) >/dev/null 2>&1 &");
        let end = if left {
            g.0.mark().unwrap();
            g.0.back()
        } else {
            // it runs on until the stop is given up
            g.script("setprop", "echo \"$2\" >> $D/steps; [ \"$2\" = 1 ] && (sleep 0.3; echo stopped > $D/state) >/dev/null 2>&1 &");
            g.0.off(&|| true)
        };
        sleep(MS(500));
        assert_eq!((end, g.has(NOTE), g.0.text("state").trim()), (End::NotBack, true, "stopped"), "{left}");
    }
}
