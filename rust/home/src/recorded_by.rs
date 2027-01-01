//! Which aircraft or receiver a recording is of. The goggles' recorder writes the same DJI_nnnn.MOV whatever has the radio, and
//! nothing in it says what that was, so Home notes who had it when a file appeared. In Home's own folder. A recording that nobody
//! can tell about stays without: no name is better than a wrong one. After these notes a recording gets its name (naming.rs).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::channels::Source;
use crate::clearing::is_counted;
use crate::clips::{Clip, BESIDE};
use crate::days::CLOCK_IS_SET;
use crate::movie::{Movie, State};
use crate::notes;

/// So many are kept, of all cards: 180 KB at most. The oldest go first
const MOST: usize = 1000;
const ROOM: u64 = 256 * 1024;
/// Turns are kept until their recordings are noted: that is done whenever the card is looked at
const TURNS: usize = 8;
/// So near to a change nobody knows: a turn is noted up to 2 s late, and lengths and times are not exact
const BORDER_S: i64 = 5;
/// An aircraft says its name so soon, or it is another one
const NAMED_S: i64 = 30;
/// Nobody has the radio for so long: the turn has ended when somebody last had it. Whatever records later is not known
const GONE_S: i64 = 10;
/// The recorder's files are up to so many percent too long until their times are put right
const SLOW: i64 = 12;
/// A file is closed so long after its last picture, at most
const CLOSES_S: i64 = 30;
/// So often Home says that it is there while something can record. Goggles that are switched off do not say when
pub const HERE_MS: i64 = 60_000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Who {
    /// The program that has the radio; "none": DJI's own link
    pub engine: String,
    /// On DJI's own link: the model, "Avata 2"
    pub channel: String,
    /// The aircraft's, as the user calls it
    pub name: String,
}

impl Who {
    pub fn is_dji(&self) -> bool {
        Source::from_id(&self.engine) == Some(Source::Dji)
    }

    /// "Analog"
    pub fn receiver(&self) -> &str {
        match Source::from_id(&self.engine) {
            Some(source) => source.about().name,
            None => "",
        }
    }

    /// The same one, whose name was not known yet
    fn becomes(&self, other: &Who) -> bool {
        let same_model = self.channel.is_empty() || self.channel == other.channel;
        self.name.is_empty() && self.is_dji() && other.is_dji() && same_model
    }

    /// "Avata 2", "Analog", "Whoop, Analog"
    pub fn said(&self) -> String {
        match (&*self.name, self.receiver()) {
            ("", _) if self.is_dji() && !self.channel.is_empty() => self.channel.clone(),
            ("", receiver) => receiver.into(),
            (name, _) if self.is_dji() => name.into(),
            (name, receiver) => format!("{name}, {receiver}"),
        }
    }

    fn line(&self) -> String {
        format!("{}|{}|{}", self.engine, self.channel, self.name)
    }

    /// The name last: it may have anything in it
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(3, '|').map(String::from);
        let who = Self { engine: parts.next()?, channel: parts.next()?, name: parts.next()? };
        (!who.receiver().is_empty()).then_some(who)
    }
}

/// Since when it has the radio
#[derive(Clone, Debug, PartialEq, Eq)]
struct Turn {
    /// The newest recording before it, as its name and time, or none. By name: the goggles' clock can go back
    after: Option<(PathBuf, i64)>,
    /// Seconds of the clock
    since: i64,
    /// It ended then, or Home did, or that is when Home was last there: nobody knows what was recorded later
    until: Option<i64>,
    /// Home was away when it ended: up to `HERE_MS` later
    is_guess: bool,
    who: Who,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Note {
    name: PathBuf,
    /// What the recorder called it, when it has another name now
    was: PathBuf,
    /// It is to get a name
    waits: bool,
    /// When it was made, as it says itself: another card has the same names. The same for all while the clock is not set, so its size too
    made: u32,
    bytes: i64,
    who: Who,
}

/// The recordings that were made with a receiver of ours, by name, `Movie::made` and size: for a thread of its own
#[derive(Clone, Debug, Default)]
pub struct Received(HashSet<(PathBuf, u32, i64)>);

impl Received {
    /// DJI's own, and one that nobody can tell about, are not in it
    pub fn has(&self, clip: &Clip, made: u32) -> bool {
        self.0.contains(&(clip.name.clone(), made, clip.bytes))
    }
}

/// Its file's own time is when Home was last there
#[derive(Debug, Default)]
pub struct RecordedBy {
    file: PathBuf,
    turns: Vec<Turn>,
    /// The newest last
    notes: Vec<Note>,
    /// When the last turn's owner was last there
    seen: Option<i64>,
    /// Those that began earlier keep their names: they were there before Home gave any
    names_since: Option<i64>,
    /// Those that nobody can tell about have had their places before
    has_places: bool,
}

/// The recorder's own: "100MEDIA/DJI_0001.MOV". Those next to its folder are HDZero's
fn is_recorders(name: &Path) -> bool {
    let file = name.file_name().and_then(|f| f.to_str());
    name.parent() != Some(Path::new(BESIDE)) && file.is_some_and(|f| f.starts_with("DJI_"))
}

fn newest(list: &[Clip]) -> Option<&Clip> {
    list.iter().filter(|c| is_recorders(&c.name)).max_by(|a, b| a.name.cmp(&b.name))
}

fn is_set(clock: i64) -> bool {
    clock >= CLOCK_IS_SET
}

impl Turn {
    /// The recording before it, when that is still there: only then names say what came first. A card that was formatted, or whose
    /// newest one was deleted or has a name of Home's now, may get the same names again
    fn mark(&self, list: &[Clip]) -> Option<PathBuf> {
        let (name, when) = self.after.as_ref()?;
        list.iter().any(|c| c.when == *when && c.name == *name).then(|| name.clone())
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.splitn(5, '|');
        let (name, when, since, until) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let after = if name.is_empty() { None } else { Some((name.into(), when.parse().ok()?)) };
        let until = if until.is_empty() { None } else { Some(until.parse().ok()?) };
        Some(Self { after, since: since.parse().ok()?, until, is_guess: false, who: Who::parse(parts.next()?)? })
    }

