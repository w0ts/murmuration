//! A service that is off runs nothing and leaves nothing: no process, port, mount, rule, route or address, no file that says
//! something is on, and nothing more in the core. However it went off. tests/off.sh runs this as root in containers without
//! any other use: the kernel's part is real, the goggles' own parts are made up.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

const SOON: Duration = Duration::from_secs(25);
/// The filter's closed ports open by themselves 30 s after the last time they were closed (ports.rs).
const SETTLES: Duration = Duration::from_secs(45);
/// What off.sh gave the made-up Wi-Fi.
const ADDRESS: &str = "192.168.77.50";
const BRIDGE: &str = "#!/bin/sh\ntrap 'rm -f \"$TG_RUN_DIR/ready\"; exit 0' TERM\necho $$ > \"$TG_RUN_DIR/ready.new\" && mv \"$TG_RUN_DIR/ready.new\" \"$TG_RUN_DIR/ready\"\nwhile :; do sleep 0.05; done\n";
const SERVICES: &[&str] = &[
    "network",
    "airdrop",
    "screencast",
    "airplay",
    "airplaytv",
    "pcdisplay",
    "firewall",
    #[cfg(feature = "betaflight")]
    "betaflight",
    "smbshare",
];
/// They begin and end with some of these.
const HELPERS: [&str; 1] = ["share"];
/// Kept on purpose, or said by a program that is gone and is only believed with its number. Below the folder of tinkerglass.
const STAYS: [&str; 21] = [
    // what was on in this power-on
    "data/core/now.json",
    // the web page's way over the cable: its next start removes it first, and after a kill nobody else could
    "run/airdrop/usb.sock",
    // empty: only who holds its lock has the Wi-Fi
    "run/wifi.lock",
    "log/fakes",
    "log/tinkerglass.log",
    "data/core/power_on",
    "data/core/choices.json",
    // empty: they have been saved once
    "data/core/chosen",
    // the network to try first, and the hotspot's own password
    "run/network/last",
    "data/network/last",
    "data/network/hotspot-password",
    // the links for players, until the setting is off
    "data/tinkerglass/data/share/link",
    "data/tinkerglass/data/share/link-feed",
    // paired devices, the filter's rules and list
    "kept",
    "data/firewall/rules.txt",
    "data/firewall/places.txt",
    // PC Display's program: the number of the one that is ready
    "run/pcdisplay/ready",
    // what the made-up programs were asked
    "fake/parent",
    "fake/daemon",
    "fake/conf",
    "look",
];

#[derive(Clone, Copy, Debug)]
enum End {
    Off,
    Killed,
    Crashed,
    Hung,
    CoreKilled,
    BothKilled,
    CoreEnds,
}

struct Goggles {
    root: PathBuf,
    home: PathBuf,
    core: Child,
}

