//! Settings and Logs for the goggles' web page: the same pages, rows and presses as here, as data. The browser names a row and what it
//! showed; what a press on it would do is done, by the same functions. Every section and row of Home is there, in Home's order and words,
//! without a list of them here or in the page: what Home gets, the browser gets.
//!
//! What each change needs is in web/rights.rs, and which pages there are in web/pages.rs. With a drone about a guest without the password
//! changes nothing at all.

use std::fmt::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use home_ui::Key;

use crate::call::Secret;
use crate::clips::Clip;
use crate::days::here;
use crate::gallery::{self, Gallery};
use crate::home::{Home, LogView, Nav, Place, Typed, Wish};
use crate::logs::{Level, Line};
use crate::movie::State;
use crate::remote::Said;
use crate::rows::{Page, Row};
use crate::service_page::{lets_in, STARS};
use crate::services::{Service, ServiceRow, BROWSER, FIREWALL, FOLDER, NETWORK, SHARE};
use crate::web::does::{Does, Done};
use crate::{board, log_page, photo, previews, receiver_pages, recordings, sections, theme};

/// Settings, Recordings
const RECORDINGS: (Place, usize) = (Place::Group, 2);
/// Where Logs is there
const LOGS: &str = "/logs";
/// To a guest of a trusted network
const LOG_IN: &str = "Log in to change";
/// So the web server calls it
const GUEST: &str = "guest";
/// With one of them off or changed the page may be gone, or others see the picture
const HOLDS: [&str; 4] = [NETWORK, BROWSER, FIREWALL, SHARE];
/// Of Network's rows, those that are for pressing
pub(crate) const JOINS: &str = "use-";
const MOVES: [(&str, &str); 2] = [("up", "Move"), ("down", "Move")];
/// Of Sharing: the links that open the video, of the whole view and of the feed, and where the web server has them for who has logged in
pub const LINKS: [(&str, &str); 2] = [("link", "/live/link"), ("link-feed", "/live/link-feed")];
/// And the rows for others
const NEW_LINKS: [&str; 2] = ["new", "new-feed"];
const KEYS: [(&str, Key); 3] = [("left", Key::Left), ("right", Key::Right), ("ok", Key::Ok)];
/// The shortest password that the core takes
pub const PASSWORD: usize = 8;
const CHANGED: &str = "Changed meanwhile. Try again";

/// How far a request may go
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum May {
    Read,
    /// The same four while a receiver runs, see [`settled`]
    Beside,
    BesideSure,
    BesideKept,
    BesideProven,
    Change,
    /// Who asks has logged in, or is on the cable
    Sure,
    /// The right password came with it, but the page had it from a change before
    Kept,
    /// The right password was typed for it
    Proven,
}

/// Whether nobody vouches for who asks. The right password counts as a login for the change that it came with, whatever runs or flies.
/// The web server alone says so, after its own check; the answer is a guest's again
pub fn acts_as_guest(is_guest: bool, may: May) -> bool {
    let may = settled(may);
    may < May::Sure || is_guest && may < May::Kept
}

/// What the browser wants. `May` is the web server's word, not the browser's
#[derive(Debug, PartialEq, Eq)]
pub struct Request<'t> {
    pub may: May,
    /// Of a trusted network, without the login. The web server's word, too
    pub is_guest: bool,
    pub what: What<'t>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum What<'t> {
    /// `None`: the first section
    Page(Option<(Place, usize)>),
    Press {
        place: Place,
        at: usize,
        seen: Seen<'t>,
        key: Key,
        /// The one that came with the page, see [`with_word`]. Empty: none
        word: &'t str,
    },
    Type {
        place: Place,
        at: usize,
        seen: Seen<'t>,
        text: &'t str,
    },
    /// One of the row's values
    Choose {
        place: Place,
        at: usize,
        seen: Seen<'t>,
        to: &'t str,
    },
    /// The page of this service
    Of(&'t str),
    /// A slider was moved to this number
    Slide {
        place: Place,
        at: usize,
        seen: Seen<'t>,
        to: i32,
    },
    Log(LogView),
    /// The recordings
    Clips,
    /// The buttons, see [`crate::remote`]
    Keys(Vec<Said>),
}

/// The row as the browser had it: rows come and go, and nothing else may be meant
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seen<'t> {
    id: i32,
    label: &'t str,
    value: &'t str,
    /// What the page was about ([`pages::mark`])
    mark: Option<u32>,
}

