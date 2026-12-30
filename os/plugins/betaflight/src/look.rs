//! Filters, modes, failsafe, receiver and ports: read, and put in words. Nothing here is written. The places of the bytes are
//! those of Betaflight 4.1 to 2026.12, `src/main/msp/msp.c` there.

use crate::craft::may;
use crate::fc::u16_at;
use crate::line::{Fault, Line};
use crate::list::on_off;
use crate::msp::command::*;
use crate::msp::{answer_v2, question_v2};

/// Ports with more than 16 functions: version 2 of MSP, since this version.
const COMMON_SERIAL_CONFIG: u16 = 0x1009;
const LONG_PORTS_SINCE: u8 = 43;
/// The number of dynamic notches; before it they were a feature, on or off.
const NOTCHES_SINCE: u8 = 44;
const NOTCHES: u32 = 1 << 29;
/// The time for a landing is in seconds. Before it was in tenths.
const LANDING_SECONDS_SINCE: u8 = 47;

/// The answers as they came. None: this version does not have it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    api: u8,
    filters: Option<Vec<u8>>,
    ranges: Option<Vec<u8>>,
    logic: Option<Vec<u8>>,
    failsafe: Option<Vec<u8>>,
    receiver: Option<Vec<u8>>,
    order: Option<Vec<u8>>,
    rssi: Option<u8>,
    features: u32,
    channels: Vec<u16>,
    ports: Option<Vec<(u8, u32)>>,
}

/// One line of a page.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fact {
    pub what: String,
    pub value: String,
    pub state: &'static str,
    pub help: &'static str,
}

fn fact(what: &str, value: impl Into<String>, help: &'static str) -> Fact {
    Fact {
        what: what.into(),
        value: value.into(),
        state: "",
        help,
    }
}

fn u32_at(p: &[u8], at: usize) -> Option<u32> {
    let four = p.get(at..at + 4)?;
    Some(u32::from_le_bytes([four[0], four[1], four[2], four[3]]))
}

/// One number and the functions of each port, a bit for each. `head`: before the first; `long`: 4 bytes of bits, not 2.
fn ports(p: &[u8], head: usize, long: bool) -> Option<Vec<(u8, u32)>> {
    let one = |p: &[u8]| {
        let bits = if long {
            u32_at(p, 1)?
        } else {
            u32::from(u16_at(p, 1)?)
        };
        Some((p[0], bits))
    };
    p.get(head..)?
        .chunks_exact(if long { 9 } else { 7 })
        .map(one)
        .collect()
}

impl Look {
    pub fn read(line: &mut Line, api: u8) -> Result<Self, Fault> {
        let mut ask = |command: u8| may(line.ask(command, &[]), |p| Some(p.to_vec()));
        let look = Look {
            api,
            filters: ask(FILTER_CONFIG)?,
            ranges: ask(MODE_RANGES)?,
            logic: ask(MODE_RANGES_EXTRA)?,
            failsafe: ask(FAILSAFE_CONFIG)?,
            receiver: ask(RX_CONFIG)?,
            order: ask(RX_MAP)?,
            rssi: ask(RSSI_CONFIG)?.and_then(|p| p.first().copied()),
            features: ask(FEATURE_CONFIG)?
                .and_then(|p| u32_at(&p, 0))
                .unwrap_or(0),
            channels: channels(&ask(RC)?.unwrap_or_default()),
            ports: None,
        };
        let ports = if api >= LONG_PORTS_SINCE {
            let answer = line.ask(V2, &question_v2(COMMON_SERIAL_CONFIG));
            let long = |p: &[u8]| ports(answer_v2(COMMON_SERIAL_CONFIG, p)?, 1, true);
            may(answer, long)?
        } else {
            may(line.ask(SERIAL_CONFIG, &[]), |p| ports(p, 0, false))?
        };
        Ok(Look { ports, ..look })
    }

    pub fn filters(&self) -> Vec<Fact> {
        self.filters
            .as_deref()
            .and_then(|p| self.filter_facts(p))
            .unwrap_or_default()
    }

