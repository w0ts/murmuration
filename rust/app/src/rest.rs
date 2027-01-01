//! `home --rest off | back <data> <system>`: DJI's radio switched off for a drone whose link the user has ended, and on again. A process of its
//! own, which Home starts (dji_off.rs): it goes on when Home ends, and then puts the radio back. Nothing is loaded into the radio.
//!
//! With DJI's own remote the link may be the drone's control, so the last look is the closest thing before the cut: Home's request stands,
//! nothing says "armed", DJI's user interface answers, and it is the same connection that the user was asked about.
//!
//!   run/radio/rest       Home: boot= rest=off losses=<n>. Gone: the radio is to come back
//!   run/radio/rest.lock  held from before the last look until DJI's radio is there again
//!   run/radio/rest.on    boot=: it may be off. For the core's guard and tg-listen
//!   run/radio/radio      the boot id: the same for Home's switch (home-disk, PLACES), so no receiver begins before

use std::fs::{self, File};
use std::io;
use std::os::unix::process::parent_id;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use home_disk::PLACES;
use home_pages::dji_off::{is_wanted, may_end, End, LOCK, MARK, NOTE, REQUEST, WANT};
use home_pages::notes;
use home_ui::{child, tg};

pub(crate) const REST_ARG: &str = "--rest";
const SERVICE: &str = "dji.sdrs_agent_service";
const STATE: &str = "init.svc.dji_sdrs_agent";
/// tg_contract.h: TG_PATH_RADIO_RESET, _POWER_1, _POWER_2, TG_PATH_USB_SYSFS
const RESET: &str = "sys/class/gpio/gpio0/value";
const POWER: [&str; 2] = ["sys/class/gpio/gpio96/value", "sys/class/gpio/gpio99/value"];
const USB: &str = "sys/bus/usb/devices";
/// DJI's firmware on the radio
const RADIO: [&str; 2] = ["2ca3", "1020"];
const TRIES: u32 = 3;
/// Whose child a program is when the one that started it has ended: Home was gone before we looked
const INIT: u32 = 1;
const TEXT: u64 = 511;

pub(crate) struct Limits {
    pub look: Duration,
    pub service: Duration,
    pub back: Duration,
    /// Then DJI's radio comes back by itself
    pub most: Duration,
}

const LIMITS: Limits =
    Limits { look: Duration::from_millis(50), service: Duration::from_secs(3), back: Duration::from_secs(20), most: Duration::from_secs(600) };

pub(crate) struct Rest {
    pub data: PathBuf,
    pub system: PathBuf,
    pub boot: String,
    pub limits: Limits,
}

/// None: we are Home
pub(crate) fn is_rest() -> Option<ExitCode> {
    let args: Vec<_> = std::env::args_os().skip(1).take(5).collect();
    if args.first()? != REST_ARG {
        return None;
    }
    let [_, what, data, system, boot] = &args[..] else { return Some(End::Failed.into()) };
    let rest = Rest { data: data.into(), system: system.into(), boot: boot.to_string_lossy().into(), limits: LIMITS };
    // at the end of a session tgd tells all programs to end, before Home is gone: the radio is put back first, within its 3 seconds
    child::ends_in_order();
    let home = parent_id();
    let end = match what.to_str() {
        Some("off") => rest.off(&|| home > INIT && parent_id() == home && !child::is_told_to_end()),
        Some("back") => rest.back(),
        _ => End::Failed,
    };
    eprintln!("home {REST_ARG}: {end:?}");
    Some(end.into())
}

fn until(most: Duration, step: Duration, is: impl Fn() -> bool) -> bool {
    let begin = Instant::now();
    loop {
        if is() {
            return true;
        }
        if begin.elapsed() >= most {
            return false;
        }
        sleep(step);
    }
}

impl Rest {
    fn text(&self, name: &str) -> String {
        notes::read(&self.data.join(name), TEXT).unwrap_or_default()
    }

    // ---- the radio ----

    fn service(&self, on: bool) -> bool {
        let set = Command::new(self.system.join("system/bin/setprop")).args([SERVICE, if on { "1" } else { "0" }]).stdin(Stdio::null()).status();
        let want = if on { "running" } else { "stopped" };
        set.is_ok_and(|s| s.success()) && until(self.limits.service, self.limits.look, || self.says(want))
    }

    /// Of DJI's service
    fn says(&self, word: &str) -> bool {
        let said = Command::new(self.system.join("system/bin/getprop")).arg(STATE).stdin(Stdio::null()).output();
        said.is_ok_and(|said| String::from_utf8_lossy(&said.stdout).trim() == word)
    }

    fn pin(&self, name: &str, value: &str) -> io::Result<()> {
        use std::io::Write;
        File::options().write(true).open(self.system.join(name))?.write_all(value.as_bytes())
    }