    /// Nothing that begins from `at` on can be of this one any more
    fn is_long_gone(&self, at: i64) -> bool {
        let late = if self.is_guess { HERE_MS / 1000 } else { 0 };
        self.until.is_some_and(|until| is_set(until) && until + late + BORDER_S <= at)
    }
}

/// When it began, by the clock: the first and the last second that it can have been. The file says it itself. Where that does not fit its
/// length: the file's time is when it ended, and it plays slow until its times are put right
fn began(clip: &Clip, movie: &Movie) -> Option<(i64, i64)> {
    let lasts = movie.ms / 1000;
    if !is_set(clip.when) || lasts < 0 || movie.ms == 0 {
        return None;
    }
    let least = lasts - lasts * SLOW / 100;
    let says = movie.began().filter(|at| (least - 2..=lasts + CLOSES_S).contains(&(clip.when - at)));
    Some(says.map_or((clip.when - lasts, clip.when - least), |at| (at, at)))
}

/// For its name. `None`: nobody knows
pub fn begun_at(clip: &Clip, movie: &Movie) -> Option<i64> {
    began(clip, movie).map(|(first, _)| first)
}

/// Whether `clip` was begun in the nth turn: the clock or the names say so, and neither says otherwise
fn is_made_in(turns: &[Turn], n: usize, clip: &Clip, began: Option<(i64, i64)>, list: &[Clip]) -> bool {
    let (turn, next) = (&turns[n], turns.get(n + 1));
    let next_since = next.map(|n| n.since);
    // automatic recording begins with the picture: only right after another one nobody knows whose it is
    let is_alone = n.checked_sub(1).is_some_and(|before| turns[before].is_long_gone(turn.since));
    let border = if is_alone { 0 } else { BORDER_S };
    let too_early = |began: i64| is_set(turn.since) && began < turn.since + border;
    let too_late = |began: i64| next_since.is_some_and(|at| is_set(at) && began > at - BORDER_S) || turn.until.is_some_and(|at| began > at);
    if began.is_some_and(|(first, last)| too_early(first) || too_late(last)) {
        return false;
    }
    // HDZero counts its own recordings by itself
    let counted = |mark: Option<PathBuf>| mark.filter(|_| is_recorders(&clip.name));
    let (mark, next_mark) = (counted(turn.mark(list)), counted(next.and_then(|n| n.mark(list))));
    if mark.as_ref().is_some_and(|m| clip.name <= *m) || next_mark.as_ref().is_some_and(|m| clip.name > *m) {
        return false;
    }
    let by_clock = began.is_some() && is_set(turn.since) && next_since.is_none_or(is_set);
    // what came while Home was away has a name between the two as well
    let by_names = mark.is_some() && turn.until.is_none() && (next.is_none() || next_mark.is_some());
    by_clock || by_names
}

impl Note {
    /// "clip=<name>|<made>|<bytes>|<who>"; one that waits for a name "waits=" the same; one that has one "named=<was>|" and the same.
    /// One that nobody can tell about: "there=<name>|<bytes>"
    fn parse(line: &str) -> Option<Self> {
        let (key, text) = line.split_once('=')?;
        if key == "there" {
            let (name, bytes) = text.split_once('|')?;
            return Some(Self::nobodys(name.into(), bytes.parse().ok()?));
        }
        let (was, text) = match key {
            "clip" | "waits" => ("", text),
            "named" => text.split_once('|')?,
            _ => return None,
        };
        let (name, rest) = text.split_once('|')?;
        let (made, rest) = rest.split_once('|')?;
        let (bytes, who) = rest.split_once('|')?;
        let (made, bytes) = (made.parse().ok()?, bytes.parse().ok()?);
        Some(Self { name: name.into(), was: was.into(), waits: key == "waits", made, bytes, who: Who::parse(who)? })
    }

    /// Nobody can tell whose it is: noted only for its place among the others
    fn nobodys(name: PathBuf, bytes: i64) -> Self {
        Self { name, was: PathBuf::new(), waits: false, made: 0, bytes, who: Who::default() }
    }

    fn is_nobodys(&self) -> bool {
        self.who == Who::default()
    }