    fn filter_facts(&self, p: &[u8]) -> Option<Vec<Fact>> {
        let at = |i: usize| u16_at(p, i);
        let hz = |n: u16| {
            if n == 0 {
                "off".to_string()
            } else {
                format!("{n} Hz")
            }
        };
        // two frequencies: it moves between them with the throttle
        let moving = |low: u16, high: u16, fixed: u16| match low {
            0 => hz(fixed),
            _ => format!("{low} to {high} Hz"),
        };
        let notch = |center: u16, cutoff: u16| match center {
            0 => "off".to_string(),
            _ => format!("{center} Hz, cutoff {cutoff} Hz"),
        };
        let (low, high) = (at(41)?, at(45));
        let count = if self.api >= NOTCHES_SINCE {
            *p.get(48)?
        } else {
            u8::from(self.features & NOTCHES != 0)
        };
        let range = high.map_or(format!("from {low} Hz"), |high| {
            format!("{low} to {high} Hz")
        });
        let dynamic = match count {
            0 => "off".into(),
            _ if self.api < NOTCHES_SINCE => range,
            n => format!("{n} per axis, {range}"),
        };
        let rpm = match *p.get(43)? {
            0 => "off".into(),
            n => format!("{n} harmonics, from {} Hz", p.get(44)?),
        };
        Some(vec![
            fact(
                "RPM filter",
                rpm,
                "Follows the motor speed. Bidirectional DShot required",
            ),
            fact(
                "Dynamic notch",
                dynamic,
                "Follows frame vibrations in flight",
            ),
            fact(
                "Gyro low-pass 1",
                moving(at(29)?, at(31)?, at(20)?),
                "Lower: less noise, more delay",
            ),
            fact(
                "Gyro low-pass 2",
                hz(at(22)?),
                "Lower: less noise, more delay",
            ),
            fact(
                "Gyro notch 1",
                notch(at(5)?, at(7)?),
                "Blocks a fixed frequency",
            ),
            fact(
                "Gyro notch 2",
                notch(at(13)?, at(15)?),
                "Blocks a fixed frequency",
            ),
            fact(
                "D-term low-pass 1",
                moving(at(33)?, at(35)?, at(1)?),
                "Lower: cooler motors, more delay",
            ),
            fact(
                "D-term low-pass 2",
                hz(at(26)?),
                "Lower: cooler motors, more delay",
            ),
            fact(
                "D-term notch",
                notch(at(9)?, at(11)?),
                "Blocks a fixed frequency",
            ),
            fact("Yaw low-pass", hz(at(3)?), "Yaw only"),
        ])
    }

    /// Only the ranges that are set.
    pub fn modes(&self) -> Vec<Fact> {
        let ranges = self.ranges.as_deref().unwrap_or_default();
        let logic = self
            .logic
            .as_deref()
            .and_then(|p| p.get(1..))
            .unwrap_or_default();
        let mut logic = logic.as_chunks::<3>().0.iter();
        let mode = |p: &[u8; 4]| {
            // each has its place in both answers
            let (is_and, linked) = logic.next().map_or((false, 0), |l| (l[1] == 1, l[2]));
            let (aux, start, end) = (p[1], p[2], p[3]);
            if linked != 0 {
                return Some(fact(
                    &mode_name(p[0]),
                    mode_name(linked),
                    "Follows the other mode",
                ));
            }
            if start >= end {
                return None;
            }
            let us = |step: u8| 900 + 25 * u16::from(step);
            let and = if is_and { "AND " } else { "" };
            let value = format!(
                "{and}AUX {}, {} to {}",
                u16::from(aux) + 1,
                us(start),
                us(end)
            );
            let now = self.channels.get(4 + usize::from(aux));
            let is_in = now.is_some_and(|n| (us(start)..us(end)).contains(n));
            let help = if is_and {
                "All AND ranges together"
            } else {
                "Mode on within the switch range"
            };
            Some(Fact {
                state: if is_in { "Switch in range now" } else { "" },
                ..fact(&mode_name(p[0]), value, help)
            })
        };
        ranges.as_chunks::<4>().0.iter().filter_map(mode).collect()
    }

    pub fn failsafe(&self) -> Vec<Fact> {
        self.failsafe
            .as_deref()
            .and_then(|p| self.failsafe_facts(p))
            .unwrap_or_default()
    }

