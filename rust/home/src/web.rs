//! Settings and Logs for the goggles' web page: the same pages, rows and presses as here, as data. The browser names a row and what it
//! showed; what a press on it would do decides whether it may. Every section and row of Home is there, in Home's order and words, without
//! a list of them here or in the page: what Home gets, the browser gets. What may not be done from there says so.
//!
//! Never from there: starting or stopping a receiver, a program or the goggles, and deleting. Nothing at all with a drone about.

use std::fmt::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use home_ui::Key;

use crate::clips::Clip;
use crate::days::here;
use crate::gallery::{self, Gallery};
use crate::home::{Home, LogView, Nav, Place, Typed, Wish};
use crate::logs::{Level, Line};
use crate::movie::State;
use crate::remote::Said;
use crate::rows::{Page, Row};
use crate::services::{Service, BROWSER, FOLDER, NETWORK, SHARE};
use crate::settings::has_drone;
use crate::{board, log_page, previews, receiver_pages, recordings, sections};

/// Not for a browser. Logs has a page of its own there, with its lines cleaned; the recordings, too, and a press there deletes at once.
/// The radios' keys are made on the goggles, and leave them only through the user's hands. A background is chosen by how it looks there:
/// here its row turns. A drone is added on the goggles
const CLOSED: [Place; 10] =
    [Place::Add, Place::Current, Place::Logs, Place::Log, Place::Clip, Place::ClipDelete, Place::Radio, Place::RadioDelete, Place::RadioKey, Place::Background];
/// Where Logs is there
const LOGS: &str = "/logs";
/// Said of a row that does something, but not from a browser
const NOT_HERE: &str = "On goggles only";
/// With one of them off or changed the page may be gone, or others see the picture
const HOLDS: [&str; 4] = [NETWORK, BROWSER, "firewall", SHARE];
/// They work with a drone or its remote control: to be read only
const DRONES: [&str; 2] = ["betaflight", "backpack"];
/// Of Network's rows, those that are for pressing
const JOINS: &str = "use-";
const MOVES: [(&str, &str); 2] = [("up", "Move"), ("down", "Move")];
/// The hotspot's own password has a row there
const HOTSPOT_PASSWORD: &str = "password";
/// Of Sharing: the links that open the video, of the whole view and of the feed, and where the web server has them for who has logged in
pub const LINKS: [(&str, &str); 2] = [("link", "/live/link"), ("link-feed", "/live/link-feed")];
/// And the rows for others
const NEW_LINKS: [&str; 2] = ["new", "new-feed"];
const KEYS: [(&str, Key); 3] = [("left", Key::Left), ("right", Key::Right), ("ok", Key::Ok)];
const CHANGED: &str = "Changed meanwhile. Try again";

/// How far a request may go
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum May {
    Read,
    Change,
    /// And the password was given once more
    Sure,
}

/// What the browser wants. `May` is the web server's word, not the browser's
#[derive(Debug, PartialEq, Eq)]
pub struct Request<'t> {
    pub may: May,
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
    },
    Type {
        place: Place,
        at: usize,
        seen: Seen<'t>,
        text: &'t str,
    },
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
    Keys(Said),
}

/// The row as the browser had it: rows come and go, and nothing else may be meant
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen<'t> {
    id: i32,
    label: &'t str,
    value: &'t str,
}

/// "All receivers" was there: an address that somebody kept still leads to its setting
const ALL_RECEIVERS: i32 = 41;
/// And "My drones", which is on Home
const MY_DRONES: i32 = Place::New as i32;

/// Any page of rows, by its number: one that Home gets is there, too
fn place_of(number: &str) -> Option<Place> {
    let number = match number.parse().ok()? {
        ALL_RECEIVERS => Place::Receivers as i32,
        MY_DRONES => Place::Status as i32,
        number => number,
    };
    Place::list(number).filter(|p| !CLOSED.contains(p))
}

/// The page's address. `None`: a browser does not get it
fn address(place: Place, at: usize) -> Option<String> {
    let is_open = Place::list(place as i32).is_some() && !CLOSED.contains(&place);
    is_open.then(|| format!("{}/{at}", place as i32))
}