    fn line(&self) -> String {
        if self.is_nobodys() {
            return format!("there={}|{}\n", self.name.display(), self.bytes);
        }
        let key = match () {
            () if self.waits => "waits=".into(),
            () if self.was.as_os_str().is_empty() => "clip=".into(),
            () => format!("named={}|", self.was.display()),
        };
        format!("{key}{}|{}|{}|{}\n", self.name.display(), self.made, self.bytes, self.who.line())
    }

    fn is_of(&self, clip: &Clip, movie: &Movie) -> bool {
        (&self.name, self.made, self.bytes) == (&clip.name, movie.made, clip.bytes)
    }
}

impl RecordedBy {
    /// What cannot be read is as if it were not there
    pub fn load(file: PathBuf) -> Self {
        let text = notes::read(&file, ROOM).unwrap_or_default();
        let lines = |key: &'static str| text.lines().filter_map(move |l| l.strip_prefix(key)?.strip_prefix('='));
        // in lines of their own: older loads skip those
        let guesses: Vec<i64> = lines("guess").filter_map(|since| since.parse().ok()).collect();
        let with_guess = |t: Turn| Turn { is_guess: guesses.contains(&t.since), ..t };
        let mut turns: Vec<_> = lines("turn").filter_map(Turn::parse).map(with_guess).collect();
        let notes = text.lines().filter_map(Note::parse).collect();
        let has_places = lines("places").next().is_some();
        let names_since = lines("names").find_map(|at| at.parse().ok());
        if let Some(last) = turns.last_mut().filter(|t| t.until.is_none()) {
            let there = fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|at| at.duration_since(UNIX_EPOCH).ok());
            (last.until, last.is_guess) = (Some(there.map_or(0, |at| at.as_secs() as i64)), true);
        }
        Self { file, turns, notes, seen: None, names_since, has_places }
    }

    /// Which came first, whatever the clock said: the lower one. The recorder's numbers say it only of those that still have them: when
    /// all have names, it begins with DJI_0001 again (measured)
    pub fn place(&self, clip: &Clip) -> Option<usize> {
        self.notes.iter().rposition(|n| n.name == clip.name && n.bytes == clip.bytes)
    }

    /// Now and then while something can record
    pub fn is_here(&self, now: i64) -> io::Result<()> {
        if self.turns.last().is_none_or(|t| t.until.is_some()) {
            return Ok(());
        }
        File::options().write(true).open(&self.file)?.set_modified(UNIX_EPOCH + Duration::from_secs(now.max(0) as u64))
    }

    fn store(&self) -> io::Result<()> {
        let mut text = self.names_since.map_or(String::new(), |at| format!("names={at}\n"));
        if self.has_places {
            text.push_str("places=1\n");
        }
        for t in &self.turns {
            let (name, when) = t.after.as_ref().map_or((String::new(), 0), |(name, when)| (name.to_string_lossy().into_owned(), *when));
            let until = t.until.map_or(String::new(), |at| at.to_string());
            text.push_str(&format!("turn={name}|{when}|{}|{until}|{}\n", t.since, t.who.line()));
            if t.is_guess {
                text.push_str(&format!("guess={}\n", t.since));
            }
        }
        for n in &self.notes {
            text.push_str(&n.line());
        }
        notes::store(&self.file, &text)
    }

    /// Whether `who` has the radio only now. `list` has to be looked at, then, and given to `begins`
    pub fn is_new(&self, who: &Who) -> bool {
        self.turns.last().is_none_or(|t| t.until.is_some() || t.who != *who)
    }

    /// The one who has the last turn is there
    pub fn goes_on(&mut self, now: i64) {
        self.seen = Some(now);
    }

    /// Nobody has the radio, as far as Home knows
    pub fn nobody(&mut self, now: i64) -> io::Result<()> {
        let Some(last) = self.turns.last_mut().filter(|t| t.until.is_none()) else { return Ok(()) };
        let seen = *self.seen.get_or_insert(now);
        if (seen..seen + GONE_S).contains(&now) {
            return Ok(());
        }
        last.until = Some(seen);
        self.store()
    }

    pub fn begins(&mut self, who: Who, list: &[Clip], now: i64) -> io::Result<()> {
        self.seen = Some(now);
        match self.turns.last_mut() {
            // an aircraft may say its name a moment after it is there
            Some(last) if last.until.is_none() && last.who.becomes(&who) && (last.since..=last.since + NAMED_S).contains(&now) => {
                last.who = who;
            }
            _ => {
                let after = newest(list).map(|c| (c.name.clone(), c.when));
                self.turns.push(Turn { after, since: now, until: None, is_guess: false, who });
            }
        }
        let much = self.turns.len().saturating_sub(TURNS);
        self.turns.drain(..much);
        self.store()
    }

    /// Whose turn it was made in
    fn turn_of(&self, clip: &Clip, movie: &Movie, list: &[Clip]) -> Option<&Who> {
        let began = began(clip, movie);
        if movie.ms == 0 || matches!(movie.state, State::Unknown | State::Broken) {
            return None;
        }
        (0..self.turns.len()).rev().find(|n| is_made_in(&self.turns, *n, clip, began, list)).map(|n| &self.turns[n].who)
    }