/// "All receivers" was there: an address that somebody kept still leads to its setting
const ALL_RECEIVERS: i32 = 41;
/// And "Controls", whose rows are in General
const CONTROLS: i32 = 48;

fn place_of(number: &str) -> Option<Place> {
    pages::place(match number.parse().ok()? {
        ALL_RECEIVERS => Place::Receivers as i32,
        CONTROLS => Place::General as i32,
        number => number,
    })
}

/// `<at>`, or `<at>.<mark>`
fn at_of(text: &str) -> Option<(usize, Option<u32>)> {
    match text.split_once('.') {
        Some((at, mark)) => Some((at.parse().ok()?, Some(u32::from_str_radix(mark, 16).ok()?))),
        None => Some((text.parse().ok()?, None)),
    }
}

/// A photo for a drone's tile. The browser has decoded it and cut it out: what comes are pixels, and nothing else of the user's file
#[derive(Debug, PartialEq, Eq)]
pub struct Photo<'t> {
    pub may: May,
    pub is_guest: bool,
    pub at: usize,
    pub mark: Option<u32>,
    /// A .tgp, not looked at yet
    pub picture: &'t [u8],
}

/// The most that a request with a photo has: a few short words come before it
pub const PHOTO_MOST: usize = (theme::CRAFT.0 * theme::CRAFT.1 * 2) as usize + 512;
const PHOTO: &str = "photo";

/// Whether this is the begin of one
pub fn is_photo(got: &[u8]) -> bool {
    let mut words = got.split(|b| *b == b'\n').skip(1).skip_while(|w| *w == GUEST.as_bytes());
    words.next() == Some(PHOTO.as_bytes()) && words.next().is_some()
}

pub fn sent_photo(got: &[u8]) -> Option<Photo<'_>> {
    let next = |rest: &mut &'_ [u8]| -> Option<String> {
        let end = rest.iter().position(|b| *b == b'\n')?;
        let word = std::str::from_utf8(&rest[..end]).ok()?.to_owned();
        *rest = &rest[end + 1..];
        Some(word)
    };
    let mut rest = got;
    let may = may_of(&next(&mut rest)?)?;
    let mut what = next(&mut rest)?;
    let is_guest = what == GUEST;
    if is_guest {
        what = next(&mut rest)?;
    }
    if what != PHOTO {
        return None;
    }
    let (at, mark) = at_of(&next(&mut rest)?)?;
    Some(Photo { may, is_guest, at, mark, picture: rest })
}

/// What it does, for who may do it. `Err`: why not, for the user
pub fn takes_photo(h: &Home, may: May, at: usize, mark: Option<u32>) -> Result<Vec<Wish>, &'static str> {
    if may < May::Change {
        return Err("Not now");
    }
    let (i, craft) = h.edited().filter(|(i, _)| *i == at && pages::is_meant(h, Place::Picture, at, mark)).ok_or(CHANGED)?;
    let all = vec![Wish::Keep(Box::new(photo::with(h, i, craft, "new".into())))];
    // by the same rules as each other change of a drone
    match rights::refused(h, may, Place::Picture, at, &all) {
        Some(why) => Err(why),
        None => Ok(all),
    }
}

/// The photo of the drone that the page is about. A guest gives the password with each one
fn put_photo(out: &mut String, h: &Home) {
    let Some((_, craft)) = h.edited() else { return };
    out.push_str("\"photo\":{");
    pair(out, "name", &craft.name);
    pair(out, "about", &craft.sub());
    if h.is_guest {
        out.push_str("\"sure\":1,");
    } else {
        pair(out, "picture", &craft.picture);
    }
    close(out, '}');
    out.push(',');
}

fn may_of(word: &str) -> Option<May> {
    Some(match word {
        "read" => May::Read,
        "beside" => May::Beside,
        "beside sure" => May::BesideSure,
        "beside kept" => May::BesideKept,
        "beside proven" => May::BesideProven,
        "change" => May::Change,
        "sure" => May::Sure,
        "kept" => May::Kept,
        "proven" => May::Proven,
        _ => return None,
    })
}