/// One word or text in each line
pub fn parse(text: &str) -> Option<Request<'_>> {
    let mut lines = text.split('\n');
    let mut next = || lines.next();
    let may = match next()? {
        "read" => May::Read,
        "change" => May::Change,
        "sure" => May::Sure,
        _ => return None,
    };
    let what = next()?;
    if what == "log" {
        let file = next()?.parse().ok()?;
        let level = match next()? {
            "0" => Level::Info,
            "1" => Level::Warning,
            "2" => Level::Error,
            _ => return None,
        };
        return Some(Request { may, what: What::Log(LogView { file, level, who: next()?.into() }) });
    }
    if what == "keys" {
        let said = crate::remote::parse(&mut next)?;
        return next().is_none().then_some(Request { may, what: What::Keys(said) });
    }
    if what == "clips" {
        return next().is_none().then_some(Request { may, what: What::Clips });
    }
    if what == "first" {
        return next().is_none().then_some(Request { may, what: What::Page(None) });
    }
    let (place, at) = (place_of(next()?)?, next()?.parse().ok()?);
    if what == "page" {
        return Some(Request { may, what: What::Page(Some((place, at))) });
    }
    let seen = Seen { id: next()?.parse().ok()?, label: next()?, value: next()? };
    let what = match what {
        "type" => What::Type { place, at, seen, text: next()? },
        "slide" => What::Slide { place, at, seen, to: next()?.parse().ok()? },
        key => What::Press { place, at, seen, key: KEYS.iter().find(|(name, _)| *name == key)?.1 },
    };
    // a text with a line end in it is none of ours
    next().is_none().then_some(Request { may, what })
}

fn nav(place: Place, at: usize) -> Nav {
    Nav { place, at, ..Nav::default() }
}

fn service<'a>(h: &'a Home, place: Place, at: usize) -> Option<&'a Service> {
    h.services.list.get(at).filter(|_| place == Place::Service)
}

fn of_drone(h: &Home, place: Place, at: usize) -> bool {
    service(h, place, at).is_some_and(|s| DRONES.contains(&&*s.id))
}

/// Whether a press may do this from a browser
fn is_allowed(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    let of_drone = of_drone(h, place, at);
    match wish {
        Wish::Set(..) | Wish::KeepOsd(_) | Wish::Tones(_) | Wish::OwnLook(_) => true,
        // on every other page it is about a drone: the one that was last opened on the goggles, and no link leads there
        Wish::Keep(_) => matches!(place, Place::Receivers | Place::Part | Place::Controls),
        Wish::Type { typed, .. } => !matches!(typed, Typed::Name | Typed::RadioName) && !of_drone,
        Wish::Ask { what: "press", a, .. } => service(h, place, at).is_some_and(|s| match &*s.id {
            NETWORK => a.starts_with(JOINS) || MOVES.iter().any(|(id, _)| id == a),
            id => id == SHARE && NEW_LINKS.contains(&&**a),
        }),
        Wish::Ask { .. } => !of_drone,
        _ => false,
    }
}

/// It can end the connection to the browser, or lets others in
fn needs_password(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    match wish {
        Wish::Type { typed: Typed::Goggles | Typed::User | Typed::Password, .. } => true,
        Wish::Ask { .. } | Wish::Type { typed: Typed::Service, .. } => service(h, place, at).is_some_and(|s| HOLDS.contains(&&*s.id)),
        _ => false,
    }
}

/// The page may do it, and without the password: the buttons from there may, too
pub(crate) fn is_free(h: &Home, place: Place, at: usize, wish: &Wish) -> bool {
    is_allowed(h, place, at, wish) && !needs_password(h, place, at, wish)
}

#[derive(Debug, PartialEq, Eq)]
enum Does {
    /// To be read
    Nothing,
    /// Only on the goggles
    NotHere,
    Go(String),
    /// Left and Right
    Turn,
    /// One button, with this on it
    Press(&'static str),
    Type {
        secret: bool,
        text: String,
        most: usize,
    },
}

fn button(wishes: &[Wish]) -> &'static str {
    match wishes {
        [Wish::Ask { what: "press", a, .. }] if NEW_LINKS.contains(&&**a) => "Create",
        [Wish::Ask { what: "press", a, .. }] => MOVES.iter().find(|(id, _)| id == a).map_or("Join", |(_, word)| word),
        _ => "Select",
    }
}