    /// Gives the recorder's own that nobody can tell about their places among the others. `all`: everything on the card, or the oldest
    /// ones would come last. Not while something can record: its file still grows
    pub fn all_there(&mut self, all: &[Clip]) -> io::Result<()> {
        if all.is_empty() || self.turns.last().is_some_and(|t| t.until.is_none()) {
            return Ok(());
        }
        let places: HashMap<_, _> = self.notes.iter().enumerate().map(|(i, n)| ((&*n.name, n.bytes), i)).collect();
        let mut counted: Vec<&Clip> = all.iter().filter(|c| is_counted(c)).collect();
        counted.sort_by(|a, b| b.name.cmp(&a.name));
        let mut new = Vec::new();
        // the newest first: each comes before those with higher numbers
        let mut before = self.notes.len();
        for c in counted {
            match places.get(&(&*c.name, c.bytes)) {
                Some(at) => before = before.min(*at),
                // the first time nobody knows what was before those with names: the user's older ones were
                None => new.push((if self.has_places { before } else { 0 }, Note::nobodys(c.name.clone(), c.bytes))),
            }
        }
        if new.is_empty() && self.has_places {
            return Ok(());
        }
        // the notes are full: those that went would come back again and again
        let much = new.len().saturating_sub(MOST.saturating_sub(self.notes.len()));
        for (at, note) in new.into_iter().skip(much) {
            self.notes.insert(at, note);
        }
        self.has_places = true;
        self.store()
    }

    /// Notes those that are whole now. `movie`: reads the nth
    pub fn collect(&mut self, list: &[Clip], movie: impl Fn(usize) -> Movie) -> io::Result<()> {
        let mut new = Vec::new();
        let mut is_told = false;
        for (i, clip) in list.iter().enumerate().filter(|(_, c)| is_recorders(&c.name) || c.parts > 0) {
            // those from long before need not be read
            if is_set(clip.when) && self.turns.iter().all(|t| is_set(t.since) && clip.when < t.since) {
                continue;
            }
            let movie = movie(i);
            let Some(who) = self.turn_of(clip, &movie, list) else { continue };
            if self.noted(clip, &movie).is_none() {
                let since = self.names_since.filter(|_| !who.is_dji());
                let waits = since.zip(began(clip, &movie)).is_some_and(|(since, (first, _))| first >= since);
                let note = Note { name: clip.name.clone(), was: PathBuf::new(), waits, made: movie.made, bytes: clip.bytes, who: who.clone() };
                // it keeps the place that it has
                match self.notes.iter_mut().find(|n| n.is_nobodys() && n.name == note.name && n.bytes == note.bytes) {
                    Some(nobodys) => (*nobodys, is_told) = (note, true),
                    None => new.push(note),
                }
            }
        }
        if new.is_empty() && !is_told {
            return Ok(());
        }
        // none of them has another name yet: the recorder's numbers are their order, also where a date is wrong
        new.sort_by(|a, b| a.name.cmp(&b.name));
        self.notes.extend(new);
        let much = self.notes.len().saturating_sub(MOST);
        self.notes.drain(..much);
        self.store()
    }

    pub fn noted(&self, clip: &Clip, movie: &Movie) -> Option<&Who> {
        self.notes.iter().rev().find(|n| !n.is_nobodys() && n.is_of(clip, movie)).map(|n| &n.who)
    }

    pub fn received(&self) -> Received {
        let mut all = HashSet::new();
        for n in self.notes.iter().filter(|n| !n.is_nobodys()) {
            let key = (n.name.clone(), n.made, n.bytes);
            // the last note counts, as in `noted`
            if n.who.is_dji() {
                all.remove(&key);
            } else {
                all.insert(key);
            }
        }
        Received(all)
    }

    // ---- names ----

    /// From now on recordings get names
    pub fn gives_names(&mut self, now: i64) -> io::Result<()> {
        if self.names_since.is_some() || !is_set(now) {
            return Ok(());
        }
        self.names_since = Some(now);
        self.store().inspect_err(|_| self.names_since = None)
    }

    /// Whether anything may be waiting. The card is only looked at then
    pub fn waits(&self) -> bool {
        self.notes.iter().any(|n| n.waits)
    }

    /// The oldest of the list that is to get a name, and whose it is
    pub fn next(&self, list: &[Clip], movie: impl Fn(usize) -> Movie) -> Option<(usize, Who)> {
        let of = |c: &Clip| self.notes.iter().rev().find(|n| n.waits && n.name == c.name && n.bytes == c.bytes);
        let mut all = list.iter().enumerate().rev().filter_map(|(i, c)| Some((i, of(c)?)));
        all.find(|(i, n)| n.made == movie(*i).made).map(|(i, n)| (i, n.who.clone()))
    }

    /// It has this name now; the same one: it keeps the recorder's
    pub fn is_named(&mut self, was: &Path, bytes: i64, name: &Path) -> io::Result<()> {
        for n in self.notes.iter_mut().filter(|n| n.waits && n.name == was && n.bytes == bytes) {
            n.waits = false;
            if was != name {
                (n.was, n.name) = (was.into(), name.into());
            }
        }
        self.store()
    }

