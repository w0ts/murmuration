//! `run/radio/want`

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::FileExt;
use std::path::Path;

use home_radio::{Channel, Disk, Request, Rx, Target, Want};

use crate::look::Place;
use crate::text::{field, number, read, signed};

const NONE: &str = "none";
const MOST: usize = 512;

fn parse(text: &str, places: &[Place]) -> Option<Want> {
    let source = field(text, "source", 24).filter(|s| !s.is_empty())?;
    let seq = Some(number(field(text, "seq", 16)?)).filter(|&seq| seq != 0)?;
    let up = !field(text, "up", 16)?.starts_with('0');
    let name = field(text, "channel", 16)?;
    // the last line: a file cut short has none, or not its end
    let ends = text.split_inclusive('\n').find(|line| line.starts_with("mhz=")).is_some_and(|line| line.ends_with('\n'));
    let mhz = signed(field(text, "mhz", 16).filter(|_| ends)?);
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
        None if is_half(&text, boot) => Disk::Half { seq: field(&text, "seq", 16).map_or(0, number) },
        None => Disk::Damaged,
    }
}

/// As `in_place` leaves it when it breaks off
fn is_half(text: &str, boot: &str) -> bool {
    text.strip_prefix("\noot=").and_then(|rest| rest.strip_prefix(boot)).is_some_and(|rest| rest.starts_with('\n'))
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
    let whole = text(request.want(), request.next().filter(|_| straight_on), boot, places)?;
    put(path, &whole, request.want().to.is_none())
}

fn put(path: &Path, whole: &str, is_none: bool) -> io::Result<()> {
    let new = path.with_extension("tmp");
    let done = fs::File::create(&new).and_then(|mut f| f.write_all(whole.as_bytes())).and_then(|()| fs::rename(&new, path));
    if done.is_err() {
        // what is left of it is written over the next time
        let _ = fs::remove_file(&new);
    }
    done.or_else(|why| if is_none { in_place(path, whole) } else { Err(why) })
}

/// "None" has to come through on a full storage, too: over the request before it, which needs no room. What is left of the old one is written
/// over with line ends. The first byte goes first and comes last: without it no reader finds the "boot" of now, so that whatever is cut short
/// is no whole request, and never the old one
fn in_place(path: &Path, none: &str) -> io::Result<()> {
    let file = fs::OpenOptions::new().write(true).open(path)?;
    let old = usize::try_from(file.metadata()?.len()).unwrap_or(MOST).min(MOST - 1);
    let whole = format!("{none}{}", "\n".repeat(old.saturating_sub(none.len())));
    file.write_all_at(b"\n", 0)?;
    #[cfg(test)]
    tests::breaks_off(1)?;
    file.write_all_at(&whole.as_bytes()[1..], 1)?;
    #[cfg(test)]
    tests::breaks_off(2)?;
    file.set_len(whole.len() as u64)?;
    file.write_all_at(&whole.as_bytes()[..1], 0)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    use super::*;

    thread_local! {
        /// The step after which `in_place` ends, as with a disk that fails
        pub static BREAKS: Cell<u8> = const { Cell::new(0) };
    }

    pub fn breaks_off(step: u8) -> io::Result<()> {
        BREAKS.with(|at| if at.get() == step { Err(ErrorKind::StorageFull.into()) } else { Ok(()) })
    }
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

    /// Nothing new can be made there: "none" comes through all the same, over a longer request and a shorter one, and a start does not
    #[test]
    fn on_a_full_storage() {
        let dir = std::env::temp_dir().join(format!("home-disk-full-{}", std::process::id()));
        let path = dir.join("want");
        fs::create_dir_all(dir.join("want.tmp")).unwrap();
        for old in [WHOLE, "boot=b\nseq=7\nsource=analog\nup=1\nchannel=a longer name\nmhz=5839\n", "x"] {
            fs::write(&path, old).unwrap();
            let none = Want { seq: 8, to: None, up: false };
            let done = put(&path, &text(&none, None, "b", &PLACES).unwrap(), true);
            assert!(done.is_ok() && load(&path, "b", &PLACES) == Disk::Whole(none), "{old}");
            let left = fs::read_to_string(&path).unwrap();
            assert!(!left.contains("analog") && !left.contains("58") && left.len() >= old.len(), "{left}");
        }
        // cut short after any byte, by the system or with Home: never the old one, and nothing new by halves
        let none = "boot=b\nseq=8\nsource=none\nup=0\nchannel=\nmhz=0\n";
        let new = format!("\n{}{}", &none[1..], "\n".repeat(WHOLE.len() - none.len()));
        for n in 1..=new.len() {
            assert!(matches!(loaded(&format!("{}{}", &new[..n], &WHOLE[n..])), Disk::Half { .. }), "{n}");
        }
        fs::write(&path, WHOLE).unwrap();
        assert!(put(&path, "a start", false).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), WHOLE);
        fs::remove_dir_all(dir).unwrap();
    }

    /// The same table as for radio_want.h and fpvOS
    #[test]
    fn reads_as_the_others_do() {
        let (mut cases, mut wrong) = (0, Vec::new());
        for line in include_str!("../../../mods/home/test/want.txt").lines().filter(|l| !l.starts_with('#')) {
            let (is, text) = (line.get(..5).unwrap_or(line).trim(), line.get(6..).unwrap_or_default().replace("\\n", "\n"));
            let path = std::env::temp_dir().join(format!("home-disk-table-{}", std::process::id()));
            fs::write(&path, text).unwrap();
            let reads = match load(&path, "b1", &PLACES) {
                Disk::Nothing | Disk::Damaged | Disk::Half { .. } => "not",
                Disk::Whole(Want { to: Some(to), .. }) if PLACES[to.rx.0].source == "fpvos" => ["ours", "look"][usize::from(to.channel.is_probe())],
                Disk::Whole(_) => "other",
            };
            fs::remove_file(path).unwrap();
            cases += 1;
            if reads != is {
                wrong.push(format!("{reads}, not {line}"));
            }
        }
        assert!(cases >= 39 && wrong.is_empty(), "{cases} cases, {wrong:#?}");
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
