//! Whether the card may be read for others now. One rule for Web page and Recordings share, with the same words.

use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use tg_air::{Air, Question};

use crate::{busy, path};

/// Where it looks.
#[derive(Clone)]
pub struct Sources {
    /// The recordings.
    pub folder: PathBuf,
    /// Where the system lists its processes.
    pub processes: PathBuf,
    /// `/` on the goggles. `None`: there is no aircraft, on another computer.
    pub root: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum May {
    Yes,
    /// A receiver runs.
    Slowly,
    NoCard,
    /// Why, for the user.
    Not(String),
}

impl May {
    pub fn look(at: &Sources) -> May {
        match May::card(at) {
            May::Yes => May::around(at),
            card => card,
        }
    }

    /// Whether there is one, and no recording is written.
    pub fn card(at: &Sources) -> May {
        let Some(folder) = path::open_folder(&at.folder) else {
            return May::NoCard;
        };
        let written = fs::File::from(folder)
            .metadata()
            .map_or(true, |m| busy::is_written(&at.processes, m.dev()));
        if written {
            return May::Not("Paused while recording".into());
        }
        May::Yes
    }

    /// All but the card.
    pub fn around(at: &Sources) -> May {
        match at.root.as_ref().map_or(Air::Clear, |root| Air::look(root)) {
            Air::Clear => May::Yes,
            Air::Ask(Question::Receiver(_)) => May::Slowly,
            Air::Ask(Question::Unknown) => May::Not("Starting".into()),
            Air::Ask(Question::Connected(_)) => May::Not("DJI drone connected".into()),
            Air::Ask(Question::Lost(_)) => May::Not("DJI drone lost while armed".into()),
            Air::Armed => May::Not("Drone armed".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;

    /// Web page and network folder ask here.
    #[test]
    fn every_receiver_makes_it_slow_and_an_armed_drone_stops_it() {
        let goggles = Folder::new("may");
        let at = Sources {
            folder: goggles.path("card"),
            processes: goggles.path("proc"),
            root: Some(goggles.path("")),
        };
        goggles.write("proc/sys/kernel/random/boot_id", b"this-start\n");
        goggles.write("proc/5/stat", b"");
        goggles.write("proc/uptime", b"100.00 1.00\n");
        goggles.write("vendor/tinkerglass/current/mods/home/mod.json", b"");
        let dji = b"boot=this-start\npid=5\nlinked=0\narmed=0\nlost=0\nat=100000\n";
        goggles.write("data/tinkerglass/run/radio/dji", dji);
        assert_eq!(May::around(&at), May::Yes);
        for receiver in [
            "data/analog",
            "run/twotoz_analog",
            "run/fpvos",
            "run/open_ofdm",
            "run/a_fifth_one",
        ] {
            let folder = format!("data/tinkerglass/{receiver}");
            goggles.write(&format!("{folder}/radio"), b"this-start\n");
            assert_eq!(May::around(&at), May::Slowly, "{receiver}");
            goggles.write(&format!("{folder}/flying"), b"");
            assert_eq!(May::around(&at), May::Not("Drone armed".into()));
            fs::remove_dir_all(goggles.path(&folder)).unwrap();
            assert_eq!(May::around(&at), May::Yes);
        }
    }
}