    fn failsafe_facts(&self, p: &[u8]) -> Option<Vec<Fact>> {
        let tenths = |n: u16| format!("{}.{} s", n / 10, n % 10);
        let switch = match p.get(4)? {
            0 => "Stage 1, channel values",
            1 => "Kill, motors off",
            2 => "Stage 2, the action",
            _ => "?",
        };
        let action = *p.get(7)?;
        let name = ["Land", "Drop", "GPS rescue"].get(usize::from(action));
        let mut all = vec![
            fact(
                "Action",
                *name.unwrap_or(&"?"),
                "Stage 2, after signal loss and delay",
            ),
            fact(
                "Delay",
                tenths(p[0].into()),
                "From signal loss to the action",
            ),
        ];
        if action == 0 {
            let time = u16::from(p[1]);
            let time = if self.api >= LANDING_SECONDS_SINCE {
                format!("{time} s")
            } else {
                tenths(time)
            };
            all.push(fact("Landing time", time, "Motors off afterwards"));
            all.push(fact(
                "Landing throttle",
                u16_at(p, 2)?.to_string(),
                "Too high: climbs. Too low: falls",
            ));
        }
        all.push(fact(
            "Low throttle time",
            tenths(u16_at(p, 5)?),
            "Throttle low for longer: motors off at once",
        ));
        all.push(fact(
            "Failsafe switch",
            switch,
            "Effect of the FAILSAFE mode",
        ));
        Some(all)
    }

    pub fn receiver(&self) -> Vec<Fact> {
        let has = |bit: u32| self.features >> bit & 1 == 1;
        let kinds = [
            (3, "Serial"),
            (25, "SPI, on the board"),
            (14, "MSP"),
            (0, "PPM"),
            (13, "PWM"),
            (1, "UDP"),
        ];
        let kind = kinds
            .iter()
            .find(|(bit, _)| has(*bit))
            .map_or("none", |(_, name)| *name);
        let mut all = vec![fact("Input", kind, "How the receiver connects")];
        let p = self.receiver.as_deref().unwrap_or_default();
        if let (Some(provider), true) = (p.first(), has(3)) {
            all.push(fact(
                "Protocol",
                self.protocol(*provider),
                "Same as set on the receiver",
            ));
        }
        if let Some(order) = self.order.as_deref().and_then(order) {
            all.push(fact("Channel order", order, "Same as on the transmitter"));
        }
        if let (Some(high), Some(low)) = (u16_at(p, 1), u16_at(p, 5)) {
            all.push(fact(
                "Stick limits",
                format!("{low} / {high}"),
                "Below: stick low. Above: stick high",
            ));
        }
        if let Some(rssi) = self.rssi {
            let channel = match rssi {
                0 => "off".into(),
                n @ 1..=4 => format!("channel {n}"),
                n => format!("AUX {}", n - 4),
            };
            all.push(fact(
                "RSSI channel",
                channel,
                "Channel with the signal strength",
            ));
        }
        all.push(fact(
            "Telemetry",
            on_off(has(10)),
            "Drone data to the transmitter",
        ));
        let now = |channels: &[u16]| {
            let all: Vec<String> = channels.iter().map(u16::to_string).collect();
            all.join(" ")
        };
        if let Some((sticks, aux)) = self.channels.split_at_checked(4) {
            all.push(fact(
                "Sticks now",
                now(sticks),
                "Roll, pitch, yaw, throttle",
            ));
            all.push(fact(
                "AUX now",
                now(&aux[..aux.len().min(8)]),
                "AUX 1 and following",
            ));
        }
        all
    }