/// What the row does here, and whether the password is asked for before
fn does(h: &Home, place: Place, at: usize, row: &Row) -> (Does, bool) {
    let press = |key| crate::list::press(h, &nav(place, at), row.id, key);
    let wishes = [Key::Ok, Key::Right, Key::Left].map(press);
    let sure = wishes.iter().flatten().any(|w| needs_password(h, place, at, w));
    let is_fine = |all: &Vec<Wish>| !all.is_empty() && all.iter().all(|w| is_allowed(h, place, at, w));
    let what = match &wishes[0][..] {
        [Wish::Enter(Place::Background, _)] if wishes[1..].iter().all(is_fine) => Does::Turn,
        [Wish::Enter(to, at)] => address(*to, *at).map_or(Does::NotHere, Does::Go),
        [Wish::Go(to, _)] => address(*to, 0).map_or(Does::NotHere, Does::Go),
        [Wish::OpenPart(i)] => address(Place::Part, *i).map_or(Does::NotHere, Does::Go),
        [Wish::Service(id)] => page_of(h, id).map_or(Does::NotHere, Does::Go),
        [Wish::OpenLog { .. }] => Does::Go(LOGS.into()),
        [w @ Wish::Type { text, most, typed, key, .. }] if is_allowed(h, place, at, w) => Does::Type {
            secret: *typed == Typed::Password || is_secret(h, place, at, key),
            text: if *typed == Typed::User { String::new() } else { text.clone() },
            most: *most,
        },
        _ if row.turns && wishes.iter().any(is_fine) => Does::Turn,
        ok if is_fine(&wishes[0]) => Does::Press(button(ok)),
        _ if wishes.iter().all(Vec::is_empty) => Does::Nothing,
        // a service does not tell which of its rows only say something: the joystick can press them all
        [Wish::Ask { what: "press", .. }] if !of_drone(h, place, at) && !row.value.is_empty() => Does::Nothing,
        _ => Does::NotHere,
    };
    (what, sure)
}

/// Of a service, or of the part that it was
fn page_of(h: &Home, id: &str) -> Option<String> {
    let service = h.services.list.iter().position(|s| s.id == id).map(|i| (Place::Service, i));
    let (place, at) = service.or_else(|| Some((Place::Part, h.parts.place(id)?)))?;
    address(place, at)
}

fn is_secret(h: &Home, place: Place, at: usize, key: &str) -> bool {
    let fields = match place {
        Place::Service => h.services.list.get(at).map(|s| &s.fields),
        Place::Part => h.parts.list.get(at).map(|p| &p.fields),
        _ => None,
    };
    // whoever is not known is kept as if it were one
    fields.and_then(|f| crate::field::find(f, key)).is_some_and(|f| f.kind == crate::field::Kind::Secret)
}

/// The page with what may leave the goggles. A password and the user name are only "Set": over the cable and in a trusted network nobody
/// has to know them. Status has lines of the logs
fn page<'a>(h: &'a Home, place: Place, at: usize) -> Page<'a> {
    let mut page = crate::list::page(h, &nav(place, at));
    let is_secret = |id: &str, row: &str| (id == NETWORK && row == HOTSPOT_PASSWORD) || (id == SHARE && LINKS.iter().any(|(link, _)| *link == row));
    if let Some(s) = service(h, place, at) {
        let secret = |value: &str| s.rows.iter().any(|r| is_secret(&s.id, &r.id) && !r.value.is_empty() && r.value == value);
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
    page
}

/// What a request does. `Err`: why not, for the user
pub fn wishes(h: &Home, may: May, place: Place, at: usize, seen: Seen, key: Key) -> Result<Vec<Wish>, &'static str> {
    if may == May::Read {
        return Err("Not now");
    }
    let page = page(h, place, at);
    let is_it = |r: &&Row| r.id == seen.id && r.label.as_deref().unwrap_or("") == seen.label && r.value == seen.value;
    page.rows.iter().find(is_it).ok_or(CHANGED)?;
    let all = crate::list::press(h, &nav(place, at), seen.id, key);
    if all.is_empty() || !all.iter().all(|w| is_allowed(h, place, at, w)) {
        return Err(NOT_HERE);
    }
    if may < May::Sure && all.iter().any(|w| needs_password(h, place, at, w)) {
        return Err("Password required");
    }
    Ok(all)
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
        [Wish::Tones(_) | Wish::OwnLook(_), ..] if place == Place::Part => all = receiver_pages::slide_to(h, at, seen.id, to),
        _ => return Err(NOT_HERE),
    }
    Ok(all)
}