/// One word or text in each line
pub fn parse(text: &str) -> Option<Request<'_>> {
    let mut lines = text.split('\n');
    let mut next = || lines.next();
    let may = may_of(next()?)?;
    let mut what = next()?;
    let is_guest = what == GUEST;
    if is_guest {
        what = next()?;
    }
    if what == "log" {
        let file = next()?.parse().ok()?;
        let level = match next()? {
            "0" => Level::Info,
            "1" => Level::Warning,
            "2" => Level::Error,
            _ => return None,
        };
        return Some(Request { may, is_guest, what: What::Log(LogView { file, level, who: next()?.into() }) });
    }
    if what == "keys" {
        return crate::remote::parse(&mut next).map(|said| Request { may, is_guest, what: What::Keys(said) });
    }
    if what == "clips" {
        return next().is_none().then_some(Request { may, is_guest, what: What::Clips });
    }
    if what == "first" {
        return next().is_none().then_some(Request { may, is_guest, what: What::Page(None) });
    }
    if what == "service" {
        let id = next()?;
        return next().is_none().then_some(Request { may, is_guest, what: What::Of(id) });
    }
    let (place, (at, mark)) = (place_of(next()?)?, at_of(next()?)?);
    if what == "page" {
        return Some(Request { may, is_guest, what: What::Page(Some((place, at))) });
    }
    let seen = Seen { id: next()?.parse().ok()?, label: next()?, value: next()?, mark };
    let what = match what {
        "type" => What::Type { place, at, seen, text: next()? },
        "choose" => What::Choose { place, at, seen, to: next()? },
        "slide" => What::Slide { place, at, seen, to: next()?.parse().ok()? },
        key => What::Press { place, at, seen, key: KEYS.iter().find(|(name, _)| *name == key)?.1, word: next().unwrap_or_default() },
    };
    // a text with a line end in it is none of ours
    next().is_none().then_some(Request { may, is_guest, what })
}

fn service<'a>(h: &'a Home, place: Place, at: usize) -> Option<&'a Service> {
    h.services.list.get(at).filter(|_| place == Place::Service)
}

/// The page with what may leave the goggles. A password and the user name are only "Set": over the cable and in a trusted network nobody
/// has to know them. Status has lines of the logs. A guest gets nobody's address
fn page<'a>(h: &'a Home, place: Place, at: usize) -> Page<'a> {
    let mut page = pages::page(h, place, at);
    if let Some(s) = service(h, place, at) {
        // covered on the goggles or not
        let is_it = |r: &ServiceRow, value: &str| lets_in(s, r) && !r.value.is_empty() && (r.value == value || value == STARS);
        let secret = |value: &str| s.rows.iter().any(|r| is_it(r, value));
        page.rows.iter_mut().filter(|r| secret(&r.value)).for_each(|r| r.value = "Set".into());
    }
    if place == Place::System {
        page.rows.iter_mut().filter(|r| r.id == crate::system::USER).for_each(|r| r.value = "Set".into());
    }
    if service(h, place, at).is_some_and(|s| s.id == FOLDER) {
        let user = h.services.login.as_ref().map_or("", |l| &*l.user);
        page.rows.iter_mut().filter(|r| !user.is_empty() && r.value == user).for_each(|r| r.value = "Set".into());
    }
    if place == Place::Status {
        let names = known_names(h);
        // a service says its own address there: that is what the browser was opened with
        let is_line = |r: &&mut Row| crate::status::is_problem(r.id);
        page.rows.iter_mut().filter(is_line).for_each(|r| r.state = without_names(&r.state, &names).into());
    }
    viewers::hide(h, &mut page);
    page
}

/// What a request does. `Err`: why not, for the user
pub fn wishes(h: &Home, may: May, place: Place, at: usize, seen: Seen, key: Key) -> Result<Vec<Wish>, &'static str> {
    if may < May::Change {
        return Err("Not now");
    }
    let page = page(h, place, at);
    let is_it = |r: &&Row| r.id == seen.id && r.label.as_deref().unwrap_or("") == seen.label && r.value == seen.value;
    page.rows.iter().find(is_it).filter(|_| pages::is_meant(h, place, at, seen.mark)).ok_or(CHANGED)?;
    let all = pages::press(h, place, at, seen.id, key);
    // a browser opens another page by itself
    if does::is_nothing(h, place, at, &all) || pages::leads(h, place, at, &all).is_some() {
        return Err(CHANGED);
    }
    match rights::refused(h, may, place, at, &all) {
        Some(why) => Err(why),
        None => Ok(all),
    }
}

