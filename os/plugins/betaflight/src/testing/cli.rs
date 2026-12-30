//! The made-up flight controller's command line, as Betaflight 4.5's own `src/main/cli/cli.c` behaves on the line.

use std::collections::BTreeMap;

/// What it has without any change, as `dump all` prints it.
const DEFAULTS: [&str; 8] = [
    "aux 0 0 0 900 900 0 0",
    "aux 1 0 0 900 900 0 0",
    "set small_angle = 25",
    "set failsafe_delay = 15",
    "set craft_name = -",
    "set motor_kv = 1960",
    "feature GPS",
    "feature -TELEMETRY",
];
/// As `MSP_UID` says it too, in another order of the bytes.
pub const CHIP: &str = "03020100070605040b0a0908";
const PROMPT: &str = "\r\n# ";

pub type Memory = BTreeMap<String, String>;

/// Up to its value.
fn name(line: &str) -> String {
    match line.split_once(" = ") {
        Some((name, _)) => name.into(),
        None => line
            .replacen("feature -", "feature ", 1)
            .split(' ')
            .take(2)
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn memory(lines: &[&str]) -> Memory {
    lines.iter().map(|l| (name(l), l.to_string())).collect()
}

#[derive(Default)]
pub struct Cli {
    /// What was typed. None: it is not open.
    typed: Option<Vec<u8>>,
    pub now: Memory,
    pub saved: Memory,
    /// Every command, in order.
    pub done: Vec<String>,
    /// It says no to a command that begins like this.
    pub refuses: Option<&'static str>,
    /// It says yes to one that begins like this, and does nothing.
    pub ignores: Option<&'static str>,
    /// Its build has no telemetry, and says so only from 2025.12 on.
    pub no_telemetry: bool,
    pub is_2025: bool,
}

#[derive(PartialEq)]
pub enum Then {
    Stays,
    /// It restarts. With what it has now, or with what it had.
    Restarts {
        saves: bool,
    },
}

impl Cli {
    /// As a build without GPS starts, whatever it had.
    fn starts(&mut self) {
        self.saved
            .insert("feature GPS".into(), "feature -GPS".into());
        if self.no_telemetry {
            self.saved.remove("feature TELEMETRY");
        }
        self.now = self.saved.clone();
    }

    /// Another setting than the default, saved.
    pub fn has(&mut self, line: &str) {
        self.now.insert(name(line), line.into());
        self.saved = self.now.clone();
        self.starts();
    }

    pub fn is_open(&self) -> bool {
        self.typed.is_some()
    }

    pub fn power_off(&mut self) {
        self.typed = None;
        self.starts();
    }

    pub fn enter(&mut self) -> String {
        self.typed = Some(vec![]);
        format!("\r\nEntering CLI Mode, type 'exit' to reboot, or 'help'\r\n{PROMPT}")
    }

    /// One letter: what it prints, and what comes of it.
    pub fn take(&mut self, letter: u8) -> (String, Then) {
        let Some(typed) = &mut self.typed else {
            return (String::new(), Then::Stays);
        };
        match letter {
            127 => {
                let had = typed.pop().is_some();
                (if had { "\x08 \x08" } else { "" }.into(), Then::Stays)
            }
            // it would complete the word; what no keyboard has is dropped
            b'?' | 128.. => (String::new(), Then::Stays),
            b'\n' if typed.is_empty() => (String::new(), Then::Stays),
            b'\n' => {
                let line = String::from_utf8(std::mem::take(typed)).unwrap();
                let command = line
                    .split('#')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                let (said, then) = self.command(&command);
                let end = if then == Then::Stays { PROMPT } else { "" };
                (format!("\r\n{said}{end}"), then)
            }
            _ => {
                typed.push(letter);
                (char::from(letter).into(), Then::Stays)
            }
        }
    }

    fn command(&mut self, command: &str) -> (String, Then) {
        if command.is_empty() {
            return (String::new(), Then::Stays);
        }
        self.done.push(command.into());
        let starts = |with: Option<&str>| with.is_some_and(|w| command.starts_with(w));
        let wrong = (
            format!("###ERROR IN {command}: INVALID###\r\n"),
            Then::Stays,
        );
        if starts(self.refuses) {
            return wrong;
        }
        let said = match command {
            "exit" => {
                self.power_off();
                let said = "\r\n# leaving CLI mode, unsaved changes lost\r\n\r\nRebooting";
                return (said.into(), Then::Restarts { saves: false });
            }
            "save" => {
                self.saved = self.now.clone();
                self.power_off();
                return (
                    "\r\n# saving\r\n\r\nRebooting".into(),
                    Then::Restarts { saves: true },
                );
            }
            "diff all" => self.list(true),
            "dump all" => self.list(false),
            "defaults nosave" => {
                self.now.clear();
                "\r\n# resetting to defaults\r\n".into()
            }
            // without GPS in this build: only its start switches it off
            "feature -GPS" => "unavailable\r\n".into(),
            "feature TELEMETRY" if self.no_telemetry && self.is_2025 => {
                "Unavailable TELEMETRY\r\n".into()
            }
            "feature TELEMETRY" if self.no_telemetry => "unavailable\r\n".into(),
            "feature" if self.is_2025 => {
                "Enabled: \r\nAvailable:  OSD\r\nUnavailable:  GPS TELEMETRY\r\n".into()
            }
            "feature" => "Enabled: \r\n".into(),
            "mcu_id" => format!("mcu_id {CHIP}\r\n"),
            "batch start" | "profile 0" | "rateprofile 0" => String::new(),
            _ if !memory(&DEFAULTS).contains_key(&name(command)) => return wrong,
            _ if starts(self.ignores) => command.into(),
            _ => {
                self.now.insert(name(command), command.into());
                command.into()
            }
        };
        (said, Then::Stays)
    }

    fn list(&self, is_diff: bool) -> String {
        let defaults = memory(&DEFAULTS);
        let mut all = self.now.clone();
        all.retain(|name, line| defaults.get(name) != Some(line));
        let head = if is_diff { "defaults nosave\r\n" } else { "" };
        if !is_diff {
            all = defaults.into_iter().chain(all).collect();
        }
        let all: String = all.values().map(|l| format!("{l}\r\n")).collect();
        format!(
            "\r\n# version\r\n# Betaflight / STM32F405 (S405) 4.5.1\r\n\r\n# start the command batch\r\nbatch start\r\n\r\n{head}\r\n\
             board_name F405\r\nmanufacturer_id MADE\r\nmcu_id 000102\r\nsignature \r\n\r\n# master\r\n{all}\r\nprofile 0\r\n\r\nrateprofile 0\r\n\r\n\
             # save configuration\r\nsave"
        )
    }
}