    /// A video that was made of `of`: it is of the same one
    pub fn is_made_of(&mut self, who: Who, clip: &Clip, movie: &Movie) -> io::Result<()> {
        self.notes.push(Note { name: clip.name.clone(), was: PathBuf::new(), waits: false, made: movie.made, bytes: clip.bytes, who });
        self.store()
    }

    /// "Whoop, Analog"; `None`: nobody knows
    pub fn said(&self, clip: &Clip, movie: &Movie) -> Option<String> {
        let beside = || clip.is_beside().then(|| Source::Hdzero.about().name.into());
        self.noted(clip, movie).map(Who::said).or_else(beside)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movie::SINCE_1904;
    use crate::testing::Folder;

    const NOW: i64 = 1_800_000_000;

    fn who(engine: &str, name: &str) -> Who {
        let channel = if engine == "none" { "" } else { "R5" };
        Who { engine: engine.into(), channel: channel.into(), name: name.into() }
    }

    fn clip(n: i32, when: i64) -> Clip {
        Clip { name: format!("100MEDIA/DJI_{n:04}.MOV").into(), when, bytes: 5, parts: 0 }
    }

    fn whole(_: usize) -> Movie {
        Movie { state: State::Good, made: 7, ms: 20_000, ..Movie::default() }
    }

    fn all(by: &RecordedBy, list: &[Clip]) -> Vec<Option<String>> {
        list.iter().map(|c| by.said(c, &whole(0))).collect()
    }

    fn some(names: &[&str]) -> Vec<Option<String>> {
        names.iter().map(|n| (!n.is_empty()).then(|| (*n).into())).collect()
    }

    #[test]
    fn each_in_its_turn() {
        let root = Folder::new("recorded-by");
        let mut by = RecordedBy::load(root.path("by"));
        let mut list = vec![clip(1, NOW - 9000)];
        by.begins(who("none", ""), &list, NOW).unwrap();
        assert!(by.is_new(&who("none", "Avata 2")));
        by.begins(who("none", "Avata 2"), &list, NOW + 5).unwrap(); // the same one: now it has its name
        assert!(!by.is_new(&who("none", "Avata 2")));
        list.insert(0, clip(2, NOW + 60));
        by.begins(who("analog", "Whoop | 65"), &list, NOW + 100).unwrap();
        list.insert(0, clip(3, NOW + 160));
        by.begins(who("raven", ""), &list, NOW + 200).unwrap();
        list.insert(0, clip(4, 5)); // the clock went back
        by.collect(&list, whole).unwrap();
        let said = some(&["Analog", "Whoop | 65, Analog", "Avata 2", ""]);
        assert_eq!(all(&by, &list), said);
        assert_eq!(all(&RecordedBy::load(root.path("by")), &list), said);
        // another recording of that name
        assert_eq!(by.said(&list[0], &Movie { made: 8, ..whole(0) }), None);
    }

    #[test]
    fn nothing_false() {
        let root = Folder::new("recorded-by-not");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", ""), &[clip(1, 50)], 100).unwrap(); // the clock is not set
        let other_card = [clip(9, NOW), clip(1, 51)];
        by.collect(&other_card, whole).unwrap();
        assert_eq!(all(&by, &other_card), some(&["", ""]));
        // it is still being recorded, and noted when it is whole
        let list = [clip(2, NOW), clip(1, 50)];
        by.collect(&list, |_| Movie { state: State::Broken, ..Movie::default() }).unwrap();
        assert_eq!(all(&by, &list), some(&["", ""]));
        by.collect(&list, whole).unwrap();
        assert_eq!(all(&by, &list), some(&["Analog", ""]));
        let beside = Clip { name: "OpenOFDM/OFDM_0001.cells".into(), parts: 1, ..clip(1, 1) };
        assert_eq!(by.said(&beside, &Movie::default()).as_deref(), Some("HDZero"));
    }

    /// Formatted, or the newest one deleted: the recorder begins with a name that was there before
    #[test]
    fn names_that_come_again() {
        let root = Folder::new("recorded-by-again");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", ""), &[], NOW).unwrap();
        by.begins(who("none", "Avata 2"), &[clip(3, NOW + 50)], NOW + 100).unwrap();
        for list in [vec![clip(1, NOW + 160)], vec![clip(3, NOW + 160)], vec![clip(3, NOW + 160), clip(2, NOW + 40)]] {
            assert_eq!(by.turn_of(&list[0], &whole(0), &list).map(Who::said).as_deref(), Some("Avata 2"), "{list:?}");
        }
        let list = [clip(3, 9), clip(2, 8)]; // and the clock is not set
        assert_eq!(by.turn_of(&list[0], &whole(0), &list), None);
    }

    /// It ends because the aircraft goes, and a receiver starts before the file is closed
    #[test]
    fn it_ends_in_the_next_turn() {
        let root = Folder::new("recorded-by-ends");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("none", "Avata 2"), &[clip(1, NOW - 9)], NOW).unwrap();
        by.begins(who("analog", ""), &[clip(2, NOW + 99), clip(1, NOW - 9)], NOW + 100).unwrap();
        let said = |ended: i64, ms: i64| {
            let list = [clip(2, NOW + ended), clip(1, NOW - 9)];
            by.turn_of(&list[0], &Movie { ms, ..whole(0) }, &list).map(Who::said)
        };
        assert_eq!(said(103, 60_000).as_deref(), Some("Avata 2"));
        assert_eq!(said(200, 60_000).as_deref(), Some("Analog"));
        assert_eq!([said(103, 1_000), said(101, 4_000), said(103, 101_000), said(103, 0)], [None, None, None, None]);
    }