/// A slider moved to any of its steps at once. What a press on it would do decides, as for all others: only its number is another one
pub fn slid(h: &Home, may: May, place: Place, at: usize, seen: Seen, to: i32) -> Result<Vec<Wish>, &'static str> {
    let slide = page(h, place, at).rows.iter().find(|r| r.id == seen.id).and_then(|r| r.slide);
    if !slide.ok_or(CHANGED)?.takes(to) {
        return Err("Not in range");
    }
    // at an end one of the two does nothing
    let press = |key| wishes(h, may, place, at, seen, key);
    let mut all = press(Key::Right).or_else(|_| press(Key::Left))?;
    match &mut all[..] {
        [Wish::Set(_, set)] if set.len() == 1 => set[0].1 = to.to_string(),
        [Wish::Ask { what: "set", b, .. }] => *b = to.to_string(),
        [Wish::Tones(_) | Wish::OwnLook(_), ..] if place == Place::Part => {
            all = receiver_pages::slide_to(h, at, seen.id, to);
        }
        _ => return Err(CHANGED),
    }
    Ok(all)
}

/// A text for a row that takes one: what the row wants with it. [`Wish::Type`] has it as its text, and [`Wish::MakeKey`] says for which radio
pub fn typed(h: &Home, may: May, place: Place, at: usize, seen: Seen, text: &str) -> Result<Wish, &'static str> {
    let mut all = wishes(h, may, place, at, seen, Key::Ok)?;
    let is_fine = |most: usize| text.len() <= most && !text.chars().any(char::is_control);
    match all.pop() {
        Some(Wish::Type { typed: Typed::Password, .. }) if text.len() < PASSWORD => Err("Password: 8 to 63 characters"),
        Some(Wish::Type { title, key, most, typed, .. }) if is_fine(most) => Ok(Wish::Type { title, text: text.into(), key, most, typed }),
        Some(Wish::MakeKey(_)) if Secret::parse(text).is_none() => Err("Key: 64 digits, 0-9 and a-f"),
        Some(Wish::MakeKey(radio)) => Ok(Wish::MakeKey(radio)),
        Some(Wish::Type { .. }) => Err("Too long, or invalid character"),
        _ => Err(CHANGED),
    }
}

// ---- what the browser gets ----

/// `why` no button counts now. Empty: they do. `is_late`: the click was meant for the page before. `now`: our clock, for the next
/// [`Said::when`]
pub fn show_keys(why: &str, is_late: bool, now: i64) -> String {
    let mut out = String::from("{");
    pair(&mut out, "off", why);
    if is_late {
        out.push_str("\"late\":true,");
    }
    out.push_str(&format!("\"at\":{now},"));
    close(&mut out, '}');
    out
}

/// The same with why this button, or the one before, did nothing, though others may
pub fn with_no(mut answer: String, why: &str) -> String {
    if answer.pop() == Some('}') {
        answer.push(',');
        pair(&mut answer, "no", why);
        close(&mut answer, '}');
    }
    answer
}

fn text(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' || c == '\u{7f}' => drop(write!(out, "\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `"name":"value",`
fn pair(out: &mut String, name: &str, value: &str) {
    let _ = write!(out, "\"{name}\":");
    text(out, value);
    out.push(',');
}

fn close(out: &mut String, with: char) {
    if out.ends_with(',') {
        out.pop();
    }
    out.push(with);
}

fn put_look(out: &mut String, color: Option<u32>, percent: Option<i32>) {
    if let Some(color) = color {
        let _ = write!(out, "\"color\":\"#{:06x}\",", color & 0xff_ffff);
    }
    if let Some(percent) = percent {
        let _ = write!(out, "\"part\":{},", percent.clamp(0, 100));
    }
}

/// How the goggles are, above the rows of Status
fn put_board(out: &mut String, h: &Home) {
    out.push_str("\"board\":[");
    for tile in &board::tiles(h) {
        out.push('{');
        pair(out, "label", tile.label);
        pair(out, "value", &tile.value);
        pair(out, "side", &tile.side);
        put_look(out, tile.color, tile.percent);
        close(out, '}');
        out.push(',');
    }
    close(out, ']');
    out.push(',');
}

/// Where a browser gets the link that this row only calls "Set"
fn link_from(h: &Home, place: Place, at: usize, row: &Row) -> Option<&'static str> {
    service(h, place, at).filter(|s| s.id == SHARE)?;
    match &pages::press(h, place, at, row.id, Key::Ok)[..] {
        [Wish::Ask { what: "press", a, .. } | Wish::Uncover(a)] => LINKS.iter().find(|(id, _)| id == a).map(|(_, from)| *from),
        _ => None,
    }
}