fn put(home: &Path, file: &str, text: &str) {
    let file = home.join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

impl Goggles {
    fn new(built: &Path, name: &str) -> Self {
        let root = Path::new("/tmp").join(name);
        let _ = fs::remove_dir_all(&root);
        let home = root.join("data/tinkerglass");
        for folder in ["v/bin", "v/assets"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let pack = root.join("v/bin/tinkerglass_plugins");
        fs::copy(built.join("test-pack"), &pack).unwrap();
        fs::copy(
            built.join("tinkerglass_core"),
            root.join("v/bin/tinkerglass_core"),
        )
        .unwrap();
        for id in SERVICES.iter().copied().chain(HELPERS) {
            let info = Command::new(&pack).args([id, "--info"]).output().unwrap();
            fs::write(root.join(format!("v/assets/{id}.json")), info.stdout).unwrap();
        }
        made_up(&home, &pack);
        // the card is in: the core looks for it below its root
        put(
            &root,
            "proc/mounts",
            "/dev/block/mmcblk2p1 /mnt/media_rw/sdcard0 exfat rw 0 0\n",
        );
        let core = run(&root);
        let g = Goggles { root, home, core };
        let mut home = g.connect();
        for (id, key, value) in [
            ("network", "mode", "join"),
            ("network", "ssid", "Home"),
            ("network", "psk", "secret12"),
            ("firewall", "block_dji", "on"),
            ("firewall", "ports", "on"),
        ] {
            assert_eq!(home.ask(&format!("set\t{id}\t{key}\t{value}")), "ok");
        }
        g
    }
    fn connect(&self) -> Home {
        let end = Instant::now() + SOON;
        loop {
            match UnixStream::connect(self.home.join("run/core/core.sock")) {
                Ok(to) => return Home::new(to),
                Err(e) => assert!(Instant::now() < end, "{e}: {}", self.log()),
            }
            sleep(Duration::from_millis(20));
        }
    }
    fn log(&self) -> String {
        fs::read_to_string(self.home.join("log/tinkerglass.log")).unwrap_or_default()
    }
    /// As tgd: a second later
    fn core_again(&mut self) {
        self.core.wait().unwrap();
        sleep(Duration::from_secs(1));
        self.core = run(&self.root);
    }
    fn all_there_is(&self) -> BTreeSet<String> {
        let mut all = BTreeSet::new();
        processes(self.core.id(), &mut all);
        kernel(&mut all);
        files(&self.home, &self.home, &mut all);
        let core = PathBuf::from(format!("/proc/{}", self.core.id()));
        for part in ["fd", "task"] {
            let n = fs::read_dir(core.join(part)).map_or(0, |d| d.count());
            all.insert(format!("core: {n} in {part}"));
        }
        all
    }
}

impl Drop for Goggles {
    fn drop(&mut self) {
        let _ = self.core.kill();
        let _ = self.core.wait();
    }
}

fn run(root: &Path) -> Child {
    let mut core = Command::new(root.join("v/bin/tinkerglass_core"));
    core.arg(root).stdin(Stdio::null()).stderr(Stdio::null());
    core.spawn().unwrap()
}

/// What each service uses of the goggles.
fn made_up(home: &Path, pack: &Path) {
    for folder in [
        "log",
        "system/bin",
        "system/xbin",
        "sys/class/net/wlan0/wireless",
        "proc/net",
        "DCIM/100MEDIA",
    ] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    for program in [
        "bin/insmod",
        "bin/hostapd",
        "bin/dnsmasq",
        "bin/wpa_supplicant",
        "xbin/busybox",
    ] {
        symlink(pack, home.join("system").join(program)).unwrap();
    }
    // the filter changes the container's own rules and routes; Network's questions go to the made-up program
    let ip = format!(
        "#!/bin/sh\ncase \"$*\" in *'dev wlan0'|*'set wlan0 '*) exec -a '{0}/system/bin/ip' '{1}' \"$@\";; esac\nexec ip \"$@\"\n",
        home.display(),
        pack.display()
    );
    script(&home.join("system/bin/ip"), &ip);
    script(&home.join("bridge"), BRIDGE);
    symlink("/bin/sh", home.join("system/bin/sh")).unwrap();
    for (name, real) in [
        ("iptables", "/usr/sbin/iptables-legacy"),
        ("ip6tables", "/usr/sbin/ip6tables-legacy"),
    ] {
        if Path::new(real).exists() {
            symlink(real, home.join("system/bin").join(name)).unwrap();
        }
    }
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id").unwrap();
    for (file, text) in [
        ("DCIM/100MEDIA/a.MP4", "0123456789"),
        ("ports", "47800 47801"),
        ("port", "7000"),
        ("group", "5353"),
        ("vendor/tinkerglass/current/mods/home/mod.json", ""),
        ("proc/sys/kernel/random/boot_id", &boot),
        ("proc/1/stat", ""),
        ("fake/STATUS", "wpa_state=COMPLETED\nfreq=2437\n"),
        (
            "fake/SIGNAL_POLL",
            "RSSI=-50\nFREQUENCY=2437\nWIDTH=20 MHz\n",
        ),
        ("fake/lease", &format!("{ADDRESS} 24 3600")),
    ] {
        put(home, file, text);
    }
    let says = format!("boot={}\npid=1\nlinked=0\narmed=0\nlost=0", boot.trim());
    for folder in ["run/radio", "data/tinkerglass/run/radio"] {
        fs::create_dir_all(home.join(folder)).unwrap();
    }
    let mut last = Default::default();
    home_says(home, &says, &mut last).unwrap();
    let home = home.to_path_buf();
    std::thread::spawn(move || {
        while home_says(&home, &says, &mut last).is_ok() {
            std::thread::sleep(Duration::from_millis(500));
        }
    });
}

/// What the test's Home writes, with another time in it each time.
const SAID_AGAIN: [&str; 3] = [
    "proc/uptime",
    "run/radio/dji",
    "data/tinkerglass/run/radio/dji",
];

/// Home's word about DJI's link, again and again with the time as it is: the filter has the real `/proc`, the others the
/// made-up one. Not any more when the folder is gone. `last`: what it wrote before. A file that somebody else has changed or
/// taken away since stays like that, for the comparison to see.
fn home_says(home: &Path, says: &str, last: &mut [String; 3]) -> std::io::Result<()> {
    let uptime = fs::read_to_string("/proc/uptime")?;
    let ms = uptime.split('.').next().unwrap().parse::<u64>().unwrap() * 1000;
    let text = format!("{says}\nat={ms}\n");
    // written beside the folder: nothing of it may look like something left behind
    let new = home.with_extension("new");
    // the second for the filter, the third for those that take the screen
    for ((file, text), last) in SAID_AGAIN
        .into_iter()
        .zip([&uptime, &text, &text])
        .zip(last)
    {
        fs::write(&new, text)?;
        let file = home.join(file);
        if last.is_empty() || fs::read_to_string(&file).is_ok_and(|is| is == *last) {
            fs::rename(&new, file)?;
            last.clone_from(text);
        }
    }
    Ok(())
}

/// What is in a file, without the time that the test's Home writes anew: the line `at=`, and all of `proc/uptime` as long as it
/// is two numbers.
fn without_time(name: &str, text: &str) -> String {
    let is_time = |t: &str| {
        t.split_whitespace().count() == 2 && t.split_whitespace().all(|n| n.parse::<f64>().is_ok())
    };
    match SAID_AGAIN.iter().position(|one| *one == name) {
        Some(0) if is_time(text) => "a time".into(),
        Some(1 | 2) => text
            .split_inclusive('\n')
            .filter(|l| !l.starts_with("at="))
            .collect(),
        _ => text.into(),
    }
}

fn script(file: &Path, text: &str) {
    fs::write(file, text).unwrap();
    fs::set_permissions(file, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Everything but this test, the core and what was there before.
fn processes(core: u32, all: &mut BTreeSet<String>) {
    for (pid, line, up) in running() {
        // one without a command line has ended; the core has to collect its own
        let counts = !line.is_empty() || up == core;
        if counts && pid != 1 && pid != core && pid != std::process::id() {
            all.insert(format!("process: {line}"));
        }
    }
}

/// Number, command line (empty: it has ended) and parent of each.
fn running() -> Vec<(u32, String, u32)> {
    let all = fs::read_dir("/proc").unwrap().flatten();
    let pids = all.filter_map(|p| p.file_name().to_str()?.parse::<u32>().ok());
    pids.filter_map(|pid| {
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let rest: Vec<&str> = stat.rsplit(')').next()?.split_whitespace().collect();
        let line = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let line = String::from_utf8_lossy(&line).replace('\0', " ");
        Some((pid, line, rest[1].parse().ok()?))
    })
    .collect()
}

fn kernel(all: &mut BTreeSet<String>) {
    for table in [
        "tcp", "tcp6", "udp", "udp6", "raw", "raw6", "packet", "netlink",
    ] {
        let text = fs::read_to_string(format!("/proc/net/{table}")).unwrap_or_default();
        for line in text.lines().skip(1) {
            let words: Vec<&str> = line.split_whitespace().collect();
            match table {
                // listening, or without a connection. What is closing is nobody's any more
                "tcp" | "tcp6" if words[3] != "0A" => {}
                "packet" => {
                    all.insert(format!("packet socket on {}", words[4]));
                }
                "netlink" => {
                    // the kernel's own have no number
                    if words[2] != "0" {
                        all.insert(format!("netlink {}", words[1]));
                    }
                }
                _ => {
                    all.insert(format!("{table} port {}", words[1]));
                }
            }
        }
    }
    let sockets = fs::read_to_string("/proc/net/unix").unwrap();
    let named = sockets.lines().filter_map(|l| l.split_whitespace().nth(7));
    all.extend(named.map(|n| format!("socket {n}")));
    let mounts = fs::read_to_string("/proc/self/mounts").unwrap();
    all.extend(mounts.lines().map(|l| format!("mount {l}")));
    for what in [
        "-4 addr",
        "-6 addr",
        "link",
        "-4 route show table all",
        "-6 route show table all",
        "rule",
        "neigh show nud permanent",
        "xfrm policy",
    ] {
        say(all, "ip", &what.split(' ').collect::<Vec<_>>());
    }
    for program in ["iptables-legacy", "ip6tables-legacy"] {
        for table in ["mangle", "security", "filter", "nat"] {
            say(all, program, &["-w", "-t", table, "-S"]);
        }
    }
}

fn say(all: &mut BTreeSet<String>, program: &str, args: &[&str]) {
    let Ok(done) = Command::new(program).args(args).output() else {
        // the second container has no iptables
        return;
    };
    let text = String::from_utf8_lossy(&done.stdout);
    let lines = text.lines().filter(|l| !l.contains("valid_lft"));
    all.extend(lines.map(|l| format!("{program} {}: {}", args.join(" "), l.trim())));
}

/// With what is in them, as long as they are not a log.
fn files(home: &Path, folder: &Path, all: &mut BTreeSet<String>) {
    for item in fs::read_dir(folder).into_iter().flatten().flatten() {
        let (path, kind) = (item.path(), item.file_type().unwrap());
        let name = path.strip_prefix(home).unwrap().display().to_string();
        if STAYS.contains(&name.as_str()) {
            continue;
        }
        if kind.is_dir() {
            // an empty folder says nothing
            files(home, &path, all);
        } else if kind.is_file() {
            let text = fs::read(&path).unwrap_or_default();
            let text = without_time(&name, &String::from_utf8_lossy(&text));
            all.insert(format!("file {name}: {text}"));
        } else {
            all.insert(format!("file {name}"));
        }
    }
}

/// Home's side of the core's channel.
struct Home {
    to: UnixStream,
    from: BufReader<UnixStream>,
}

impl Home {
    fn new(to: UnixStream) -> Self {
        to.set_read_timeout(Some(SOON)).unwrap();
        let from = BufReader::new(to.try_clone().unwrap());
        Home { to, from }
    }
    fn line(&mut self) -> String {
        let mut line = String::new();
        assert!(self.from.read_line(&mut line).unwrap() > 0, "it closed");
        line.trim_end_matches('\n').into()
    }
    fn ask(&mut self, what: &str) -> String {
        writeln!(self.to, "7\t{what}").unwrap();
        loop {
            let line = self.line();
            if let Some(answer) = line.strip_suffix("\t7").filter(|a| *a == "ok") {
                return answer.into();
            }
            if line.starts_with("no\t7") {
                return line;
            }
        }
    }
    /// Phase, and the status' text.
    fn state(&mut self, id: &str) -> (String, String) {
        while self.line() != "state" {}
        let (mut here, mut phase, mut text) = (false, String::new(), String::new());
        loop {
            let line = self.line();
            let words: Vec<&str> = line.split('\t').collect();
            match words[0] {
                "end" => return (phase, text),
                "service" => here = words[1] == id,
                "phase" if here => phase = words[1].into(),
                "status" if here => text = words[2].into(),
                _ => {}
            }
        }
    }
    fn until(&mut self, id: &str, wanted: &[&str]) -> String {
        let end = Instant::now() + SOON;
        loop {
            let (phase, text) = self.state(id);
            if wanted.contains(&phase.as_str()) {
                return text;
            }
            assert!(Instant::now() < end, "{id}: {phase} {text}, not {wanted:?}");
        }
    }
}

/// The program of the service itself.
fn program(core: u32, id: &str) -> u32 {
    let own = |line: &str| line.split(' ').nth(1) == Some(id);
    let all = running();
    let found = all.iter().find(|(_, line, up)| *up == core && own(line));
    found.unwrap_or_else(|| panic!("{id} does not run")).0
}

fn signal(name: &str, pid: u32) {
    let done = Command::new("kill").args([name, &pid.to_string()]).status();
    assert!(done.unwrap().success());
}

fn start(g: &Goggles, id: &str) {
    let mut home = g.connect();
    if id == "airdrop" {
        // it does not bring back what was switched off after the last round
        assert_eq!(home.ask("on\tnetwork"), "ok");
    }
    assert_eq!(home.ask(&format!("on\t{id}")), "ok");
    home.until(id, &["on"]);
    if ["airdrop", "airplaytv", "screencast"].contains(&id) {
        // each from the state as it is: the core says nothing more when all are on already
        HELPERS
            .iter()
            .for_each(|one| drop(g.connect().until(one, &["on"])));
    }
    match id {
        // the picture is there
        "pcdisplay" => {
            assert_eq!(home.ask("press\tpcdisplay\tstart -b"), "ok");
            let end = Instant::now() + SOON;
            while !g.home.join("run/pcdisplay/ready").exists() {
                assert!(Instant::now() < end, "no picture");
                sleep(Duration::from_millis(50));
            }
        }
        // the kernel holds packets, by its queue or by our routes
        "firewall" => {
            let end = Instant::now() + SOON;
            let ours = |l: &String| l.contains("tg_filter") || l.contains("via 198.18.");
            while !g.all_there_is().iter().any(ours) {
                assert!(Instant::now() < end, "it holds nothing: {}", g.log());
                sleep(Duration::from_millis(100));
            }
            // its ports are closed while there is a network
            assert_eq!(home.ask("on\tnetwork"), "ok");
            let closed = |l: &String| l.starts_with("ip xfrm");
            while !g.all_there_is().iter().any(closed) {
                assert!(Instant::now() < end, "no port is closed: {}", g.log());
                sleep(Duration::from_millis(100));
            }
        }
        _ => {}
    }
}

fn end(g: &mut Goggles, id: &str, how: End) {
    let core = g.core.id();
    match how {
        End::Off => {
            assert_eq!(g.connect().ask(&format!("off\t{id}")), "ok");
        }
        End::Killed => signal("-KILL", program(core, id)),
        End::Crashed => signal("-ABRT", program(core, id)),
        End::Hung => signal("-STOP", program(core, id)),
        End::CoreKilled => {
            signal("-KILL", core);
            g.core_again();
        }
        End::BothKilled => {
            let service = program(core, id);
            signal("-STOP", core);
            signal("-KILL", service);
            signal("-KILL", core);
            g.core_again();
        }
        End::CoreEnds => {
            signal("-TERM", core);
            g.core_again();
        }
    }
    let mut home = g.connect();
    if matches!(how, End::CoreKilled | End::BothKilled | End::CoreEnds) {
        // the core's next start in the same power-on brings back what was on
        home.until(id, &["on", "failed"]);
        assert_eq!(home.ask(&format!("off\t{id}")), "ok");
    }
    home.until(id, &["off", "failed"]);
    // it was switched on along with the service
    assert_eq!(home.ask("off\tnetwork"), "ok");
    home.until("network", &["off", "failed"]);
}

/// What is there more, or less, than before.
fn left(before: &BTreeSet<String>, now: &BTreeSet<String>) -> Vec<String> {
    let more = now.difference(before).map(|l| format!("+ {l}"));
    let less = before.difference(now).map(|l| format!("- {l}"));
    more.chain(less).collect()
}

fn check(g: &mut Goggles, before: &BTreeSet<String>, id: &str, how: End) -> bool {
    start(g, id);
    let on = left(before, &g.all_there_is());
    assert!(!on.is_empty(), "{id}: this test does not see it");
    end(g, id, how);
    let begun = Instant::now();
    loop {
        let left = left(before, &g.all_there_is());
        if left.is_empty() {
            let took = begun.elapsed().as_millis();
            println!("ok   {id} {how:?}: nothing left after {took} ms");
            return true;
        }
        if begun.elapsed() > SETTLES {
            println!("LEFT {id} {how:?}:\n     {}", left.join("\n     "));
            return false;
        }
        sleep(Duration::from_millis(100));
    }
}

fn main() {
    let built = PathBuf::from(std::env::var_os("TEST_FOLDER").expect("tests/off.sh runs this"));
    let only = std::env::var("ONLY").unwrap_or_default();
    let mut good = true;
    for id in SERVICES.iter().filter(|id| only.is_empty() || only == **id) {
        let mut g = Goggles::new(&built, &format!("off-{id}"));
        sleep(Duration::from_millis(300));
        let before = g.all_there_is();
        let ours = |l: &&String| l.starts_with("process:") || l.contains(" port ");
        let own: Vec<_> = before.iter().filter(ours).collect();
        assert!(own.is_empty(), "nothing was switched on yet: {own:?}");
        for how in [
            End::Off,
            End::Killed,
            End::Crashed,
            End::Hung,
            End::CoreKilled,
            End::BothKilled,
            End::CoreEnds,
        ] {
            good &= check(&mut g, &before, id, how);
        }
        if !good {
            println!("{}", g.log());
        }
    }
    assert!(good, "something was left");
}