    #[test]
    fn names_against_the_clock() {
        let root = Folder::new("recorded-by-both");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", ""), &[clip(1, NOW - 9)], NOW).unwrap();
        by.begins(who("none", "Avata 2"), &[clip(2, NOW + 50), clip(1, NOW - 9)], NOW + 100).unwrap();
        // after the second began, says its name; before it, says its time
        let list = [clip(3, NOW + 90), clip(2, NOW + 50), clip(1, NOW - 9)];
        assert_eq!(list.each_ref().map(|c| by.turn_of(c, &whole(0), &list).map(Who::said)), [None, Some("Analog".into()), None]);
    }

    /// The goggles were switched off, and something without Home recorded; or Home has crashed
    #[test]
    fn while_home_was_away() {
        let root = Folder::new("recorded-by-away");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", ""), &[clip(1, NOW - 9)], NOW).unwrap();
        by.is_here(NOW + 600).unwrap();
        let mut by = RecordedBy::load(root.path("by"));
        let list = [clip(3, NOW + 5000), clip(2, NOW + 610), clip(1, NOW - 9)];
        let said = |by: &RecordedBy, list: &[Clip]| list.iter().map(|c| by.turn_of(c, &whole(0), list).map(Who::said)).collect::<Vec<_>>();
        assert_eq!(said(&by, &list), some(&["", "Analog", ""]));
        let late = [clip(2, NOW + 630), clip(1, NOW - 9)]; // it began right after Home was last there: already something else?
        assert_eq!(said(&by, &late), some(&["", ""]));
        assert!(by.is_new(&who("analog", "")));
        by.is_here(NOW + 9000).unwrap(); // not in that turn any more
        by.begins(who("analog", ""), &list, NOW + 9000).unwrap();
        assert_eq!(said(&by, &list), some(&["", "Analog", ""]));
        assert_eq!(said(&RecordedBy::load(root.path("by")), &list), some(&["", "Analog", ""]));
        let list = [clip(3, 70), clip(2, 60), clip(1, NOW - 9)]; // no clock: nobody knows which of them
        assert_eq!(said(&by, &list), some(&["", "", ""]));
    }

    /// The clock is not set, so that both say the same time: another card, or DJI's recorder without Home
    #[test]
    fn another_one_of_the_same_name_and_time() {
        let root = Folder::new("recorded-by-same");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", ""), &[clip(1, 50)], 100).unwrap();
        let list = [clip(2, 200), clip(1, 50)];
        by.collect(&list, whole).unwrap();
        assert_eq!(all(&by, &list), some(&["Analog", ""]));
        assert_eq!(all(&by, &[Clip { bytes: 6, ..clip(2, 200) }]), some(&[""]));
    }

    /// Home is there, but does not know who records
    #[test]
    fn after_the_last_one_has_gone() {
        let root = Folder::new("recorded-by-gone");
        let mut by = RecordedBy::load(root.path("by"));
        by.nobody(NOW).unwrap();
        by.begins(who("analog", ""), &[clip(1, NOW - 9)], NOW).unwrap();
        by.goes_on(NOW + 100);
        by.nobody(NOW + 109).unwrap();
        assert!(!by.is_new(&who("analog", "")), "only a moment");
        by.goes_on(NOW + 110);
        by.nobody(NOW + 111).unwrap();
        by.nobody(NOW + 120).unwrap();
        assert!(by.is_new(&who("analog", "")));
        let list = [clip(3, NOW + 200), clip(2, NOW + 125), clip(1, NOW - 9)]; // the second one began at 105
        by.collect(&list, whole).unwrap();
        assert_eq!(all(&by, &list), some(&["", "Analog", ""]));
    }