fn put_choices(out: &mut String, all: &[(String, String)]) {
    if all.is_empty() {
        return;
    }
    out.push_str("\"choices\":[");
    for (said, _) in all {
        text(out, said);
        out.push(',');
    }
    close(out, ']');
    out.push(',');
}

fn put_row(out: &mut String, h: &Home, may: May, place: Place, at: usize, row: &Row) {
    let Done { does, needs, question } = does::done(h, place, at, row);
    out.push('{');
    let _ = write!(out, "\"id\":{},", row.id);
    pair(out, "label", row.label.as_deref().unwrap_or(""));
    for (name, text) in [("help", &row.help), ("state", &row.state)] {
        if !text.is_empty() {
            pair(out, name, text);
        }
    }
    pair(out, "value", &row.value);
    if let Some(from) = link_from(h, place, at, row) {
        pair(out, "from", from);
    }
    put_look(out, row.color, row.part);
    if let Some(bars) = row.bars {
        let _ = write!(out, "\"bars\":{bars},");
    }
    // who may do it without gets no question for the password. Each change of a guest brings it, also the one after it
    let may = if h.is_guest { May::Change } else { may.max(May::Change) };
    if needs > may {
        out.push_str("\"sure\":1,");
        // the page may keep it for a guest's next plain setting. For all else it is asked each time
        if h.is_guest && needs < May::Proven {
            out.push_str("\"once\":1,");
        }
    }
    if let Some(said) = question {
        pair(out, "ask", said);
    }
    match does {
        Does::Go(to) => pair(out, "go", &to),
        Does::Turn => {
            out.push_str("\"turn\":1,");
            if let Some(s) = row.slide {
                let _ = write!(out, "\"now\":{},\"min\":{},\"max\":{},\"step\":{},", s.now, s.min, s.max, s.step);
            }
            put_choices(out, &pages::choices(h, place, at, row));
        }
        Does::Press(word) => pair(out, "press", &word),
        Does::Type { secret, text: now, most, title } => {
            title.iter().for_each(|title| pair(out, "title", title));
            let _ = write!(out, "\"most\":{most},");
            pair(out, if secret { "secret" } else { "text" }, if secret { "" } else { &now });
        }
        Does::Nothing => {}
    }
    close(out, '}');
    out.push(',');
}

/// Where Settings begins
pub fn first(h: &Home) -> (Place, usize) {
    sections::of(h).first().map_or((Place::Status, 0), |(_, place, at)| (*place, *at))
}

/// As on the goggles: an address that somebody kept leads to no empty page
fn there(h: &Home, place: Place, at: usize) -> (Place, usize) {
    match place {
        Place::Current if h.draft.is_none() => (Place::New, 0),
        _ => {
            let to = sections::moved(h, &Nav { place, at, ..Nav::default() }).unwrap_or((place, at));
            crate::list::stands(h, to).map_or(to, |(spot, _)| spot)
        }
    }
}

/// It went on to a page that is not one of these: the browser opens it
pub fn show_moved(to: Place, said: &str) -> String {
    let mut out = String::from("{");
    pair(&mut out, "leave", &address(to, 0).unwrap_or_default());
    pair(&mut out, "said", said);
    close(&mut out, '}');
    out
}