    fn protocol(&self, provider: u8) -> &'static str {
        const NAMES: [&str; 17] = [
            "Spektrum 1024",
            "Spektrum 2048",
            "SBUS",
            "SUMD",
            "SUMH",
            "XBUS B",
            "XBUS B RJ01",
            "IBUS",
            "Jeti EX Bus",
            "CRSF",
            "SRXL",
            "custom",
            "FPort",
            "SRXL2",
            "GHST",
            "Spektrum 1024",
            "MAVLink",
        ];
        match provider {
            // since 4.5 the first one says that none is chosen
            0 if self.api >= NONE_SINCE => "none",
            n => NAMES.get(usize::from(n)).unwrap_or(&"?"),
        }
    }

    pub fn ports(&self) -> Vec<Fact> {
        let ports = self.ports.as_deref().unwrap_or_default();
        let port = |(id, bits): &(u8, u32)| {
            let all: Vec<&str> = (0..32)
                .filter(|bit| bits >> bit & 1 == 1)
                .map(|bit| self.function(bit))
                .collect();
            let value = if all.is_empty() {
                "not used".into()
            } else {
                all.join(", ")
            };
            let help = if *id == USB {
                "Connection to the goggles"
            } else {
                "Function set for the port"
            };
            fact(&port_name(*id), value, help)
        };
        ports.iter().map(port).collect()
    }

    /// `serialPortFunction_e`.
    fn function(&self, bit: u32) -> &'static str {
        match bit {
            0 => "MSP",
            1 => "GPS",
            2 => "FrSky telemetry",
            3 => "HoTT telemetry",
            4 => "LTM telemetry",
            5 => "SmartPort",
            6 => "Receiver",
            7 => "Blackbox",
            9 => "MAVLink",
            10 => "ESC sensor",
            11 => "SmartAudio",
            12 => "IBUS telemetry",
            13 => "Tramp",
            14 => "RunCam",
            15 => "Lidar",
            // this place was a second lidar's before
            19 if self.api < TEXT_SINCE => "Lidar",
            16 => "FrSky OSD",
            17 => "MSP DisplayPort",
            18 => "Gimbal",
            19 | 20 => "OSD text",
            _ => "other",
        }
    }
}

const NONE_SINCE: u8 = 46;
const TEXT_SINCE: u8 = 49;

fn channels(p: &[u8]) -> Vec<u16> {
    p.as_chunks::<2>()
        .0
        .iter()
        .map(|two| u16::from_le_bytes(*two))
        .collect()
}

/// "AETR1234": at each place the letter of what comes there.
fn order(map: &[u8]) -> Option<String> {
    let mut all = [b'?'; 8];
    for (place, letter) in map.iter().zip(*b"AERT1234") {
        *all.get_mut(usize::from(*place))? = letter;
    }
    Some(all.iter().map(|b| char::from(*b)).collect())
}

const USB: u8 = 20;

/// `serialPortIdentifier_e`. The numbers of the UARTs changed in 2025.12; both ways of counting have their own range.
fn port_name(id: u8) -> String {
    match id {
        0..=9 => format!("UART {}", id + 1),
        USB => "USB".into(),
        30 | 31 => format!("SoftSerial {}", id - 29),
        40 => "LPUART 1".into(),
        50..=65 => format!("UART {}", id - 50),
        70..=79 => format!("PIO UART {}", id - 70),
        _ => format!("Port {id}"),
    }
}

/// `boxes` in `src/main/msp/msp_box.c`: the numbers never change.
fn mode_name(id: u8) -> String {
    let name = match id {
        0 => "ARM",
        1 => "ANGLE",
        2 => "HORIZON",
        3 => "ALTITUDE HOLD",
        4 => "ANTI GRAVITY",
        5 => "MAG",
        6 => "HEADFREE",
        7 => "HEADADJ",
        8 => "CAMSTAB",
        11 => "POSITION HOLD",
        12 => "PASSTHRU",
        13 => "BEEPER",
        15 => "LED LOW",
        17 => "CALIBRATE",
        19 => "OSD OFF",
        20 => "TELEMETRY",
        23..=25 => return format!("SERVO {}", id - 22),
        26 => "BLACKBOX",
        27 => "FAILSAFE",
        28 => "AIR MODE",
        29 => "3D OFF",
        30 => "FPV ANGLE MIX",
        31 => "BLACKBOX ERASE",
        32..=34 => return format!("CAMERA {}", id - 31),
        35 => "FLIP OVER AFTER CRASH",
        36 => "PREARM",
        37 => "GPS BEEP SATELLITES",
        39 => "VTX PIT MODE",
        40..=43 => return format!("USER {}", id - 39),
        44 => "PID AUDIO",
        45 => "PARALYZE",
        46 => "GPS RESCUE",
        47 => "ACRO TRAINER",
        48 => "VTX CONTROL OFF",
        49 => "LAUNCH CONTROL",
        50 => "MSP OVERRIDE",
        51 => "STICK COMMANDS OFF",
        52 => "BEEPER MUTE",
        53 => "READY",
        54 => "LAP TIMER RESET",
        55 => "CHIRP",
        56 => "AUTOPILOT",
        57 => "WAYPOINT CAPTURE",
        58 => "LAUNCH",
        _ => return format!("Mode {id}"),
    };
    name.into()
}

#[cfg(test)]
#[path = "look_tests.rs"]
mod tests;
