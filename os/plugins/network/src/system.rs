//! The goggles' Wi-Fi hardware: its driver, its interface and who else uses it.

use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::net::Ipv4Addr;
use std::os::unix::fs::{chown, fchown, DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use rustix::fs::{flock, FlockOperation, OFlags};

use tg_plugin::name;

use crate::run::{run, Done, Fault, Stop};
use crate::settings::LAST_ON_2_4;

const PREFIX: &str = "wlan";
const DRIVER: &str = "sprdwl_ng";
const DRIVER_NEEDS: &str = "cfg80211";
const BOARD: &str = "data/misc/wifi/wifi_board_config.ini";
const BOARD_SOURCE: &str = "vendor/firmware/wifi_board_ww.ini";
const BOARD_MAX: usize = 32 * 1024;
/// hostapd and wpa_supplicant change to this user.
const WIFI_USER: u32 = 1010;
/// The programs that hold the radio.
const HOLDERS: [&str; 2] = ["hostapd", "wpa_supplicant"];
/// Which interface was set up, for the next start when this one is ended by force.
const RECORD: &str = "interface";
/// Beside the plugins' folders. Who holds it has the Wi-Fi: this or ELRS Backpack.
const LOCK: &str = "wifi.lock";
/// There with this start's id while the interface has the address of ELRS Backpack's radio.
const BACKPACK: &str = "backpack/radio";
/// Beside this Network: there while ELRS Backpack runs, with its process.
const BESIDE: &str = "backpack/backpack.state";
/// The radio's channel. On another one the chip has to go to and fro.
const BESIDE_CHANNEL: i32 = 1;
/// ELRS Backpack has the Wi-Fi for a moment when it starts and ends.
const CHANGES_HANDS: Duration = Duration::from_secs(8);
/// With a password in them. `last`: an earlier version kept the last network's name there.
const SECRET_FILES: [&str; 3] = ["hostapd.conf", "wpa_supplicant.conf", "last"];
/// They say who was there.
const FILES: [&str; 4] = ["dnsmasq.conf", "dnsmasq.leases", "dnsmasq.pid", "lease"];

const STEP: Duration = Duration::from_secs(5);
const APPEARS: Duration = Duration::from_secs(10);
/// The driver's own command 9 with its value 5 at 0: the chip no longer changes to another access point by itself
/// (`sprdwl_vendor_roaming_enable` in the public source of uwe5622, and in the goggles' driver).
const ROAMING_OFF: &str = "vendor send 0x001374 0x09 0x08 0x00 0x05 0x00 0x00 0x00 0x00 0x00";
const RESET: Duration = Duration::from_millis(500);
const CANNOT: &str = "Wi-Fi error";

pub struct System {
    /// `/`, but for the tests.
    pub root: PathBuf,
    /// The plugin's own.
    pub folder: PathBuf,
    /// The goggles'.
    pub name: String,
    pub stop: Stop,
}

impl System {
    pub fn program(&self, name: &str) -> Command {
        Command::new(self.root.join("system/bin").join(name))
    }

    /// Where Home and the receivers say what they have.
    pub fn home(&self) -> &Path {
        home(&self.folder)
    }

    pub fn proc(&self) -> PathBuf {
        self.root.join("proc")
    }

    pub fn sockets(&self) -> PathBuf {
        self.folder.join("sockets")
    }

    /// A program that has to succeed.
    fn step(&self, command: &mut Command, longest: Duration) -> Done<String> {
        run(command, longest, &self.stop)?
            .map_err(|e| Fault::new(CANNOT, format!("{command:?}: {e}")))
    }

    fn ip(&self, args: &[&str]) -> Done<String> {
        self.step(self.program("ip").args(args), STEP)
    }

    /// The Wi-Fi is ours until the file is closed, however this program ends.
    pub fn hold(&self) -> Done<File> {
        let end = Instant::now() + CHANGES_HANDS;
        loop {
            match self.hold_now() {
                Err(_) if self.is_held() && Instant::now() < end => {
                    self.stop.nap(Duration::from_millis(100))?;
                }
                done => return done,
            }
        }
    }

    fn is_held(&self) -> bool {
        let file = File::open(self.folder.with_file_name(LOCK));
        file.is_ok_and(|f| flock(f, FlockOperation::NonBlockingLockExclusive).is_err())
    }

    /// ELRS Backpack runs on the same chip.
    pub fn is_beside_backpack(&self) -> bool {
        let said = fs::read_to_string(self.folder.with_file_name(BESIDE)).unwrap_or_default();
        let pid = said.lines().find_map(|l| l.strip_prefix("pid="));
        pid.is_some_and(|p| {
            p.bytes().all(|b| b.is_ascii_digit()) && !p.is_empty() && self.proc().join(p).exists()
        })
    }

    /// For the hotspot: `channel`, or the radio's while ELRS Backpack runs. 5 GHz stays as it was chosen.
    pub fn channel_beside_backpack(&self, channel: i32) -> i32 {
        if channel <= LAST_ON_2_4 && self.is_beside_backpack() {
            BESIDE_CHANNEL
        } else {
            channel
        }
    }

    /// The same, or a fault at once.
    pub fn hold_now(&self) -> Done<File> {
        let path = self.folder.with_file_name(LOCK);
        let failed = |e: String| Fault::new(CANNOT, format!("{}: {e}", path.display()));
        let file = File::create(&path).map_err(|e| failed(e.to_string()))?;
        flock(&file, FlockOperation::NonBlockingLockExclusive).map_err(|e| {
            if e == rustix::io::Errno::WOULDBLOCK {
                Fault::new("ELRS Backpack is on", "it has the Wi-Fi")
            } else {
                failed(e.to_string())
            }
        })?;
        let mark = fs::read_to_string(self.folder.with_file_name(BACKPACK)).unwrap_or_default();
        let boot = fs::read_to_string(self.proc().join("sys/kernel/random/boot_id"));
        if !mark.is_empty() && boot.is_ok_and(|b| b.trim() == mark.trim()) {
            return Err(Fault::new(
                "Restart ELRS Backpack or the goggles",
                "it ended without giving the Wi-Fi back",
            ));
        }
        Ok(file)
    }

    /// DJI's own Wi-Fi: it is never touched.
    pub fn refuse_if_taken(&self) -> Done<()> {
        match self.holder() {
            Some(who) => Err(Fault::new("Wi-Fi is on", format!("{who} runs already"))),
            None => Ok(()),
        }
    }

    /// One that has ended holds nothing, also when nobody has collected it.
    fn holder(&self) -> Option<String> {
        let read =
            |process: &Path, file| fs::read_to_string(process.join(file)).unwrap_or_default();
        for process in fs::read_dir(self.proc()).ok()?.flatten().map(|p| p.path()) {
            let name = read(&process, "comm");
            let ended = || {
                // the name before it is in brackets and may hold any text
                let stat = read(&process, "stat");
                stat.rsplit(')').next().is_none_or(|rest| {
                    rest.trim_start().is_empty() || rest.trim_start().starts_with(['Z', 'X', 'x'])
                })
            };
            if HOLDERS.contains(&name.trim_end()) && !ended() {
                return Some(format!("{} ({})", name.trim_end(), process.display()));
            }
        }
        None
    }

    /// Else a driver is loaded for it.
    pub fn has_interface(&self) -> bool {
        self.interface().is_some()
    }

    /// The Wi-Fi interface with the lowest number.
    fn interface(&self) -> Option<String> {
        let all = fs::read_dir(self.root.join("sys/class/net"))
            .ok()?
            .flatten();
        let names = all.filter_map(|n| n.file_name().into_string().ok());
        names
            .filter_map(|n| Some((self.number(&n)?, n)))
            .min()
            .map(|(_, name)| name)
    }

    /// The goggles' name as a host in this network.
    pub fn host(&self, interface: &str) -> String {
        name::host(&self.name, &self.own_mark(interface))
    }

    /// The end of its hardware address: short, and always the same. Empty when it has none.
    pub fn own_mark(&self, interface: &str) -> String {
        let file = self.root.join("sys/class/net").join(interface);
        let all = fs::read_to_string(file.join("address")).unwrap_or_default();
        let parts: Vec<&str> = all.trim().split(':').collect();
        match parts[..] {
            [_, _, _, _, a, b] => format!("{a}{b}"),
            _ => String::new(),
        }
    }

    /// `None`: not a Wi-Fi interface.
    fn number(&self, name: &str) -> Option<u32> {
        let digits = name
            .strip_prefix(PREFIX)
            .filter(|d| d.bytes().all(|b| b.is_ascii_digit()))?;
        let interface = self.root.join("sys/class/net").join(name);
        let wireless = ["phy80211", "wireless"]
            .iter()
            .any(|part| interface.join(part).exists());
        digits.parse().ok().filter(|_| wireless)
    }

    /// The interface, with its driver loaded when it is not there yet. From here on it is ours.
    /// `may_load` is asked before each driver, and may take its time.
    pub fn take_interface(&self, may_load: impl Fn() -> Done<()>) -> Done<String> {
        let name = match self.interface() {
            Some(name) => name,
            None => {
                self.board_file()?;
                self.load_driver(may_load)?;
                self.wait_for_interface()?
            }
        };
        self.write(RECORD, &name)?;
        Ok(name)
    }

    fn wait_for_interface(&self) -> Done<String> {
        let end = Instant::now() + APPEARS;
        loop {
            if let Some(name) = self.interface() {
                return Ok(name);
            }
            if Instant::now() >= end {
                return Err(Fault::new(CANNOT, "the driver made no interface"));
            }
            self.stop.nap(Duration::from_millis(100))?;
        }
    }

    fn load_driver(&self, may_load: impl Fn() -> Done<()>) -> Done<()> {
        let modules = self.root.join("system/lib/modules");
        for (name, longest) in [(DRIVER_NEEDS, STEP), (DRIVER, APPEARS)] {
            let loaded = |name| self.root.join("sys/module").join(name).exists();
            let is_needed = || !self.has_interface() && !loaded(DRIVER) && !loaded(name);
            if is_needed() {
                may_load()?;
            }
            // DJI's software may have loaded it meanwhile
            if is_needed() {
                self.step(
                    self.program("insmod")
                        .arg(modules.join(name).with_extension("ko")),
                    longest,
                )?;
            }
        }
        Ok(())
    }

    /// The driver reads it. DJI makes it at the first use of its own Wi-Fi: this makes it once when it is not there, whole
    /// or not at all, and never replaces DJI's.
    fn board_file(&self) -> Done<()> {
        let (to, from) = (self.root.join(BOARD), self.root.join(BOARD_SOURCE));
        if to.exists() {
            return Ok(());
        }
        let bytes =
            fs::read(&from).map_err(|e| Fault::new(CANNOT, format!("{}: {e}", from.display())))?;
        if bytes.is_empty() || bytes.len() > BOARD_MAX {
            return Err(Fault::new(
                CANNOT,
                format!("{} has {} bytes", from.display(), bytes.len()),
            ));
        }
        match create_whole(&to, &bytes) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => {
                Err(Fault::new(CANNOT, format!("{}: {e}", to.display())))
            }
            _ => Ok(()),
        }
    }

    pub fn clear_address(&self, interface: &str) -> Done<()> {
        self.ip(&["addr", "flush", "dev", interface]).map(drop)
    }

    /// The only one it has afterwards.
    pub fn set_address(&self, interface: &str, address: &str) -> Done<()> {
        self.clear_address(interface)?;
        self.ip(&["addr", "add", address, "dev", interface])?;
        let shown = self.ip(&["-4", "addr", "show", "dev", interface])?;
        let words: Vec<&str> = shown.split_whitespace().collect();
        if words.windows(2).any(|pair| pair == ["inet", address]) {
            return Ok(());
        }
        Err(Fault::new(
            CANNOT,
            format!("{interface} did not take {address}: {shown}"),
        ))
    }

    /// While `work` runs, `to` alone is reached through this router. The way is taken back also when this was stopped.
    pub fn with_route<T>(
        &self,
        to: Ipv4Addr,
        router: Ipv4Addr,
        interface: &str,
        work: impl FnOnce() -> Done<T>,
    ) -> Done<T> {
        let (to, router) = (format!("{to}/32"), router.to_string());
        let route = |what| ["route", what, &to, "via", &router, "dev", interface];
        // its own words name the router's address
        self.ip(&route("replace")).map_err(|fault| match fault {
            Fault::Stopped => Fault::Stopped,
            _ => Fault::new(CANNOT, "no way to the time server"),
        })?;
        let done = work();
        let mut back = self.program("ip");
        if let Ok(Err(_)) = run(back.args(route("del")), RESET, &Stop::default()) {
            eprintln!("the way to the time server stays");
        }
        done
    }

    /// `Err`: why the driver did not take it.
    pub fn roaming_off(&self, interface: &str) -> Done<Result<(), String>> {
        let mut iw = self.program("iw");
        iw.args(["dev", interface]).args(ROAMING_OFF.split(' '));
        Ok(run(&mut iw, STEP, &self.stop)?.map(drop))
    }

    pub fn switch_on(&self, interface: &str) -> Done<()> {
        self.ip(&["link", "set", interface, "up"]).map(drop)
    }

    /// Ends a scan, too.
    pub fn switch_off(&self, interface: &str) -> Done<()> {
        self.ip(&["link", "set", interface, "down"]).map(drop)
    }

    /// Leaves nothing of ours, also of a run that was ended by force. The interface is only touched when it was ours and
    /// nobody else has the radio now. It is not stopped by [`System::stop`].
    pub fn clear_up(&self) {
        let ours = fs::read_to_string(self.folder.join(RECORD))
            .ok()
            .filter(|name| self.number(name).is_some());
        if let Some(name) = ours.filter(|_| self.holder().is_none()) {
            // left by one that was ended by force. Not through a link in the folder's place
            let sockets = self.sockets();
            if fs::symlink_metadata(&sockets).is_ok_and(|m| m.is_dir()) {
                remove(&sockets.join(&name));
            }
            for args in [
                ["addr", "flush", "dev", &name],
                ["link", "set", &name, "down"],
            ] {
                if let Ok(Err(e)) = run(self.program("ip").args(args), RESET, &Stop::default()) {
                    eprintln!("ip {args:?}: {e}");
                }
            }
        }
        for file in FILES.into_iter().chain([RECORD]) {
            remove(&self.folder.join(file));
        }
        // older versions had these in the plugin's folder
        for folder in [&secrets(&self.folder), &self.folder] {
            for file in SECRET_FILES {
                remove(&folder.join(file));
            }
        }
    }

    /// Into the plugin's folder, for nobody else to read.
    pub fn write(&self, file: &str, text: &str) -> Done<PathBuf> {
        write_in(&self.folder, file, text)
    }

    /// One with a password that hostapd or wpa_supplicant reads.
    pub fn write_for_wifi(&self, file: &str, text: &str) -> Done<PathBuf> {
        let folder = secrets(&self.folder);
        make_secrets_folder(&folder)
            .map_err(|e| Fault::new(CANNOT, format!("{}: {e}", folder.display())))?;
        let path = write_in(&folder, file, text)?;
        if rustix::process::geteuid().is_root() {
            chown(&path, Some(WIFI_USER), Some(WIFI_USER))
                .map_err(|e| Fault::new(CANNOT, format!("{file}: {e}")))?;
        }
        Ok(path)
    }

    /// Where they make their sockets.
    pub fn make_sockets_folder(&self) -> Done<()> {
        let path = self.sockets();
        let made = match fs::DirBuilder::new().mode(0o770).create(&path) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Ok(()),
            made => made,
        };
        made.and_then(|()| give_to_wifi(&path))
            .map_err(|e| Fault::new(CANNOT, format!("{}: {e}", path.display())))
    }
}

