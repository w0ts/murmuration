//! For the tests: goggles in a folder, and a made-up Betaflight at the other end of a real serial line. Its answers have the
//! form of `src/main/msp/msp.c` in Betaflight 4.5.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use cli::{Cli, Then};
use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};

use crate::msp::command::*;
use crate::msp::other_side::{reply, take};

mod cli;

/// Band A, channel 1, 25 mW, on; a table of 5 bands with 8 channels and 3 powers.
pub const VTX: [u8; 15] = [3, 1, 1, 1, 0, 0xe9, 0x16, 1, 1, 0, 0, 1, 5, 8, 3];
/// Each byte is its own place, except the kind of rates (Actual), its limit of the throttle and the limits of the axes.
pub const RATES: [u8; 23] = [
    7, 1, 67, 68, 69, 0, 50, 8, 0, 0, 10, 11, 12, 13, 0, 100, 0xce, 7, 0xce, 7, 0xce, 7, 3,
];
/// Roll, pitch, yaw, and two more that this plugin does not know.
pub const PIDS: [u8; 15] = [45, 80, 30, 47, 84, 34, 45, 80, 0, 50, 50, 75, 40, 0, 0];
pub const BATTERY: [u8; 13] = [33, 43, 35, 0xdc, 5, 1, 1, 0x4a, 1, 0xae, 1, 0x5e, 1];
const TABLE: [[u16; 8]; 5] = [
    [5865, 5845, 5825, 5805, 5785, 5765, 5745, 5725],
    [5733, 5752, 5771, 5790, 5809, 5828, 5847, 5866],
    [5705, 5685, 5665, 0, 5885, 5905, 0, 0],
    [5740, 5760, 5780, 5800, 5820, 5840, 5860, 5880],
    [5658, 5695, 5732, 5769, 5806, 5843, 5880, 5917],
];

pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("tg-bf-{name}-{}-{number}", std::process::id()));
        fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
    pub fn put(&self, name: &str, text: &str) -> PathBuf {
        let file = self.0.join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, text).unwrap();
        file
    }
    /// A device on USB, with a serial line or without.
    pub fn usb(&self, port: &str, maker: &str, product: &str, line: Option<&str>) {
        let device = format!("sys/bus/usb/devices/{port}");
        self.put(&format!("{device}/idVendor"), maker);
        self.put(&format!("{device}/idProduct"), product);
        if let Some(line) = line {
            fs::create_dir_all(self.0.join(format!("{device}/{port}:1.0"))).unwrap();
            fs::create_dir_all(self.0.join("sys/class/tty").join(line)).unwrap();
            let link = self.0.join("sys/class/tty").join(line).join("device");
            let _ = fs::remove_file(&link);
            symlink(self.0.join(format!("{device}/{port}:1.0")), link).unwrap();
            self.put(&format!("dev/{line}"), "");
        }
    }
    /// A card that opens. Where its files are.
    pub fn card(&self) -> PathBuf {
        self.put("proc/mounts", "/dev/x /mnt/media_rw/sdcard0 exfat rw 0 0\n");
        let card = self.0.join("mnt/media_rw/sdcard0");
        fs::create_dir_all(&card).unwrap();
        card.join("Betaflight")
    }
    pub fn no_card(&self) {
        self.put("proc/mounts", "");
    }
    /// The names in the folder of the backups.
    pub fn backups(&self) -> Vec<String> {
        let all = fs::read_dir(self.0.join("mnt/media_rw/sdcard0/Betaflight"));
        let all = all.into_iter().flatten().flatten();
        let mut all: Vec<String> = all.map(|f| f.file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }
    /// Home runs, and DJI's link has no aircraft.
    pub fn nothing_in_the_air(&self) {
        self.put("vendor/tinkerglass/current/mods/home/mod.json", "");
        self.put("proc/sys/kernel/random/boot_id", "this-start\n");
        self.put("proc/5/stat", "");
        self.put("proc/uptime", "100.00 1.00\n");
        self.dji("linked=0\narmed=0\nlost=0");
    }
    pub fn dji(&self, rest: &str) {
        let text = format!("boot=this-start\npid=5\n{rest}\nat=100000\n");
        self.put("data/tinkerglass/run/radio/dji", &text);
    }
    pub fn data(&self, name: &str, text: &str) -> PathBuf {
        self.put(&format!("data/tinkerglass/{name}"), text)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// What a flight controller keeps without power.
#[derive(Clone)]
pub struct Memory {
    pub name: Vec<u8>,
    pub vtx: [u8; 15],
    pub battery: [u8; 13],
    pub rates: [[u8; 23]; 4],
    pub pids: [[u8; 15]; 4],
    pub rate_profile: u8,
    pub pid_profile: u8,
}

pub struct State {
    pub now: Memory,
    pub saved: Memory,
    pub variant: [u8; 4],
    pub api: u8,
    pub armed: bool,
    pub has_level: bool,
    /// So many more questions for its status until it is calibrated.
    pub calibrating: u32,
    pub calibrates: bool,
    /// It says yes to this command and does nothing.
    pub ignores: Option<u8>,
    /// It says no to this one.
    pub refuses: Option<u8>,
    /// It arms by itself right after this command.
    pub arms_after: Option<u8>,
    /// The transmitter chooses this rate profile right after this command.
    pub switches_after: Option<(u8, u8)>,
    pub silent: bool,
    /// The cable comes out right after this command; it was taken over.
    silent_after: Option<u8>,
    pub version: [u8; 3],
    /// Every command that changes something, in order.
    pub changed: Vec<(u8, Vec<u8>)>,
    pub cli: Cli,
    /// The cable comes out after so many commands there; its battery stays on.
    pub cut_after: Option<usize>,
}

pub struct Betaflight {
    state: Arc<Mutex<State>>,
    pub path: PathBuf,
    end: Option<File>,
}

const READS: [u8; 26] = [
    FILTER_CONFIG,
    MODE_RANGES,
    MODE_RANGES_EXTRA,
    FAILSAFE_CONFIG,
    RX_CONFIG,
    RX_MAP,
    RSSI_CONFIG,
    FEATURE_CONFIG,
    RC,
    SERIAL_CONFIG,
    V2,
    API_VERSION,
    FC_VARIANT,
    FC_VERSION,
    BOARD_INFO,
    NAME,
    BATTERY_CONFIG,
    VTX_CONFIG,
    ANALOG,
    RC_TUNING,
    PID,
    VTXTABLE_BAND,
    VTXTABLE_POWERLEVEL,
    SIMPLIFIED_TUNING,
    STATUS_EX,
    UID,
];

impl Betaflight {
    pub fn new() -> Self {
        let memory = Memory {
            name: b"quad".to_vec(),
            vtx: VTX,
            battery: BATTERY,
            rates: [RATES; 4],
            pids: [PIDS; 4],
            rate_profile: 1,
            pid_profile: 0,
        };
        let state = Arc::new(Mutex::new(State {
            now: memory.clone(),
            saved: memory,
            variant: *b"BTFL",
            api: 46,
            armed: false,
            has_level: true,
            calibrating: 0,
            calibrates: true,
            ignores: None,
            refuses: None,
            arms_after: None,
            switches_after: None,
            silent: false,
            silent_after: None,
            version: [4, 5, 1],
            changed: vec![],
            cli: Cli::default(),
            cut_after: None,
        }));
        let main = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&main).unwrap();
        unlockpt(&main).unwrap();
        let path = PathBuf::from(ptsname(&main, vec![]).unwrap().into_string().unwrap());
        // kept open: without it the line ends whenever the plugin closes it
        let end = File::options().read(true).write(true).open(&path).unwrap();
        let (side, main) = (state.clone(), File::from(main));
        thread::spawn(move || serve(main, &side));
        Betaflight {
            state,
            path,
            end: Some(end),
        }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Its plug goes into the goggles.
    pub fn plug(&self, goggles: &Folder) {
        goggles.usb("3-1", "0483", "5740", Some("ttyACM0"));
        let line = goggles.0.join("dev/ttyACM0");
        fs::remove_file(&line).unwrap();
        symlink(&self.path, line).unwrap();
    }

    pub fn unplug(&self, goggles: &Folder) {
        fs::remove_dir_all(goggles.0.join("sys/bus/usb/devices/3-1")).unwrap();
        fs::remove_file(goggles.0.join("dev/ttyACM0")).unwrap();
    }

    pub fn commands(&self) -> Vec<u8> {
        self.state().changed.iter().map(|(c, _)| *c).collect()
    }
}

impl Drop for Betaflight {
    fn drop(&mut self) {
        self.state().silent = true;
        self.end = None;
    }
}

fn serve(mut line: File, state: &Mutex<State>) {
    let mut bytes = vec![];
    let mut some = [0; 256];
    while let Ok(n @ 1..) = line.read(&mut some) {
        bytes.extend(&some[..n]);
        while state.lock().unwrap().is_text(&bytes) {
            let said = state.lock().unwrap().letter(bytes.remove(0));
            if line.write_all(said.as_bytes()).is_err() {
                return;
            }
        }
        while let Some((command, payload)) = take(&mut bytes) {
            let answer = state.lock().unwrap().answer(command, &payload);
            let Some(answer) = answer else {
                continue;
            };
            // in two pieces, as a slow line would bring it
            let (first, second) = answer.split_at(answer.len() / 2);
            if line.write_all(first).is_err() {
                return;
            }
            thread::sleep(Duration::from_millis(1));
            if line.write_all(second).is_err() {
                return;
            }
        }
    }
}

impl State {
    fn is_text(&self, bytes: &[u8]) -> bool {
        bytes
            .first()
            .is_some_and(|b| self.cli.is_open() || *b != b'$')
    }

    fn letter(&mut self, letter: u8) -> String {
        if self.silent {
            return String::new();
        }
        if !self.cli.is_open() {
            // in this mode the others start something else, or nothing
            assert!(matches!(letter, b'#' | b'!' | b'\n' | 127), "{letter}");
            let enters = letter == b'#' && !self.armed;
            return if enters {
                self.cli.enter()
            } else {
                String::new()
            };
        }
        let (said, then) = self.cli.take(letter);
        if let Then::Restarts { saves } = then {
            if saves {
                self.saved = self.now.clone();
            }
            self.now = self.saved.clone();
        }
        if self.cut_after.is_some_and(|n| self.cli.done.len() >= n) {
            (self.silent, self.cut_after) = (true, None);
            return String::new();
        }
        said
    }

    /// From now on: `None` for never.
    pub fn falls_silent_after(&mut self, command: Option<u8>) {
        self.silent_after = command;
        self.silent = false;
    }

    fn answer(&mut self, command: u8, payload: &[u8]) -> Option<Vec<u8>> {
        if self.silent {
            return None;
        }
        if READS.contains(&command) {
            let said = self.say(command, payload);
            return Some(reply(command, said.is_some(), &said.unwrap_or_default()));
        }
        self.changed.push((command, payload.into()));
        let refused = self.refuses == Some(command) || self.armed && command == EEPROM_WRITE;
        if !refused && self.ignores != Some(command) {
            self.take_over(command, payload);
        }
        self.armed |= self.arms_after == Some(command);
        if let Some((_, profile)) = self.switches_after.filter(|(c, _)| *c == command) {
            self.now.rate_profile = profile;
        }
        if self.silent_after == Some(command) {
            self.silent = true;
            return None;
        }
        let said = if command == REBOOT { payload } else { &[] };
        Some(reply(command, !refused, said))
    }

    fn say(&mut self, command: u8, payload: &[u8]) -> Option<Vec<u8>> {
        let m = &self.now;
        Some(match command {
            API_VERSION => vec![0, 1, self.api],
            FC_VARIANT => self.variant.to_vec(),
            FC_VERSION => self.version.to_vec(),
            BOARD_INFO => b"S405\0\0\x02\x1f\x04F405".to_vec(),
            UID => (0..12).collect(),
            NAME => m.name.clone(),
            BATTERY_CONFIG => m.battery.to_vec(),
            VTX_CONFIG => m.vtx.to_vec(),
            ANALOG => vec![168, 0, 0, 0, 0, 0, 0, 0x94, 0x06],
            RC_TUNING => m.rates[m.rate_profile as usize].to_vec(),
            PID => m.pids[m.pid_profile as usize].to_vec(),
            SIMPLIFIED_TUNING => vec![0; 10],
            FILTER_CONFIG | MODE_RANGES | MODE_RANGES_EXTRA | FAILSAFE_CONFIG | RX_CONFIG
            | RX_MAP => return None,
            RSSI_CONFIG | FEATURE_CONFIG | RC | SERIAL_CONFIG | V2 => return None,
            VTXTABLE_BAND => band(*payload.first()?)?,
            VTXTABLE_POWERLEVEL => {
                let mw = *["25", "200", "600"].get(usize::from(*payload.first()?) - 1)?;
                let mut p = vec![payload[0], 0, 0, 3];
                p.extend(format!("{mw:3}").bytes());
                p
            }
            _ => self.status(),
        })
    }

    fn status(&mut self) -> Vec<u8> {
        let busy = self.calibrating > 0;
        self.calibrating = self.calibrating.saturating_sub(1);
        let blocks = 1u32 << 7 | u32::from(busy) << 12;
        let mut p = vec![
            125,
            0,
            0,
            0,
            u8::from(self.has_level) | 0x20,
            0,
            self.armed.into(),
            0,
            0,
            0,
        ];
        p.extend([
            self.now.pid_profile,
            12,
            0,
            4,
            self.now.rate_profile,
            1,
            0,
            26,
        ]);
        p.extend(blocks.to_le_bytes());
        p.extend([0, 40, 0]);
        if self.api >= 48 {
            // 4 rate profiles, 3 battery profiles, the second is active
            p.extend([4, 3, 1]);
        }
        p
    }

    fn take_over(&mut self, command: u8, p: &[u8]) {
        let m = &mut self.now;
        match command {
            SET_NAME => m.name = p.into(),
            SET_VTX_CONFIG => {
                m.vtx[1..5].copy_from_slice(&[p[7], p[8], p[2], p[3]]);
                let mhz = match p[7] {
                    0 => u16::from_le_bytes([p[9], p[10]]),
                    band => TABLE[band as usize - 1][p[8] as usize - 1],
                };
                m.vtx[5..7].copy_from_slice(&mhz.to_le_bytes());
            }
            SET_BATTERY_CONFIG => m.battery.copy_from_slice(p),
            SET_RC_TUNING => m.rates[m.rate_profile as usize].copy_from_slice(p),
            SET_PID => m.pids[m.pid_profile as usize].copy_from_slice(p),
            SELECT_SETTING if p[0] & 0x80 != 0 => m.rate_profile = p[0] & 0x7f,
            SELECT_SETTING => m.pid_profile = p[0],
            EEPROM_WRITE => self.saved = self.now.clone(),
            ACC_CALIBRATION if self.calibrates => self.calibrating = 3,
            REBOOT => self.now = self.saved.clone(),
            _ => {}
        }
    }
}

fn band(number: u8) -> Option<Vec<u8>> {
    let mhz = TABLE.get(usize::from(number) - 1)?;
    let mut p = vec![number, 8];
    p.extend(b"BAND\0\0\0\0");
    p.extend([b"ABEFR"[usize::from(number) - 1], 1, 8]);
    p.extend(mhz.iter().flat_map(|m| m.to_le_bytes()));
    Some(p)
}

/// Waits for what another thread does.
pub fn until(what: &str, done: impl Fn() -> bool) {
    for _ in 0..1500 {
        if done() {
            return;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("not {what}");
}

/// A page that Home shows whole.
pub fn a_page(page: &tg_plugin::Page) {
    assert!(
        page.rows.len() < 12,
        "Home shows 12, the note is one: {page:?}"
    );
    let texts = page
        .rows
        .iter()
        .flat_map(|r| [&r.label, &r.help, &r.state, &r.value]);
    for text in texts.chain([&page.note]) {
        assert!(text.len() < 160, "{text}");
    }
}
