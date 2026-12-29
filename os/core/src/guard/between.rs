//! The radio at rest between two of our receivers (`radio_between.h`): the one that left wrote "between" behind the boot id, DJI's
//! service is stopped, and nobody answers for the radio when the next one does not come.

use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read};
use std::os::unix::fs::{FileExt, MetadataExt};

use super::decide::{Note, Noted, Seen, Word};
use super::look::{field, held, note, read, Known, Places, RECEIVERS};

const BETWEEN: &str = "between";
/// The guard's own word. As long as the other one: it is written over it, which needs no room in a full storage. All others take it
/// for a receiver that has the radio, and wait.
const RETURNS: &str = "returns";

/// What the note says behind the boot id. `None`: it is no note of this start.
pub fn word(text: &str, boot: &str) -> Option<Word> {
    let mut lines = text.trim_end().lines();
    if lines.next() != Some(boot) {
        return None;
    }
    match lines.next() {
        None => Some(Word::Ours),
        Some(BETWEEN) => Some(Word::Between),
        Some(RETURNS) => Some(Word::Returns),
        // written by a version that we do not know: a receiver's
        Some(_) => Some(Word::Ours),
    }
}

/// Home names a receiver that takes the radio from its rest, and that one has not said why it cannot.
pub fn is_named(places: &Places, boot: &str) -> bool {
    let said = read(&places.data.join("run/radio/want")).unwrap_or_default();
    if field(&said, "boot") != Some(boot) {
        return false;
    }
    let why = read(&places.data.join("run/radio/why")).unwrap_or_default();
    let refused = field(&why, "seq").is_some() && field(&why, "seq") == field(&said, "seq");
    let name = field(&said, "next").or(field(&said, "source"));
    !refused && RECEIVERS.iter().any(|r| Some(r.source) == name)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Claim {
    /// The way back may start. This is the note now.
    Ours(Note),
    /// The next receiver answers for the radio from here on. The note is gone.
    Theirs,
    /// Somebody is about to do something. Looked at again in the next round.
    Later,
}

/// Before the way back starts: whoever comes from now on sees that the radio is taken. Who came before has left its note or its lock.
pub fn claim(places: &Places, r: &Known, boot: &str) -> io::Result<Claim> {
    let path = places.of(r, "radio");
    let mut file = match OpenOptions::new().read(true).write(true).open(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Claim::Later),
        file => file?,
    };
    let mut text = String::new();
    (&mut file).take(80).read_to_string(&mut text)?;
    if word(&text, boot) != Some(Word::Between) {
        return Ok(Claim::Later);
    }
    say(&file, boot, RETURNS)?;
    let inode = file.metadata()?.ino();
    let now = match note(&path, boot) {
        (Noted::Yes(now), Word::Returns) if now.inode == inode => now,
        // the next receiver has removed it meanwhile
        _ => return Ok(Claim::Later),
    };
    let others = || RECEIVERS.iter().filter(|o| o.source != r.source);
    let notes: Vec<Noted> = others()
        .map(|o| note(&places.of(o, "radio"), boot).0)
        .collect();
    if notes.iter().any(|n| matches!(n, Noted::Yes(_))) {
        return match fs::remove_file(path) {
            // the next receiver was quicker: it is gone all the same
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(Claim::Theirs),
        };
    }
    let locks = others().flat_map(|o| [Some(o.lock), o.back_lock].map(|l| l.map(|l| (o, l))));
    let free = |(o, l): (&Known, &str)| held(&places.lock_of(o, l)) == Seen::No;
    if notes.contains(&Noted::CannotTell) || !locks.flatten().all(free) {
        // one with only its lock may end without ever touching the radio
        say(&file, boot, BETWEEN)?;
        return Ok(Claim::Later);
    }
    Ok(Claim::Ours(now))
}

fn say(file: &File, boot: &str, word: &str) -> io::Result<()> {
    file.write_all_at(word.as_bytes(), boot.len() as u64 + 1)
}