/// Where tinkerglass keeps everything. `folder`: the plugin's own, `run/<id>` in it.
pub fn home(folder: &Path) -> &Path {
    folder.ancestors().nth(2).unwrap_or(folder)
}

/// For the files with passwords: what is in `run` goes into tinkerglass's report (`tg diagnostics`).
pub fn secrets(folder: &Path) -> PathBuf {
    home(folder).join("data/network")
}

/// hostapd and wpa_supplicant have to get through it, not to list it.
pub fn make_secrets_folder(folder: &Path) -> io::Result<()> {
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o711)
        .create(folder)
}

/// It may be gone already.
pub fn remove(file: &Path) {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => eprintln!("{}: {e}", file.display()),
        _ => {}
    }
}

fn write_in(folder: &Path, file: &str, text: &str) -> Done<PathBuf> {
    let path = folder.join(file);
    write_own(&path, text).map_err(|e| Fault::new(CANNOT, format!("{}: {e}", path.display())))?;
    Ok(path)
}

/// A file that nobody else can read.
pub fn write_own(path: &Path, text: &str) -> io::Result<()> {
    let mut options = OpenOptions::new();
    // a link in its place would lead the write elsewhere
    options
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .custom_flags(OFlags::NOFOLLOW.bits() as i32);
    options
        .open(path)
        .and_then(|mut f| f.write_all(text.as_bytes()))
}

