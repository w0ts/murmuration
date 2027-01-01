//! The real program that has DJI's radio off (`home --rest off`), on made-up goggles: whoever ends it, the radio comes back.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_pages::dji_off::{request, NOTE, REQUEST};
use home_ui::tg;

const RESET: &str = "sys/class/gpio/gpio0/value";
const POWER: &str = "sys/class/gpio/gpio96/value";

struct Made(PathBuf);

impl Drop for Made {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Made {
    fn new(what: &str) -> Self {
        let made = Self(std::env::temp_dir().join(format!("home-rest-run-{}-{what}", std::process::id())));
        for dir in ["run/radio", "system/bin", "sys/class/gpio/gpio0", "sys/bus/usb/devices/1-1"] {
            fs::create_dir_all(made.0.join(dir)).unwrap();
        }
        let root = made.0.display().to_string();
        let set = "echo \"$2\" >> steps; [ \"$2\" = 1 ] && echo running > state || echo stopped > state";
        for (name, text) in [("setprop", set), ("getprop", "cat state")] {
            let path = made.0.join("system/bin").join(name);
            fs::write(&path, format!("#!/bin/sh\ncd '{root}'\n{text}\n")).unwrap();
            fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
        }
        let (pid, at) = (std::process::id(), tg::since_power_on());
        for (name, text) in [
            ("sys/bus/usb/devices/1-1/idVendor", "2ca3\n"),
            ("sys/bus/usb/devices/1-1/idProduct", "1020\n"),
            (RESET, "1"),
            ("state", "running\n"),
            (REQUEST, &request("b", 0)),
            ("run/radio/dji", &format!("boot=b\npid={pid}\nlinked=1\narmed=-1\nlost=0\nlosses=0\nat={at}\n")),
        ] {
            fs::write(made.0.join(name), text).unwrap();
        }
        made
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap_or_default()
    }

    fn until(&self, what: &str, is: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !is() {
            assert!(Instant::now() < end, "never: {what}");
            sleep(Duration::from_millis(5));
        }
    }

    fn off(&self) -> Child {
        let child = Command::new(env!("CARGO_BIN_EXE_home")).args(["--rest", "off"]).args([&self.0, &self.0]).arg("b").spawn().unwrap();
        self.until("it is off", || self.text(RESET) == "0" && self.text("state") == "stopped\n");
        child
    }

    fn is_back(&self) -> bool {
        self.text(RESET) == "1" && self.text("state") == "running\n" && !self.0.join(NOTE).exists() && self.text("steps") == "0\n1\n"
    }
}

/// tgd's word to every program at the end of a session, 3 seconds before it ends them by force, and while Home is still there
#[test]
fn told_to_end_it_puts_the_radio_back() {
    let made = Made::new("term");
    let mut child = made.off();
    let began = Instant::now();
    assert!(Command::new("kill").args(["-TERM", &child.id().to_string()]).status().unwrap().success());
    assert_eq!(child.wait().unwrap().code(), Some(0));
    assert!(made.is_back() && began.elapsed() < Duration::from_secs(2), "{:?}", began.elapsed());
}

/// Killed between the service and the note, and the next Home finds the note: DJI's radio is not reset again. It may as well have been
/// killed right after it asked for the stop, which comes late: the service is asked to start behind that
#[test]
fn what_is_back_is_left_alone() {
    let made = Made::new("on");
    fs::write(made.0.join(NOTE), "b\n").unwrap();
    // whoever resets the radio writes this pin, too
    fs::create_dir_all(made.0.join("sys/class/gpio/gpio96")).unwrap();
    fs::write(made.0.join(POWER), "untouched").unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_home")).args(["--rest", "back"]).args([&made.0, &made.0]).arg("b").status().unwrap();
    assert_eq!((status.code(), &*made.text("steps"), made.0.join(NOTE).exists()), (Some(0), "1\n", false));
    assert_eq!(made.text(POWER), "untouched");
}
