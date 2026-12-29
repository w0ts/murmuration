//! Shows this Mac's screen in the goggles: over the cable when it is in, else over the Wi-Fi.
//!
//! The goggles decide: with an aircraft or a receiver in use they refuse, and Back on the goggles ends it.

mod cable;
mod capture;
mod tell;
mod wifi;
mod wire;

use std::env;
use std::error::Error;
use std::fs::{self, File};
use std::net::SocketAddrV4;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use capture::Wish;
use plugin_airplay::tv::sender::To;
use tell::Tell;
use wifi::Several;

const HELP: &str = "tg-mirror [name of the goggles]

Screen mirroring from Mac to goggles. Stop: Ctrl-C, or Back on the goggles.
First Wi-Fi connection: pairing code from the goggles required.

  --cable         USB cable only
  --wifi          Wi-Fi only
  --name <name>   goggles name, leading - allowed
  --new           pair other goggles over Wi-Fi
  --forget        forget all paired goggles and exit
  --to <address>  goggles address, such as 192.168.1.7:7000
  --screen <id>   macOS display ID
  --test          test image
  --numbers       latency and frame statistics
  --app           machine-readable output for the app";
const KEPT: &str = "Library/Application Support/tinkerglass/mirror";

type Done = Result<(), Box<dyn Error>>;

#[derive(Default)]
struct Options {
    name: Option<String>,
    to: Option<SocketAddrV4>,
    screen: Option<u32>,
    wifi: bool,
    cable: bool,
    new: bool,
    forget: bool,
    test: bool,
    numbers: bool,
    app: bool,
}

impl Options {
    fn read(mut words: impl Iterator<Item = String>) -> Result<Self, Box<dyn Error>> {
        let mut all = Options::default();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--wifi" => all.wifi = true,
                "--cable" => all.cable = true,
                "--new" => all.new = true,
                "--forget" => all.forget = true,
                "--test" => all.test = true,
                "--numbers" => all.numbers = true,
                "--app" => all.app = true,
                "--name" => all.name = Some(words.next().ok_or(HELP)?),
                "--to" => all.to = Some(words.next().ok_or(HELP)?.parse()?),
                "--screen" => all.screen = Some(words.next().ok_or(HELP)?.parse()?),
                other if other.starts_with('-') => return Err(HELP.into()),
                _ => all.name = Some(word),
            }
        }
        match all.cable && all.is_by_air() {
            true => Err(HELP.into()),
            false => Ok(all),
        }
    }

    fn is_by_air(&self) -> bool {
        self.wifi || self.new || self.to.is_some()
    }

    fn whom(&self) -> To {
        match self.new {
            true => To::OneMore,
            false => To::TheKnown,
        }
    }
}

/// Held as long as this runs: the command, the app and Brol's module are the same program.
fn only_one(kept: &Path) -> Result<File, Box<dyn Error>> {
    let file = File::create(kept.join("in-use"))?;
    file.try_lock().map_err(|e| match e {
        fs::TryLockError::WouldBlock => "Screen mirroring already active".to_string(),
        fs::TryLockError::Error(e) => e.to_string(),
    })?;
    Ok(file)
}

fn run(options: &Options, tell: &Tell) -> Done {
    let kept: PathBuf = Path::new(&env::var("HOME")?).join(KEPT);
    fs::create_dir_all(&kept)?;
    let _only = only_one(&kept)?;
    if options.forget {
        return wifi::forget(&kept);
    }
    let cable = match options.is_by_air() {
        true => None,
        false => cable::Goggles::find(),
    };
    if let Some(cable) = cable {
        return cable.show(&Wish::cable(options.test, options.screen), tell);
    }
    if options.cable {
        return Err("No goggles on USB".into());
    }
    let wish = Wish::wifi(options.test, options.screen);
    let name = options.name.as_deref();
    wifi::show(name, options.to, options.whom(), wish, &kept, tell)
}

fn main() -> ExitCode {
    let options = match Options::read(env::args().skip(1)) {
        Ok(options) => options,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::FAILURE;
        }
    };
    let tell = Tell::new(options.app, options.numbers);
    match run(&options, &tell) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            match why.downcast_ref::<Several>() {
                Some(several) => tell.several(&several.0),
                None => tell.failed(&why.to_string()),
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(all: &str) -> Result<Options, Box<dyn Error>> {
        Options::read(all.split_whitespace().map(String::from))
    }

    #[test]
    fn a_name_and_options_in_any_order() {
        let all = read("--test Attic --to 192.168.1.7:7000 --screen 3").unwrap();
        assert!(all.test && !all.wifi && all.name.as_deref() == Some("Attic"));
        assert_eq!((all.to.unwrap().port(), all.screen), (7000, Some(3)));
        assert_eq!(read("--name --new").unwrap().name.as_deref(), Some("--new"));
        assert!(read("--what").is_err() && read("--to").is_err() && read("--to there").is_err());
    }

    #[test]
    fn cable_means_no_wifi_and_only_new_takes_other_goggles() {
        assert!(read("--cable").unwrap().cable);
        for both in [
            "--cable --wifi",
            "--cable --new",
            "--cable --to 192.168.1.7:7000",
        ] {
            assert!(read(both).is_err());
        }
        assert!(
            read("").unwrap().whom() == To::TheKnown
                && read("--new").unwrap().whom() == To::OneMore
        );
    }

    #[test]
    fn only_one_at_a_time() {
        let folder = env::temp_dir().join(format!("tg-mirror-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let first = only_one(&folder).unwrap();
        assert!(only_one(&folder)
            .unwrap_err()
            .to_string()
            .contains("already"));
        drop(first);
        assert!(only_one(&folder).is_ok());
        fs::remove_dir_all(&folder).unwrap();
    }
}
