//! `run/radio/want`

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::Path;

use home_radio::{Channel, Disk, Request, Rx, Target, Want};

use crate::look::Place;
use crate::text::{field, number, read, signed};

const NONE: &str = "none";
const MOST: usize = 512;

fn parse(text: &str, places: &[Place]) -> Option<Want> {
    let source = field(text, "source", 24).filter(|s| !s.is_empty())?;
    let seq = number(field(text, "seq", 16)?);
    let up = !field(text, "up", 16)?.starts_with('0');
    let name = field(text, "channel", 16)?;
    let mhz = signed(field(text, "mhz", 16)?); // the last line: a file cut short has none
    let channel = Channel::new(name, mhz)?;
    // a receiver that this Home does not know: not one of those that it may ask for
    let to = places.iter().position(|p| p.source == source).map(|i| Target { rx: Rx(i), channel });
    Some(Want { seq, up: up && to.is_some(), to })
}

pub fn load(path: &Path, boot: &str, places: &[Place]) -> Disk {
    let text = match read(path, MOST) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => return Disk::Nothing,
        Err(_) => return Disk::Damaged,
    };
    match field(&text, "boot", 64) {
        Some(b) if b != boot => Disk::Nothing,
        Some(_) => parse(&text, places).map_or(Disk::Damaged, Disk::Whole),
        None => Disk::Damaged,
    }
}

/// `next`: "none", and who comes then. Receivers that do not know the line pass over it
fn text(want: &Want, next: Option<Rx>, boot: &str, places: &[Place]) -> io::Result<String> {
    let next = next.and_then(|rx| places.get(rx.0)).filter(|p| p.quick).map_or(String::new(), |p| format!("next={}\n", p.source));
    let (source, channel, mhz) = match &want.to {
        Some(t) => (places.get(t.rx.0).ok_or(ErrorKind::InvalidInput)?.source, t.channel.name(), t.channel.mhz()),
        None => (NONE, "", 0),
    };
    Ok(format!("boot={boot}\nseq={}\nsource={source}\nup={}\nchannel={channel}\n{next}mhz={mhz}\n", want.seq, i32::from(want.up)))
}

/// The one place that writes it. Whole or not at all: after an error the request before it stands
pub fn store(path: &Path, boot: &str, places: &[Place], request: &Request, straight_on: bool) -> io::Result<()> {
    let new = path.with_extension("tmp");
    let whole = text(request.want(), request.next().filter(|_| straight_on), boot, places)?;
    let done = fs::File::create(&new).and_then(|mut f| f.write_all(whole.as_bytes())).and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        // what is left of it is written over the next time
        let _ = fs::remove_file(&new);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::PLACES;

    const WHOLE: &str = "boot=b\nseq=7\nsource=fpvos\nup=1\nchannel=CH 15\nmhz=5839\n";

    fn loaded(text: &str) -> Disk {
        // each its own: the tests run side by side
        let path = std::env::temp_dir().join(format!("home-disk-{}-{:p}", std::process::id(), text));
        fs::write(&path, text).unwrap();
        let disk = load(&path, "b", &PLACES);
        fs::remove_file(&path).unwrap();
        disk
    }

    #[test]
    fn there_and_back() {
        let Disk::Whole(want) = loaded(WHOLE) else { panic!() };
        assert_eq!((want.seq, want.up, want.to.as_ref().unwrap().rx), (7, true, Rx(2)));
        assert_eq!(text(&want, None, "b", &PLACES).unwrap(), WHOLE);
        let none = Want { seq: 8, to: None, up: false };
        assert_eq!(text(&none, None, "b", &PLACES).unwrap(), "boot=b\nseq=8\nsource=none\nup=0\nchannel=\nmhz=0\n");
        // who comes next: only one that can go straight on
        let next = text(&none, Some(Rx(3)), "b", &PLACES).unwrap();
        assert_eq!(next, "boot=b\nseq=8\nsource=none\nup=0\nchannel=\nnext=open_ofdm\nmhz=0\n");
        assert!(!text(&none, Some(Rx(1)), "b", &PLACES).unwrap().contains("next"));
        assert_eq!(loaded(&next), Disk::Whole(none));
    }

    #[test]
    fn not_a_request() {
        assert_eq!(load(Path::new("/nowhere/want"), "b", &PLACES), Disk::Nothing);
        assert_eq!(loaded(&WHOLE.replace("boot=b", "boot=a")), Disk::Nothing);
        for cut in ["", "bo", "boot=b", "boot=b\nseq=7\nsource=fpvos\nup=1\nchannel=CH 15\n"] {
            assert_eq!(loaded(cut), Disk::Damaged, "{cut}");
        }
        assert_eq!(loaded(&WHOLE.replace("CH 15", "a channel of sixteen")), Disk::Damaged);
        assert_eq!(loaded(&WHOLE.replace("fpvos", "tomorrow")), Disk::Whole(Want { seq: 7, to: None, up: false }));
    }
}