/// Only a real folder: a link there would give away what it leads to.
fn give_to_wifi(folder: &Path) -> io::Result<()> {
    let flags = (OFlags::DIRECTORY | OFlags::NOFOLLOW).bits() as i32;
    let folder: File = OpenOptions::new()
        .read(true)
        .custom_flags(flags)
        .open(folder)?;
    if rustix::process::geteuid().is_root() {
        fchown(&folder, Some(WIFI_USER), Some(WIFI_USER))?;
        folder.set_permissions(Permissions::from_mode(0o770))?;
    }
    Ok(())
}

/// The folder is DJI's: the file has no name there until it is complete.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn create_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use rustix::fs::{linkat, AtFlags, CWD};
    use std::os::fd::AsRawFd;
    let folder = path.parent().unwrap_or(Path::new("/"));
    let mut file = OpenOptions::new()
        .write(true)
        .mode(0o644)
        .custom_flags(OFlags::TMPFILE.bits() as i32)
        .open(folder)?;
    file.write_all(bytes)?;
    file.set_permissions(Permissions::from_mode(0o644))?;
    file.sync_all()?;
    let own = format!("/proc/self/fd/{}", file.as_raw_fd());
    Ok(linkat(CWD, own, CWD, path, AtFlags::SYMLINK_FOLLOW)?)
}

/// For the tests on a Mac.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn create_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_that_fails_leaves_no_address_in_the_log() {
        let root = std::env::temp_dir().join(format!("tg-way-{}", std::process::id()));
        fs::create_dir_all(root.join("system/bin")).unwrap();
        let system = System {
            root: root.clone(),
            folder: root.join("run/network"),
            name: String::new(),
            stop: Stop::default(),
        };
        // no `ip` is there
        let (to, router) = (Ipv4Addr::new(192, 0, 2, 1), Ipv4Addr::new(192, 0, 2, 2));
        let done = system.with_route(to, router, "wlan0", || Ok(()));
        fs::remove_dir_all(&root).unwrap();
        let Err(Fault::Failed(_, log)) = done else {
            panic!("it cannot work")
        };
        assert_eq!(log, "no way to the time server");
    }
}