    fn holds(&self) -> io::Result<()> {
        self.pin(RESET, "0")
    }

    fn lets_go(&self) -> io::Result<()> {
        self.holds()?;
        // DJI's Album cuts the radio's power, and a new service does not know that. The pins are there only after it did so once
        for pin in POWER {
            match self.pin(pin, "1") {
                Err(why) if why.kind() != io::ErrorKind::NotFound => eprintln!("{pin}: {why}"),
                _ => {}
            }
        }
        sleep(Duration::from_millis(20));
        self.pin(RESET, "1")
    }

    fn is_there(&self) -> bool {
        let of = |device: &Path, name| fs::read_to_string(device.join(name)).unwrap_or_default().trim().to_owned();
        let all = fs::read_dir(self.system.join(USB)).into_iter().flatten().flatten().map(|e| e.path());
        all.into_iter().any(|device| [of(&device, "idVendor"), of(&device, "idProduct")] == RADIO)
    }

    // ---- the files ----

    fn mark(&self) -> io::Result<()> {
        notes::store(&self.data.join(MARK), &format!("boot={}\n", self.boot))?;
        notes::store(&self.data.join(NOTE), &format!("{}\n", self.boot))
    }

    /// The switch's last: from then on a receiver may begin
    fn unmark(&self) {
        for name in [MARK, NOTE] {
            match fs::remove_file(self.data.join(name)) {
                Err(why) if why.kind() != io::ErrorKind::NotFound => eprintln!("{name}: {why}"),
                _ => {}
            }
        }
    }

    fn lock(&self) -> Option<File> {
        let file = File::options().read(true).write(true).create(true).truncate(false).open(self.data.join(LOCK)).ok()?;
        // who only looks has it for a moment
        until(Duration::from_millis(200), Duration::from_millis(10), || file.try_lock().is_ok()).then_some(file)
    }

    // ---- both ways ----

    /// DJI's service runs, and its radio was not reset, or is back already
    fn is_on(&self) -> bool {
        let pin = fs::read_to_string(self.system.join(RESET)).unwrap_or_default();
        pin.trim() == "1" && self.says("running") && self.is_there()
    }

    /// While it is still on nothing is reset: that would cut a link that is there. But a stop that was asked for may come late, also one of
    /// a program that was killed. So the start is asked for behind it: init does them in their order, and a start does nothing to one that runs.
    /// "Running" may still be the word from before both: the note goes only when it stays on after our start
    fn put_back(&self) -> End {
        if self.is_on() && self.service(true) && !until(self.limits.service, self.limits.look, || !self.is_on()) {
            self.unmark();
            return End::Back;
        }
        for n in 1..=TRIES {
            let out = self.lets_go();
            if self.service(true) && out.is_ok() && until(self.limits.back, self.limits.look, || self.is_there()) {
                self.unmark();
                return End::Back;
            }
            eprintln!("DJI's radio is not back, try {n}: {out:?}");
            if n < TRIES {
                self.service(false);
            }
        }
        End::NotBack
    }

    /// What cannot be read counts as armed
    fn says_armed(&self) -> bool {
        let is_away = |e: io::Error| e.kind() == io::ErrorKind::NotFound;
        PLACES.iter().any(|p| !fs::metadata(self.data.join(p.dir).join("flying")).is_err_and(is_away))
    }

    /// Everything as it was when the user said yes, but the time
    fn may(&self) -> bool {
        let request = self.text(REQUEST);
        // read before the clock is
        let dji = self.text("run/radio/dji");
        !self.says_armed() && may_end(&request, &dji, &self.boot, tg::since_power_on(), &child::is_there)
    }

    /// `home`: it lives
    pub(crate) fn off(&self, home: &dyn Fn() -> bool) -> End {
        let Some(_lock) = self.lock() else { return End::Refused };
        // one that was killed left the radio off
        if self.text(NOTE).trim() == self.boot {
            return self.put_back();
        }
        let want = self.text(WANT);
        let stands = || home() && is_wanted(&self.text(REQUEST), &self.boot) && self.text(WANT) == want;
        if let Err(why) = self.mark() {
            eprintln!("the note about the radio: {why}");
            self.unmark();
            return End::Failed;
        }
        // the last look: nothing between it and the cut
        if !stands() || !self.may() {
            self.unmark();
            return End::Refused;
        }
        let done = self.service(false) && self.holds().map_err(|why| eprintln!("{RESET}: {why}")).is_ok();
        if done {
            until(self.limits.most, self.limits.look, || !stands());
        }
        match self.put_back() {
            End::Back if !done => End::Failed,
            end => end,
        }
    }

    pub(crate) fn back(&self) -> End {
        let Some(_lock) = self.lock() else { return End::Refused };
        self.put_back()
    }
}

#[cfg(test)]
#[path = "rest_test.rs"]
mod tests;
