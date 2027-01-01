//! The goggles' network programs. They touch nothing of this computer: `<test>/system/bin/<name>` writes what it was asked
//! to `<test>/log`, and answers with what the test put into `<test>/fake`.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::thread::sleep;
use std::time::Duration;

/// What wpa_supplicant is told goes into the log; what it is asked does not.
const STEERS: [&str; 9] = [
    "ABORT_SCAN",
    "BLACKLIST",
    "SCAN",
    "DISABLE",
    "DISCONNECT",
    "ENABLE",
    "STA_AUTOCONNECT",
    "REASSOCIATE",
    "SET_NETWORK",
];

struct Fake {
    test: PathBuf,
    args: Vec<String>,
}

/// `None`: this was started as something else.
pub fn run() -> Option<ExitCode> {
    let mut args = std::env::args();
    let program = PathBuf::from(args.next()?);
    let name = program.file_name()?.to_str()?;
    // the pack itself, installed beside a real core
    if name == "tinkerglass_plugins" {
        return None;
    }
    if !["bin", "xbin"]
        .iter()
        .any(|folder| program.parent().is_some_and(|p| p.ends_with(folder)))
    {
        return None;
    }
    let fake = Fake {
        test: program.ancestors().nth(3)?.into(),
        args: args.collect(),
    };
    fake.log(&format!("{name} {}", fake.args.join(" ")));
    // as when the chip hangs: once
    if fake
        .args
        .iter()
        .any(|a| fs::remove_file(fake.file(&format!("{name}.{a}.once"))).is_ok())
    {
        return Some(ExitCode::FAILURE);
    }
    let well = !fake.file(&format!("{name}.fails")).exists()
        && match name {
            "ip" => fake.ip(),
            "insmod" => fake.insmod(),
            "iw" => fake.iw(),
            "getprop" => fake.tells("getprop"),
            "busybox" => fake.udhcpc(),
            "dnsmasq" => sleep_for_ever(),
            "hostapd" => fake.answer(&fake.args[0], "interface="),
            "wpa_supplicant" => fake.answer(&fake.args[4], ""),
            _ => false,
        };
    Some(if well {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn sleep_for_ever() -> bool {
    loop {
        sleep(Duration::from_secs(3600));
    }
}

impl Fake {
    fn file(&self, name: &str) -> PathBuf {
        self.test.join("fake").join(name)
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.file(name)).unwrap_or_default()
    }
    fn log(&self, line: &str) {
        let log = self.test.join("log");
        // a real core has its own logs there
        let log = if log.is_dir() { log.join("fakes") } else { log };
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log)
            .unwrap();
        // without the folder of the test, which is another one each time
        let line = line.replace(self.test.to_str().unwrap(), "");
        log.write_all(format!("{line}\n").as_bytes()).unwrap();
    }

    fn tells(&self, file: &str) -> bool {
        print!("{}", self.read(file));
        true
    }

    fn iw(&self) -> bool {
        if !self.args.iter().any(|a| a == "scan") {
            return true;
        }
        if let Ok(ms) = self.read("scan-takes").parse() {
            sleep(Duration::from_millis(ms));
        }
        self.tells("scan")
    }

    fn ip(&self) -> bool {
        match self.args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["addr", "add", address, ..] => fs::write(self.file("address"), address).is_ok(),
            ["addr", "flush", ..] => {
                let _ = fs::remove_file(self.file("address"));
                true
            }
            ["-4", "addr", "show", ..] => {
                println!(
                    "5: wlan0: <UP>\n    inet {} scope global wlan0",
                    self.read("address")
                );
                true
            }
            _ => true,
        }
    }

    fn insmod(&self) -> bool {
        let name = Path::new(&self.args[0]).file_stem().unwrap();
        fs::create_dir_all(self.test.join("sys/module").join(name)).unwrap();
        if name == "sprdwl_ng" {
            fs::create_dir_all(self.test.join("sys/class/net/wlan0/wireless")).unwrap();
        }
        true
    }

    /// Tells its script the lease in the file `lease`, or that the address is taken back.
    fn udhcpc(&self) -> bool {
        if self.file("no-names").exists() && self.args.iter().any(|a| a == "-x") {
            eprintln!("{}", self.read("no-names"));
            return false;
        }
        if let Ok(ms) = self.read("lease-takes").parse() {
            sleep(Duration::from_millis(ms));
        }
        let lease = self.read("lease");
        let script = self.args.last().unwrap();
        let event = |name: &str| {
            Command::new(script)
                .arg(name)
                .envs(vars(&lease))
                .status()
                .unwrap()
                .success()
        };
        match lease.as_str() {
            "" => event("deconfig") && event("leasefail") && false,
            "nak" => event("nak") && false,
            _ => event("deconfig") && event("bound") && self.moves(),
        }
    }

    /// From now on wpa_supplicant's state is the one in the file `after-lease`, when there is one.
    fn moves(&self) -> bool {
        let next = self.file("after-lease");
        !next.exists() || fs::rename(next, self.file("STATUS")).is_ok()
    }

    /// What wpa_supplicant tells by itself: each line of the file `events`, once.
    fn tell_events(&self, socket: &UnixDatagram, to: &std::os::unix::net::SocketAddr) {
        for event in self.read("events").lines() {
            let _ = socket.send_to_addr(event.as_bytes(), to);
        }
        let _ = fs::remove_file(self.file("events"));
    }

    /// A question gets the file with its first word as its name; the others get OK.
    fn answer(&self, conf: &str, interface: &str) -> bool {
        fs::write(
            self.file("parent"),
            std::os::unix::process::parent_id().to_string(),
        )
        .unwrap();
        fs::write(self.file("daemon"), std::process::id().to_string()).unwrap();
        let conf = fs::read_to_string(conf).unwrap();
        // all at once: the test may read it now
        fs::write(self.file("conf.new"), &conf).unwrap();
        fs::rename(self.file("conf.new"), self.file("conf")).unwrap();
        let value = |key: &str| conf.lines().find_map(|l| l.strip_prefix(key)).unwrap();
        let name = if interface.is_empty() {
            &self.args[2]
        } else {
            value(interface)
        };
        let path = Path::new(value("ctrl_interface=")).join(name);
        let _ = fs::remove_file(&path);
        let socket = UnixDatagram::bind(path).unwrap();
        let mut question = [0; 256];
        let mut listener = None;
        while let Ok((n, from)) = socket.recv_from(&mut question) {
            let question = String::from_utf8_lossy(&question[..n]).into_owned();
            if question == "ATTACH" {
                listener = Some(from.clone());
            } else if let Some(listener) = &listener {
                self.tell_events(&socket, listener);
            }
            let is_told = STEERS.iter().any(|word| question.starts_with(word));
            if is_told && question != "SCAN_RESULTS" {
                self.log(&question);
            }
            // its state changes with it, when the test says to what
            if question == "DISCONNECT" {
                let _ = fs::copy(self.file("after-disconnect"), self.file("STATUS"));
            }
            let file = self.file(question.split(' ').next().unwrap());
            let answer = fs::read_to_string(&file).unwrap_or("OK\n".into());
            // it changes right after this answer
            let _ = fs::rename(file.with_extension("next"), file);
            let _ = socket.send_to_addr(answer.as_bytes(), &from);
        }
        false
    }
}

fn vars(lease: &str) -> Vec<(&'static str, String)> {
    ["ip", "mask", "lease", "router"]
        .into_iter()
        .zip(lease.split(' ').map(String::from))
        .collect()
}