    /// Automatic recording begins with the picture. Only right after somebody else nobody knows whose it is
    #[test]
    fn it_begins_right_after_the_receiver() {
        let root = Folder::new("recorded-by-first");
        // 20 s long: so long after the second turn's start it began
        let said = |by: &RecordedBy, start: i64, after: i64| {
            let list = [clip(2, start + after + 20), clip(1, NOW - 9)];
            by.turn_of(&list[0], &whole(0), &list).map(Who::said)
        };
        let second = |by: &mut RecordedBy, start: i64| {
            by.begins(who("analog", "Second"), &[clip(1, NOW - 9)], start).unwrap();
            by.is_here(start + 1000).unwrap();
        };
        let first = |file: &str| {
            let mut by = RecordedBy::load(root.path(file));
            by.begins(who("fpvos", "First"), &[clip(1, NOW - 9)], NOW).unwrap();
            by
        };
        let (is_second, nobody) = (Some("Second, Analog".to_string()), None::<String>);
        // the first one was last seen at 100, and the second one comes `gap` later
        for (gap, at_once) in [(BORDER_S - 1, &nobody), (BORDER_S, &is_second), (64, &is_second)] {
            let mut by = first(&format!("gap{gap}"));
            by.goes_on(NOW + 100);
            by.nobody(NOW + 100 + GONE_S).unwrap();
            let start = NOW + 100 + gap;
            second(&mut by, start);
            for by in [&by, &RecordedBy::load(root.path(&format!("gap{gap}")))] {
                let all = [-1, 0, BORDER_S - 1, BORDER_S].map(|after| said(by, start, after));
                assert_eq!(all, [nobody.clone(), at_once.clone(), at_once.clone(), is_second.clone()], "{gap}");
            }
        }
        // straight from one to the other
        let mut by = first("straight");
        second(&mut by, NOW + 100);
        assert_eq!([4, 5].map(|after| said(&by, NOW + 100, after)), [nobody.clone(), is_second.clone()]);
        // Home was away: it may have been there for a while after Home last said so, also when Home has started twice since
        for (gap, at_once) in [(HERE_MS / 1000 + BORDER_S - 1, &nobody), (HERE_MS / 1000 + BORDER_S, &is_second)] {
            let file = format!("away{gap}");
            first(&file).is_here(NOW + 100).unwrap();
            let mut by = RecordedBy::load(root.path(&file));
            second(&mut by, NOW + 100 + gap);
            for by in [&by, &RecordedBy::load(root.path(&file))] {
                assert_eq!(said(by, NOW + 100 + gap, 4), *at_once, "{gap}");
            }
        }
        // an older load reads the same turns: it skips lines that it does not know, but a turn that it cannot read would be the one before's
        let mut by = first("older");
        second(&mut by, NOW + 100);
        RecordedBy::load(root.path("older")).nobody(NOW + 2000).unwrap();
        RecordedBy::load(root.path("older")).gives_names(NOW + 2000).unwrap();
        let text = fs::read_to_string(root.path("older")).unwrap();
        let turns: Vec<_> = text.lines().filter_map(|l| l.strip_prefix("turn=")).collect();
        let ends = turns.iter().map(|t| t.split('|').nth(3).unwrap().parse::<i64>().ok());
        assert_eq!(ends.collect::<Vec<_>>(), [None, Some(NOW + 1100)], "{text}");
        assert!(text.contains(&format!("guess={}\n", NOW + 100)), "{text}");
        // the clock was set in between: nobody knows how long that was
        let mut by = RecordedBy::load(root.path("clock"));
        by.begins(who("fpvos", "First"), &[], 100).unwrap();
        by.goes_on(200);
        by.nobody(200 + GONE_S).unwrap();
        second(&mut by, NOW + 100);
        assert_eq!([4, 5].map(|after| said(&by, NOW + 100, after)), [nobody, is_second]);
    }