/// A text for a row that takes one: which, and what it is for
pub fn typed(h: &Home, may: May, place: Place, at: usize, seen: Seen, text: &str) -> Result<(Typed, String), &'static str> {
    match &wishes(h, may, place, at, seen, Key::Ok)?[..] {
        [Wish::Type { key, most, typed, .. }] if text.len() <= *most && !text.chars().any(char::is_control) => Ok((*typed, key.clone())),
        [Wish::Type { .. }] => Err("Too long, or invalid character"),
        _ => Err(NOT_HERE),
    }
}

// ---- what the browser gets ----

/// `why` no button counts now. Empty: they do. `is_late`: the click was meant for the page before
pub fn show_keys(why: &str, is_late: bool) -> String {
    let mut out = String::from("{");
    pair(&mut out, "off", why);
    if is_late {
        out.push_str("\"late\":true,");
    }
    close(&mut out, '}');
    out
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
    match &crate::list::press(h, &nav(place, at), row.id, Key::Ok)[..] {
        [Wish::Ask { what: "press", a, .. }] => LINKS.iter().find(|(id, _)| id == a).map(|(_, from)| *from),
        _ => None,
    }
}

fn put_row(out: &mut String, h: &Home, place: Place, at: usize, row: &Row) {
    let (does, sure) = does(h, place, at, row);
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
    if sure {
        out.push_str("\"sure\":1,");
    }
    match does {
        Does::Go(to) => pair(out, "go", &to),
        Does::Turn => {
            out.push_str("\"turn\":1,");
            if let Some(s) = row.slide {
                let _ = write!(out, "\"now\":{},\"min\":{},\"max\":{},\"step\":{},", s.now, s.min, s.max, s.step);
            }
        }
        Does::Press(word) => pair(out, "press", word),
        Does::Type { secret, text: now, most } => {
            let _ = write!(out, "\"most\":{most},");
            pair(out, if secret { "secret" } else { "text" }, if secret { "" } else { &now });
        }
        Does::NotHere => pair(out, "only", NOT_HERE),
        Does::Nothing => {}
    }
    close(out, '}');
    out.push(',');
}

/// Where Settings begins
pub fn first(h: &Home) -> (Place, usize) {
    sections::of(h).first().map_or((Place::Status, 0), |(_, place, at)| (*place, *at))
}

/// The sections, and one page. `said`: why something was not done
pub fn show(h: &Home, place: Place, at: usize, said: &str) -> String {
    // as on the goggles: an address that somebody kept leads to no empty page
    let is_gone = place == Place::Drone && !has_drone(&h.parts, &h.services);
    let (place, at) = if is_gone { (Place::Receivers, 0) } else { (place, at) };
    let mut out = String::from("{\"sections\":[");
    for (name, place, at) in sections::of(h) {
        out.push('{');
        pair(&mut out, "name", name);
        pair(&mut out, "go", &address(place, at).unwrap_or_else(|| LOGS.into()));
        put_look(&mut out, sections::dot(h, place), None);
        close(&mut out, '}');
        out.push(',');
    }
    close(&mut out, ']');
    out.push(',');
    pair(&mut out, "here", &address(place, at).unwrap_or_default());
    if place == Place::Status {
        put_board(&mut out, h);
    }
    let page = page(h, place, at);
    pair(&mut out, "title", &page.title);
    pair(&mut out, "note", &page.note);
    pair(&mut out, "said", said);
    out.push_str("\"rows\":[");
    page.rows.iter().for_each(|row| put_row(&mut out, h, place, at, row));
    close(&mut out, ']');
    out.push('}');
    out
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
    h.card.movies.get(i).filter(|m| m.state == State::Broken).map(|m| m.why())
}

fn put_clip(out: &mut String, h: &Home, g: &Gallery, i: usize) {
    let clip = &h.card.clips[i];
    out.push('{');
    pair(out, "who", &gallery::who(h, i));
    pair(out, "time", &g.time(i));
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
    pair(out, "go", &page_of(h, FOLDER).unwrap_or_default());
    close(out, '}');
    out.push(',');
}

/// The recordings as the gallery has them: its days, order and words. `more`: some lengths are still being read
/// `trouble`: what went wrong with getting the card
pub fn show_clips(h: &Home, trouble: &str, more: bool) -> String {
    let g = Gallery::new(h.card.clips, h.wall);
    let mut out = String::from("{");
    pair(&mut out, "note", &if h.card.clips.is_empty() { gallery::empty(h, trouble) } else { gallery::note(h) });
    put_folder(&mut out, h);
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

#[cfg(test)]
mod json_tests;
#[cfg(test)]
mod tests;