/// The sections, and one page. `said`: why something was not done. `may`: of who asks
pub fn show(h: &Home, may: May, place: Place, at: usize, said: &str) -> String {
    let (place, at) = there(h, place, at);
    let mut out = String::from("{\"sections\":[");
    // on the goggles that is the first page, and Settings one of its tiles
    for (name, place, at) in [("My drones".into(), Place::Home, 0)].into_iter().chain(sections::of(h)) {
        out.push('{');
        pair(&mut out, "name", &name);
        pair(&mut out, "go", &address(place, at).unwrap_or_else(|| LOGS.into()));
        let dot = sections::dot(h, place, at);
        put_look(&mut out, dot, None);
        if let Some(sign) = dot.and_then(sections::sign) {
            pair(&mut out, "sign", sign);
        }
        close(&mut out, '}');
        out.push(',');
    }
    close(&mut out, ']');
    out.push(',');
    pair(&mut out, "here", &address(place, at).unwrap_or_default());
    if let Some(mark) = pages::mark(h, place, at) {
        pair(&mut out, "mark", &format!("{mark:x}"));
    }
    if place == Place::Status {
        put_board(&mut out, h);
    }
    let page = page(h, place, at);
    pair(&mut out, "title", &page.title);
    pair(&mut out, "note", &page.note);
    pair(&mut out, "said", &viewers::said(h, said));
    if place == Place::Picture {
        put_photo(&mut out, h);
    }
    // neither a receiver nor a drone locks a page: each row says what it needs
    if may >= May::Change || h.is_guest {
        out.push_str("\"beside\":true,");
    }
    out.push_str("\"rows\":[");
    page.rows.iter().for_each(|row| put_row(&mut out, h, may, place, at, row));
    close(&mut out, ']');
    out.push('}');
    out
}

/// A page that is a warning, with the word that its answer has to bring back
pub fn with_word(mut page: String, word: &str) -> String {
    page.pop();
    page.push(',');
    pair(&mut page, "word", word);
    close(&mut page, '}');
    page
}

// ---- the recordings ----

/// Escaped but for what stands for itself in a link (RFC 3986, 2.3) and the slashes
fn link(path: &Path) -> String {
    path.as_os_str().as_bytes().iter().fold(String::new(), |mut link, b| {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(b) {
            link.push(char::from(*b));
        } else {
            let _ = write!(link, "%{b:02X}");
        }
        link
    })
}

/// What can be taken of a recording: the video, and its sound next to it; or each file of a lossless one. Below the card's folder, as `Clip::name`
fn files(folder: &Path, clip: &Clip) -> Vec<PathBuf> {
    let base = clip.name.parent().unwrap_or(Path::new(""));
    let all = (1..=clip.parts.max(1)).map(|part| clip.file(folder, part));
    all.chain(recordings::beside(folder, clip)).filter_map(|file| Some(base.join(file.file_name()?))).collect()
}

/// Why no browser can play it. `None`: it may, the browser knows better
fn not_played(h: &Home, i: usize) -> Option<&'static str> {
    if h.card.clips[i].parts > 0 {
        return Some("Lossless: export as MP4 first");
    }
    h.card.movies.get(i).filter(|m| matches!(m.state, State::Broken | State::Recording)).map(|m| m.why())
}

fn put_clip(out: &mut String, h: &Home, g: &Gallery, i: usize) {
    let clip = &h.card.clips[i];
    out.push('{');
    pair(out, "who", &gallery::who(h, i));
    pair(out, "time", &g.time(i));
    pair(out, "go", &address(Place::Clip, i).unwrap_or_default());
    pair(out, "about", &format!("{}. {}", clip.about(), clip.title()));
    pair(out, "size", &clip.size());
    if let Some((said, plays)) = gallery::length(h, i) {
        pair(out, if plays { "long" } else { "bad" }, &said);
    }
    if h.card.is_favourite(i) {
        out.push_str("\"favourite\":1,");
    }
    let picture = previews::file(h.card.previews, clip);
    if let Some(name) = picture.file_stem().filter(|_| picture.is_file()) {
        pair(out, "picture", &name.to_string_lossy());
    }
    if let Some(why) = not_played(h, i) {
        pair(out, "why", why);
    }
    out.push_str("\"files\":[");
    for file in files(h.card.folder, clip) {
        text(out, &link(&file));
        out.push(',');
    }
    close(out, ']');
    out.push('}');
    out.push(',');
}

/// Its row with the address for a Mac: the only place where the folder's name is said
const MAC: &str = "mac";

