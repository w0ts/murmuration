//! The known networks from a computer: `network --add <name> [24|both]`, `--forget <name>` and `--list`. The band
//! counts for all of them; without one it stays as it is. It asks the
//! core, as Home does; Network may be on or off. The password comes from the input, never from the command line: that can
//! be seen by every program. Nothing here says a password.

use std::collections::BTreeMap;
use std::env;
use std::io::{self, BufRead, BufReader, IsTerminal, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use rustix::termios::{tcgetattr, tcsetattr, LocalModes, OptionalActions};

use crate::band::Band;
use crate::known::{name_key, password_key, BAND, SLOTS};
use crate::settings::{check, JOIN};

const RUN: &str = "/data/tinkerglass/run";
const ID: &str = "network";
const PATIENCE: Duration = Duration::from_secs(10);
/// More than a password can have, and its line end.
const INPUT_MAX: u64 = 256;
const USAGE: &str =
    "network --add <name> [24|both], with the password as input; --forget <name>; --list";

/// Whether these arguments, behind the plugin's id, are for [`main`].
pub fn is_for(args: &[String]) -> bool {
    let first = args.first().map(String::as_str);
    matches!(first, Some("--add" | "--forget" | "--list"))
}

pub fn main(args: &[String]) -> ExitCode {
    match run(args) {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("{why}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<String, String> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--add", name] => add(name, None),
        ["--add", name, band] => add(name, Some(Band::short(band).ok_or(USAGE)?)),
        ["--forget", name] => forget(name),
        ["--list"] => Ok(list(&Core::open()?.settings)),
        _ => Err(USAGE.into()),
    }
}

/// One with this name is changed.
fn add(name: &str, band: Option<Band>) -> Result<String, String> {
    check(name, "")?;
    let mut core = Core::open()?;
    let slot = slot_of(&core.settings, name)
        .or_else(|| slot_of(&core.settings, ""))
        .ok_or(format!("Limit of {SLOTS} networks reached"))?;
    let password = password().map_err(|e| format!("Password not readable: {e}"))?;
    check(name, &password)?;
    // the name last: with it the network counts
    core.set(&password_key(slot), &password)?;
    if let Some(band) = band {
        core.set(BAND, band.name())?;
    }
    core.set(&name_key(slot), name)?;
    let open = if password.is_empty() {
        ", open, without a password"
    } else {
        ""
    };
    let hint = if core.setting("mode") == JOIN {
        ""
    } else {
        "\nNetwork makes a hotspot now: set its mode to join in Home"
    };
    Ok(format!(
        "Network {slot} is known: {name}{open}{hint}{}",
        band.map_or(String::new(), |band| format!(
            "\nAll networks: {}",
            band.name()
        ))
    ))
}

fn forget(name: &str) -> Result<String, String> {
    let mut core = Core::open()?;
    let slot = slot_of(&core.settings, name)
        .filter(|_| !name.is_empty())
        .ok_or("Unknown network: SSID not found")?;
    // the password first: whatever happens between, it is gone
    core.set(&password_key(slot), "")?;
    core.set(&name_key(slot), "")?;
    Ok(format!("Network {slot} is forgotten: {name}"))
}

fn slot_of(settings: &BTreeMap<String, String>, name: &str) -> Option<usize> {
    (1..=SLOTS).find(|slot| settings.get(&name_key(*slot)).is_some_and(|n| n == name))
}

fn list(settings: &BTreeMap<String, String>) -> String {
    let get = |key: String| settings.get(&key).map_or("", String::as_str);
    let lines: Vec<String> = (1..=SLOTS)
        .filter(|slot| !get(name_key(*slot)).is_empty())
        .map(|slot| {
            let open = if get(password_key(slot)).is_empty() {
                ", open"
            } else {
                ""
            };
            format!("{slot}  {}{open}", get(name_key(slot)))
        })
        .collect();
    if lines.is_empty() {
        "No network is known".into()
    } else {
        format!("{}\nAll networks: {}", lines.join("\n"), get(BAND.into()))
    }
}

/// One line. Typed, it is not shown.
fn password() -> io::Result<String> {
    let input = io::stdin();
    let before = if input.is_terminal() {
        let before = tcgetattr(&input)?;
        let mut hidden = before.clone();
        hidden.local_modes.remove(LocalModes::ECHO);
        tcsetattr(&input, OptionalActions::Flush, &hidden)?;
        eprint!("Password: ");
        Some(before)
    } else {
        None
    };
    let mut line = String::new();
    let read = BufReader::new(input.lock().take(INPUT_MAX)).read_line(&mut line);
    if let Some(before) = before {
        eprintln!();
        tcsetattr(&input, OptionalActions::Now, &before)?;
    }
    read?;
    Ok(line.trim_end_matches(['\n', '\r']).into())
}

/// The core, as in `CHANNEL.md`.
struct Core {
    to: UnixStream,
    from: BufReader<UnixStream>,
    asked: u32,
    /// Of Network. A password is only "set" or empty.
    settings: BTreeMap<String, String>,
}

impl Core {
    fn open() -> Result<Self, String> {
        let run = env::var_os("TG_RUN_ROOT").map_or_else(|| RUN.into(), PathBuf::from);
        let failed = |e: io::Error| format!("Core not responding: {e}");
        let to = UnixStream::connect(run.join("core/core.sock")).map_err(failed)?;
        to.set_read_timeout(Some(PATIENCE)).map_err(failed)?;
        let from = BufReader::new(to.try_clone().map_err(failed)?);
        let mut core = Core {
            to,
            from,
            asked: 0,
            settings: BTreeMap::new(),
        };
        if core.line()? != "tg-core\t1" {
            return Err("This is another version of the core".into());
        }
        core.read_settings()?;
        Ok(core)
    }

    fn line(&mut self) -> Result<String, String> {
        let mut line = String::new();
        match self.from.read_line(&mut line) {
            Ok(1..) => Ok(line.trim_end_matches('\n').into()),
            Ok(0) => Err("Core disconnected".into()),
            Err(e) => Err(format!("Core not responding: {e}")),
        }
    }

    fn read_settings(&mut self) -> Result<(), String> {
        let (mut here, mut key) = (false, None);
        loop {
            let line = self.line()?;
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["service", id, ..] => (here, key) = (id == ID, None),
                ["setting", name, ..] if here => key = Some(name.to_string()),
                // later ones belong to rows
                ["value", value] => {
                    if let Some(key) = key.take() {
                        self.settings.insert(key, value.into());
                    }
                }
                ["row", ..] => key = None,
                ["end"] => break,
                _ => {}
            }
        }
        if self.settings.contains_key(&name_key(SLOTS)) {
            return Ok(());
        }
        Err("This core has no Network that knows several networks".into())
    }

    fn setting(&self, key: &str) -> &str {
        self.settings.get(key).map_or("", String::as_str)
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.asked += 1;
        let number = self.asked.to_string();
        // in one piece; an error of it does not say what was written
        self.to
            .write_all(format!("{number}\tset\t{ID}\t{key}\t{value}\n").as_bytes())
            .map_err(|e| format!("Core not responding: {e}"))?;
        loop {
            let line = self.line()?;
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["ok", n] if n == number => return Ok(()),
                ["no", n, why] if n == number => return Err(why.into()),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::band::SHORT;

    #[test]
    fn a_list_without_passwords() {
        let set = |all: &[(&str, &str)]| {
            let owned = |(k, v): &(&str, &str)| (k.to_string(), v.to_string());
            all.iter().map(owned).collect::<BTreeMap<_, _>>()
        };
        let all = set(&[
            ("ssid", ""),
            ("ssid_2", "Barn"),
            ("psk_2", "set"),
            ("band", "2.4 + 5 GHz"),
            ("ssid_3", "Attic"),
        ]);
        assert_eq!(
            list(&all),
            "2  Barn\n3  Attic, open\nAll networks: 2.4 + 5 GHz"
        );
        assert_eq!(
            (slot_of(&all, "Attic"), slot_of(&all, "")),
            (Some(3), Some(1))
        );
        assert_eq!(list(&set(&[])), "No network is known");
    }

    #[test]
    fn what_is_not_understood() {
        let args = |all: &[&str]| all.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        assert!(is_for(&args(&["--add", "Barn"])) && !is_for(&args(&["--info"])));
        // a third word could be a password: it is not repeated
        let why = run(&args(&["--add", "Barn", "made-up-1"])).unwrap_err();
        assert!(why == USAGE && !why.contains("made-up"));
        assert!(USAGE.contains(&SHORT.join("|")));
        assert!(run(&args(&["--add", "Ba\"rn"])).is_err());
    }
}