    /// The first aircraft never says its name; later there is another one
    #[test]
    fn a_name_that_comes_late_is_another_ones() {
        let root = Folder::new("recorded-by-late");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("none", ""), &[clip(1, NOW - 9)], NOW).unwrap();
        by.begins(who("none", "Avata 2"), &[clip(2, NOW + 90), clip(1, NOW - 9)], NOW + 100).unwrap();
        let list = [clip(3, NOW + 200), clip(2, NOW + 90), clip(1, NOW - 9)];
        by.collect(&list, whole).unwrap();
        assert_eq!(all(&by, &list), some(&["Avata 2", "DJI", ""]));
    }

    /// So long a file plays too slow until its times are right: its end less its length lies before this turn, where another drone was on
    #[test]
    fn a_long_one_is_not_the_drones_before() {
        let root = Folder::new("recorded-long");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", "First"), &[], NOW).unwrap();
        by.begins(who("analog", "Second"), &[], NOW + 1000).unwrap();
        let began = NOW + 1060;
        let ends = began + 1200;
        let list = [clip(1, ends)];
        let slow = |made: i64| Movie { state: State::Good, made: (made + SINCE_1904) as u32, ms: 1200 * 1110, ..Movie::default() };
        by.collect(&list, |_| slow(began)).unwrap();
        assert_eq!(by.said(&list[0], &slow(began)).as_deref(), Some("Second, Analog"));
        assert_eq!(begun_at(&list[0], &slow(began)), Some(began));
        // its own word does not fit, and the rest is not exact enough: nobody
        let mut by = RecordedBy::load(root.path("other"));
        by.begins(who("analog", "First"), &[], NOW).unwrap();
        by.begins(who("analog", "Second"), &[], NOW + 1000).unwrap();
        by.collect(&list, |_| slow(5)).unwrap();
        assert_eq!(by.said(&list[0], &slow(5)), None);
    }

    #[test]
    fn who_waits_for_a_name() {
        let root = Folder::new("recorded-names");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", "Whoop"), &[], NOW).unwrap();
        // from before Home gave any
        let old = clip(1, NOW + 100);
        by.collect(std::slice::from_ref(&old), whole).unwrap();
        by.gives_names(NOW + 200).unwrap();
        by.collect(std::slice::from_ref(&old), whole).unwrap();
        assert!(!by.waits());
        let list = [clip(3, NOW + 500), clip(2, NOW + 300), old];
        by.collect(&list, whole).unwrap();
        by = RecordedBy::load(root.path("by"));
        assert_eq!(by.next(&list, whole), Some((1, who("analog", "Whoop"))));
        assert_eq!(by.next(&list, |_| Movie { made: 9, ..whole(0) }), None); // another card
        let named = Clip { name: "100MEDIA/2027-01-15 09-00 Whoop.MOV".into(), ..list[1].clone() };
        by.is_named(&list[1].name, 5, &named.name).unwrap();
        assert_eq!(by.next(&list, whole).map(|n| n.0), Some(0));
        by.is_named(&list[0].name, 5, &list[0].name).unwrap();
        assert!(!by.waits());
        by = RecordedBy::load(root.path("by"));
        assert_eq!(by.said(&named, &whole(0)).as_deref(), Some("Whoop, Analog"));
        assert_eq!(by.said(&list[0], &whole(0)).as_deref(), Some("Whoop, Analog"));
        // DJI's own keep DJI's names
        by.begins(who("none", "Avata"), &[], NOW + 1000).unwrap();
        by.collect(&[clip(4, NOW + 1100)], whole).unwrap();
        assert!(!by.waits());
    }

    /// The one before has another name by now, and the recorder begins with DJI_0001 again, also in the turn that goes on
    #[test]
    fn the_numbers_begin_again() {
        let root = Folder::new("recorded-again");
        let mut by = RecordedBy::load(root.path("by"));
        by.gives_names(NOW).unwrap();
        by.begins(who("analog", "First"), &[], NOW).unwrap();
        let mut list = vec![clip(2, NOW + 100)];
        by.collect(&list, whole).unwrap();
        by.begins(who("fpvos", "Second"), &list, NOW + 200).unwrap();
        let name = Path::new("100MEDIA/2027-01-15 09-00 First.MOV");
        by.is_named(&list[0].name, 5, name).unwrap();
        list[0].name = name.into();
        list.insert(0, clip(1, NOW + 300));
        by.collect(&list, whole).unwrap();
        assert_eq!(all(&by, &list), some(&["Second, fpvOS", "First, Analog"]));
        assert!(by.place(&list[1]) < by.place(&list[0]) && by.place(&list[0]).is_some());
    }

    /// It has its place, and nothing is said of it. When somebody can tell later, it keeps the place
    #[test]
    fn nobody_can_tell() {
        let root = Folder::new("recorded-nobody");
        let mut by = RecordedBy::load(root.path("by"));
        let list = [clip(2, NOW + 100), clip(1, NOW - 9000)];
        by.gives_names(NOW).unwrap();
        by.begins(who("analog", "First"), &[], NOW).unwrap();
        by.all_there(&list).unwrap();
        assert_eq!(by.place(&list[1]), None, "something may be recorded: its size is not known yet");
        by.goes_on(NOW + 200);
        by.nobody(NOW + 200 + GONE_S).unwrap();
        by.all_there(&list).unwrap();
        let mut by = RecordedBy::load(root.path("by"));
        assert_eq!((by.place(&list[1]), by.place(&list[0]), by.waits()), (Some(0), Some(1), false));
        assert_eq!(all(&by, &list), [None, None]);
        by.all_there(&[clip(3, NOW - 8000)]).unwrap();
        by.collect(&list, whole).unwrap();
        assert_eq!((by.place(&list[1]), by.place(&list[0]), by.notes.len(), by.waits()), (Some(0), Some(1), 3, true));
        assert_eq!(all(&by, &list), [Some("First, Analog".into()), None]);
    }

    /// Noted at once, and the clock was wrong for the last one: their order is that of the numbers
    #[test]
    fn the_order_does_not_come_from_the_clock() {
        let root = Folder::new("recorded-order");
        let mut by = RecordedBy::load(root.path("by"));
        by.begins(who("analog", "First"), &[], 100).unwrap();
        let list = [clip(1, NOW + 300), clip(2, NOW + 200), clip(3, NOW + 100)];
        by.notes.clear();
        by.turns[0].after = Some((clip(0, NOW).name, NOW));
        let with: Vec<_> = list.iter().cloned().chain([clip(0, NOW)]).collect();
        by.collect(&with, whole).unwrap();
        assert_eq!(list.each_ref().map(|c| by.place(c)), [Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn it_does_not_grow() {
        let root = Folder::new("recorded-by-most");
        let mut by = RecordedBy::load(root.path("by"));
        for i in 0..20 {
            by.names_since = Some(1);
            by.begins(who("analog", &format!("{i}")), &[], NOW).unwrap();
        }
        let list: Vec<_> = (0..MOST as i32 + 9).rev().map(|n| clip(n, NOW + 99)).collect();
        by.collect(&list, whole).unwrap();
        let again = RecordedBy::load(root.path("by"));
        assert_eq!((again.turns.len(), again.notes.len()), (TURNS, MOST));
        assert!(again.said(&list[0], &whole(0)).is_some() && again.said(&list[MOST + 8], &whole(0)).is_none());
        for broken in ["turn=\nclip=\nturn=a|b|c|d\nclip=a|1|5|nobody||\nfile=a|1|analog||\n", "turn=||||\n"] {
            root.put("by", broken, 1);
            let none = RecordedBy::load(root.path("by"));
            assert!(none.turns.is_empty() && none.notes.is_empty());
        }
    }
}