/// The shared folder, for the computer that has the page open: its name when it can be opened now, and what it does else.
/// The page makes the address itself, from the one that it was opened with
fn put_folder(out: &mut String, h: &Home) {
    let Some(s) = h.services.list.iter().find(|s| s.id == FOLDER) else {
        return;
    };
    let address = s.rows.iter().find(|r| s.is_on() && r.id == MAC).map(|r| &*r.value);
    let folder = address.and_then(|a| a.rsplit_once('/')).map_or("", |(_, folder)| folder);
    out.push_str("\"folder\":{");
    pair(out, "name", &s.name);
    pair(out, "share", folder);
    pair(out, "value", s.word());
    pair(out, "help", s.about());
    pair(out, "go", &pages::page_of(h, FOLDER).unwrap_or_default());
    close(out, '}');
    out.push(',');
}

/// The recordings as the gallery has them: its days, order and words. `more`: some lengths are still being read
/// `trouble`: what went wrong with getting the card
pub fn show_clips(h: &Home, may: May, trouble: &str, more: bool) -> String {
    let g = Gallery::new(h.card.clips, h.wall);
    let mut out = String::from("{");
    pair(&mut out, "note", &if h.card.clips.is_empty() { gallery::empty(h, trouble) } else { gallery::note(h) });
    put_folder(&mut out, h);
    // Auto-record stands above them, too: the row of Settings, and where it is to be pressed
    let (place, at) = RECORDINGS;
    pair(&mut out, "at", &address(place, at).unwrap_or_default());
    out.push_str("\"rows\":[");
    page(h, place, at).rows.iter().filter(|r| r.id == crate::group::RECORD).for_each(|row| put_row(&mut out, h, may, place, at, row));
    close(&mut out, ']');
    out.push(',');
    if may >= May::Change || h.is_guest {
        out.push_str("\"beside\":true,");
    }
    let _ = write!(out, "\"more\":{more},\"days\":[");
    for group in &g.groups {
        out.push('{');
        for (name, said) in [("month", &group.month), ("day", &group.day)] {
            if let Some(said) = said {
                pair(&mut out, name, said);
            }
        }
        out.push_str("\"clips\":[");
        group.clips.clone().for_each(|i| put_clip(&mut out, h, &g, i));
        close(&mut out, ']');
        out.push_str("},");
    }
    close(&mut out, ']');
    out.push('}');
    out
}

/// Each line: level, the goggles' time, who, text, and the time as it is in the file, UTC, for one that is saved.
/// `names`: of networks and drones, which stay on the goggles
pub fn show_log(sources: &[String], log: &LogView, who: &[String], lines: &[Line], names: &[String]) -> String {
    let mut out = String::from("{");
    let mut list = |name: &str, all: &mut dyn Iterator<Item = &String>| {
        let _ = write!(out, "\"{name}\":[");
        for one in all {
            text(&mut out, one);
            out.push(',');
        }
        close(&mut out, ']');
        out.push(',');
    };
    list("logs", &mut sources.iter());
    list("names", &mut who.iter());
    list("levels", &mut log_page::LEVELS.map(|l| log_page::shows(l).to_owned()).iter());
    list("all", &mut [log_page::ALL.to_owned()].iter());
    let _ = write!(out, "\"file\":{},\"lines\":[", log.file);
    for line in lines {
        let _ = write!(out, "[{},", line.level as i32);
        let (at, utc) = (here(&line.day, &line.time).join(" "), format!("{} {}", line.day, line.time));
        for part in [&*at, &*line.who, &*without_names(&line.text, names), &*utc] {
            text(&mut out, part.trim());
            out.push(',');
        }
        close(&mut out, ']');
        out.push(',');
    }
    close(&mut out, ']');
    out.push('}');
    out
}

/// Of the networks that the goggles know, their own hotspot's, and the drones'
pub fn known_names(h: &Home) -> Vec<String> {
    let network = h.services.list.iter().find(|s| s.id == NETWORK);
    let fields = network.iter().flat_map(|s| &s.fields).filter(|f| f.key.starts_with("ssid") || f.key == "name").map(|f| f.value.clone());
    let rows = network.iter().flat_map(|s| &s.rows).filter(|r| r.id.starts_with(JOINS));
    let rows = rows.filter_map(|r| Some(r.label.split_once("  ")?.1.to_owned()));
    let drones = h.fleet.crafts.iter().flat_map(|c| [c.name.clone(), c.id.clone()]);
    let mut all: Vec<_> = fields.chain(rows).chain(drones).map(|n| n.trim().to_owned()).filter(|n| is_hidden_name(n)).collect();
    // a name that is a part of another one comes after it
    all.sort_by_key(|n| std::cmp::Reverse(n.len()));
    all.dedup();
    all
}

/// As `Known` in tinkerglass's private-lines.ts: these would be missed everywhere, and are no secret
const COMMON: [&str; 8] = ["goggles", "tinkerglass", "dji", "analog", "hdzero", "fpvos", "raven", "none"];

fn is_hidden_name(name: &str) -> bool {
    let is_number = name.len() <= 3 && name.bytes().all(|b| b.is_ascii_digit());
    name.chars().count() > 1 && !is_number && !COMMON.iter().any(|c| c.eq_ignore_ascii_case(name))
}

/// Only whole words; from four letters on in capitals and small letters alike
fn without(line: &str, name: &str) -> String {
    let same = |s: &str| if name.chars().count() < 4 { s == name } else { s.eq_ignore_ascii_case(name) };
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    let mut out = String::new();
    let mut rest = line;
    while let Some(c) = rest.chars().next() {
        let found = rest.get(..name.len()).is_some_and(same) && !is_word(out.chars().next_back()) && !is_word(rest[name.len()..].chars().next());
        let step = if found { name.len() } else { c.len_utf8() };
        out.push_str(if found { HIDDEN } else { &rest[..step] });
        rest = &rest[step..];
    }
    out
}

const HIDDEN: &str = "[…]";
/// A serial number has more letters than this, and digits among them
const SERIAL: usize = 10;

fn is_address(word: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit());
    let v4 = word.split('.').count() == 4 && word.split('.').all(digits);
    let hex = word.bytes().all(|b| b.is_ascii_hexdigit() || b == b':');
    // a time has two colons, and no more
    v4 || hex && (word.contains("::") || word.matches(':').count() > 2)
}

fn is_serial(word: &str) -> bool {
    let has = |is: fn(&u8) -> bool| word.as_bytes().iter().any(is);
    word.len() > SERIAL && word.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit()) && has(u8::is_ascii_uppercase) && has(u8::is_ascii_digit)
}

/// Behind these comes what is nobody's business
fn is_named(before: &str) -> bool {
    let before = before.to_ascii_lowercase();
    ["ssid=", "psk=", "password=", "serial=", "sn="].iter().any(|key| before.ends_with(key))
}

/// Without known names, addresses, passwords and serial numbers. What is saved as a file goes through the page's own filter, too
fn without_names(line: &str, names: &[String]) -> String {
    let line = names.iter().filter(|n| is_hidden_name(n)).fold(line.to_owned(), |line, name| without(&line, name));
    let mut out = String::new();
    let mut rest = &*line;
    while !rest.is_empty() {
        if is_named(&out) {
            let end = match rest.strip_prefix('"') {
                Some(quoted) => quoted.find('"').map_or(rest.len(), |i| i + 2),
                None => rest.find(|c: char| c.is_whitespace() || c == ',').unwrap_or(rest.len()),
            };
            out.push_str(HIDDEN);
            rest = &rest[end..];
            if rest.is_empty() {
                break;
            }
        }
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != ':').unwrap_or(rest.len());
        let (word, after) = rest.split_at(end);
        put_word(&mut out, word);
        let gap = after.chars().next().map_or(0, char::len_utf8);
        out.push_str(&after[..gap]);
        rest = &after[gap..];
    }
    out
}

fn put_word(out: &mut String, word: &str) {
    let bare = word.trim_end_matches(['.', ':']);
    let (host, port) = match bare.split_once(':') {
        Some((host, port)) if host.contains('.') => (host, port),
        _ => (bare, ""),
    };
    if is_address(host) || is_serial(host) {
        out.push_str(HIDDEN);
        if !port.is_empty() {
            let _ = write!(out, ":{port}");
        }
        out.push_str(&word[bare.len()..]);
    } else {
        out.push_str(word);
    }
}

mod does;
mod pages;
mod rights;
mod streaming;
mod viewers;
pub use pages::{above, address, is_of_a_drone, needs_screen};
pub use rights::{is_as_the_buttons, is_free_beside, settled, RECEIVES};
pub use streaming::{chosen, page_of as service_page};

#[cfg(test)]
mod beside_tests;
#[cfg(test)]
mod json_tests;
#[cfg(test)]
mod rights_tests;
#[cfg(test)]
mod tests;
