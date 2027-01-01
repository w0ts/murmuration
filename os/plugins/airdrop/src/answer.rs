//! What a request gets: a page, a download or a refusal.

use std::fs::File;
use std::io::{self, Read};
use std::net::IpAddr;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;

use crate::door::Entry;
use crate::http::{self, Parsed, Range, Request, OUT};
use crate::may::May;
use crate::page::{
    self, ABOUT, DRONE, FILES, FILM_PROGRAM, HOME_PROGRAM, ICONS_PROGRAM, LETTERS, LOGIN, LOGS,
    MAC_APP, MAC_APP_FILE, PHOTO_PROGRAM, PLAY, PLAY_PROGRAM, PRIVATE_PROGRAM, PROGRAM, RECORDINGS,
    SCREEN, SETTINGS, SMALL, VIDEO_PROGRAM,
};
use crate::public::{
    self, Card, SHARE_PROGRAM, STREAMING, STREAMING_PROGRAM, WATCH, WATCH_PROGRAM,
};
use crate::{date, path, theme};
use plugin_share::rules::Picture;

/// When a refused download may ask again.
const RETRY_AFTER_S: u32 = 5;
/// Read and sent in one turn, so that other browsers, a recording and the end wait no longer than this takes.
const PIECE: usize = 128 * 1024;
const NAME_MAX: usize = 127;
const TEXT: &str = "text/plain; charset=utf-8";
const HTML: &str = "text/html; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";
/// Only our own program runs in a page, and no other site shows one inside its own.
const POLICY: &str = "Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; script-src 'self'; \
    font-src 'self'; img-src 'self'; media-src 'self' blob:; \
    connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\nX-Frame-Options: DENY\r\n";
const LOGIN_HELP: &str = "User name and password: Settings, General, Device";
const ASK: &str = "WWW-Authenticate: Basic realm=\"Goggles\", charset=\"UTF-8\"\r\n";

/// Home's small pictures of the recordings, below `/` of the goggles.
const PICTURES: &str = "data/tinkerglass/data/home/previews";
/// And its photos of the drones.
const PHOTOS: &str = "data/tinkerglass/data/home/pictures";
const LOSSLESS: &str = "OpenOFDM";
const BESIDE: &[u8] = b"OpenOFDM/";
/// More than the largest small picture has.
const SMALL_MAX: u64 = 256 * 1024;

/// What is left to send.
pub struct Answer {
    pub bytes: Vec<u8>,
    pub sent: usize,
    /// It follows the bytes.
    pub download: Option<Download>,
    /// For the log.
    pub note: Option<String>,
}

pub struct Download {
    /// On the card, which is to be free for its computer when it goes. The app is not.
    is_on_card: bool,
    file: File,
    at: u64,
    left: u64,
}

pub struct Site<'a> {
    /// The goggles'.
    pub name: &'a str,
    pub addresses: &'a [String],
    pub folder: &'a Path,
    /// `/` of the goggles.
    pub root: &'a Path,
    /// The browser's address, for the log.
    pub peer: IpAddr,
    /// See [`crate::home`].
    pub token: &'a str,
    /// Whether the page "Screen" gets the buttons.
    pub remote: bool,
    /// It is on the USB cable.
    pub over_cable: bool,
    /// The pictures of the page for watching.
    pub cards: Vec<Card>,
    /// It has logged in, so it can log out.
    pub has_login: bool,
    /// It is in a trusted network, and has not: the tabs have a way to do that.
    pub is_guest: bool,
    /// There is a choice between the whole view and the feed.
    pub feed: bool,
    /// The Mac app, packed. It may be missing.
    pub app: &'a Path,
    /// As for the recordings, but for the card.
    pub around: &'a May,
}

impl Answer {
    /// `card`: whether it may be read now.
    pub fn new(request: &Request, site: &Site, card: &May) -> Self {
        let head = request.head;
        let page = |page: Vec<u8>| {
            let page = if site.is_guest {
                page::with_login(&page)
            } else {
                page
            };
            whole(head, "200 OK", POLICY, HTML, page)
        };
        if request.path == SCREEN.as_bytes() {
            return page(page::screen(site.name, site.token, site.remote, site.feed));
        }
        if request.path == STREAMING.as_bytes() {
            return page(public::streaming(site.name, site.token, site.has_login));
        }
        if request.path == WATCH.as_bytes() {
            return page(public::private(site.name, &site.cards, site.has_login));
        }
        if let Some((watch, _)) = public::watched(&request.path).filter(|(_, is_film)| !is_film) {
            return page(public::watch(watch, true, false));
        }
        if let Some(path) = [RECORDINGS, SETTINGS, LOGS]
            .into_iter()
            .find(|p| p.as_bytes() == request.path)
        {
            return page(page::home(
                site.name,
                site.addresses,
                path,
                site.token,
                site.over_cable,
            ));
        }
        if request.path == MAC_APP.as_bytes() {
            let size = std::fs::metadata(site.app).ok().filter(|m| m.is_file());
            return page(page::mac_app(site.name, size.map(|m| m.len())));
        }
        if request.path == MAC_APP_FILE.as_bytes() {
            return app(head, site.app, site.around);
        }
        if request.path == ABOUT.as_bytes() {
            let program = std::env::current_exe().ok();
            let version = program.and_then(|p| tg_plugin::version::of(&p));
            return page(page::about(
                site.name,
                version.as_deref(),
                page::SOURCE_ADDRESS,
            ));
        }
        let programs = [
            (PROGRAM, &include_bytes!("screen.js")[..]),
            (FILM_PROGRAM, include_bytes!("film.js")),
            (HOME_PROGRAM, include_bytes!("home.js")),
            (ICONS_PROGRAM, include_bytes!("icons.js")),
            (PHOTO_PROGRAM, include_bytes!("photo.js")),
            (PLAY_PROGRAM, include_bytes!("play.js")),
            (PRIVATE_PROGRAM, include_bytes!("private.js")),
            (SHARE_PROGRAM, include_bytes!("share.js")),
            (STREAMING_PROGRAM, include_bytes!("streaming.js")),
            (WATCH_PROGRAM, include_bytes!("public.js")),
            (VIDEO_PROGRAM, include_bytes!("video.js")),
        ];
        let is_it = |(path, _): &(&str, &[u8])| path.as_bytes() == request.path;
        if let Some((_, program)) = programs.into_iter().find(is_it) {
            return whole(head, "200 OK", "", SCRIPT, program.into());
        }
        if let Some(name) = request.path.strip_prefix(SMALL.as_bytes()) {
            return small(head, name, &site.root.join(PICTURES), theme::PICTURE.0);
        }
        if let Some(name) = request.path.strip_prefix(DRONE.as_bytes()) {
            if site.is_guest {
                return not_found(head);
            }
            return small(head, name, &site.root.join(PHOTOS), theme::CRAFT.0);
        }
        let (file, plays) = match request.path.strip_prefix(PLAY.as_bytes()) {
            Some(file) => (file, true),
            None => match request.path.strip_prefix(FILES.as_bytes()) {
                Some(file) => (file, false),
                None => return not_found(head),
            },
        };
        // Home's name for the folder of the lossless ones, which is next to the served one
        let (folder, file) = match file.strip_prefix(BESIDE) {
            Some(file) => (site.folder.with_file_name(LOSSLESS), file),
            None => (site.folder.to_owned(), file),
        };
        match path::open_folder(&folder) {
            Some(folder) => download(request, file, plays, &folder, site, card),
            None => not_found(head),
        }
    }

    /// Whether it is a recording's or the app's.
    pub fn is_download(&self) -> bool {
        self.download.is_some()
    }

    /// Whether it is a recording's.
    pub fn is_from_card(&self) -> bool {
        self.download.as_ref().is_some_and(|d| d.is_on_card)
    }

    /// The next piece of the download into `bytes`. False: that was all.
    pub fn next_piece(&mut self) -> io::Result<bool> {
        let Some(download) = self.download.as_mut().filter(|d| d.left > 0) else {
            return Ok(false);
        };
        let want = usize::try_from(download.left).unwrap_or(PIECE).min(PIECE);
        self.bytes.resize(want, 0);
        let got = download.file.read_at(&mut self.bytes, download.at)?;
        if got == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the file is shorter than it was",
            ));
        }
        self.bytes.truncate(got);
        self.sent = 0;
        download.at += got as u64;
        download.left -= got as u64;
        Ok(true)
    }
}

/// To what is not a request that we answer.
pub fn bad(parsed: &Parsed) -> Answer {
    let (status, more, why) = match parsed {
        Parsed::OtherMethod => (
            "405 Method Not Allowed",
            "Allow: GET, HEAD\r\n",
            "Only GET and HEAD\n",
        ),
        Parsed::TooLarge => (
            "431 Request Header Fields Too Large",
            "",
            "Request too large\n",
        ),
        Parsed::Bad | Parsed::More | Parsed::Request(_) => ("400 Bad Request", "", "Bad request\n"),
    };
    text(false, status, more, why)
}

/// To who typed the cable's name: the page is at this number, which may have a port. Nothing of the request is in it.
pub fn leads(head: bool, number: &str) -> Answer {
    text(
        head,
        "302 Found",
        &format!("Location: http://{number}/\r\n"),
        "",
    )
}

/// To who may not come in. `to`: where the login page asks again.
pub fn closed(head: bool, entry: &Entry, to: &str) -> Answer {
    match entry {
        Entry::Foreign => text(
            head,
            "403 Forbidden",
            "",
            "Wrong address. See goggles: Settings, Streaming, Web page\n",
        ),
        Entry::Wait(seconds) => login(
            head,
            "429 Too Many Requests",
            &format!("Retry-After: {seconds}\r\n"),
            &format!("Wrong user name or password. Retry in {seconds} s"),
            to,
        ),
        Entry::Ask | Entry::Wrong { .. } | Entry::In | Entry::Free => {
            login(head, "401 Unauthorized", ASK, LOGIN_HELP, to)
        }
    }
}

fn login(head: bool, status: &str, more: &str, why: &str, to: &str) -> Answer {
    whole(
        head,
        status,
        &format!("{more}{POLICY}"),
        HTML,
        page::login(why, to),
    )
}

/// The page for visitors, or its program. `None`: something else is asked for.
pub fn visitor(request: &Request) -> Option<Answer> {
    let head = request.head;
    if request.path == RECORDINGS.as_bytes() {
        return Some(whole(head, "200 OK", POLICY, HTML, page::video()));
    }
    // browsers ask for it by themselves, and are not to open their login for it
    if request.path == b"/favicon.ico" {
        return Some(not_found(head));
    }
    let program = || include_bytes!("video.js").into();
    (request.path == VIDEO_PROGRAM.as_bytes()).then(|| whole(head, "200 OK", "", SCRIPT, program()))
}

/// For everybody while a picture is open: the first page, the page of an open picture, and their programs. `open`: those pictures.
/// `small`: see [`public::watch`].
pub fn everybody(
    request: &Request,
    open: &[Picture],
    offered: &[Picture],
    small: bool,
) -> Option<Answer> {
    let (head, path) = (request.head, &request.path[..]);
    let page = |page| Some(whole(head, "200 OK", POLICY, HTML, page));
    if [RECORDINGS, WATCH].iter().any(|p| p.as_bytes() == path) {
        return page(public::first(offered));
    }
    if let Some((picture, false)) = public::watched(path) {
        return open
            .contains(&picture)
            .then(|| public::watch(picture, false, small))
            .and_then(page);
    }
    if path == b"/favicon.ico" {
        return Some(not_found(head));
    }
    let programs = [
        (FILM_PROGRAM, &include_bytes!("film.js")[..]),
        (VIDEO_PROGRAM, include_bytes!("video.js")),
        (ICONS_PROGRAM, include_bytes!("icons.js")),
        (SHARE_PROGRAM, include_bytes!("share.js")),
        (WATCH_PROGRAM, include_bytes!("public.js")),
    ];
    let (_, program) = programs.into_iter().find(|(p, _)| p.as_bytes() == path)?;
    Some(whole(head, "200 OK", "", SCRIPT, program.into()))
}

/// For Settings. `None`: there is none, or not for this one.
pub fn link(head: bool, link: Option<String>) -> Answer {
    match link {
        Some(link) => text(head, "200 OK", "", &link),
        None => not_found(head),
    }
}

pub fn wrong_link(head: bool) -> Answer {
    text(
        head,
        "403 Forbidden",
        "",
        "Wrong or old link. See goggles: Settings, Streaming\n",
    )
}

pub fn wait(head: bool, seconds: u64) -> Answer {
    let more = format!("Retry-After: {seconds}\r\n");
    text(
        head,
        "429 Too Many Requests",
        &more,
        &format!("Too many attempts. Wait {seconds} s\n"),
    )
}

/// What comes before the video as a file, which goes on until one of both ends it.
pub fn file_head() -> Answer {
    Answer {
        bytes: header("200 OK", "", "video/mp4", None),
        ..live_head()
    }
}

/// To who has just logged in: the pictures that it may see now. `is_shared`: there are some.
pub fn inside(head: bool, is_shared: bool) -> Answer {
    let to = if is_shared { WATCH } else { RECORDINGS };
    let more = format!("Location: {to}\r\n{}", cookie("", "; Max-Age=0"));
    text(head, "303 See Other", &more, "")
}

fn cookie(value: &str, more: &str) -> String {
    format!("Set-Cookie: {OUT}={value}; Path=/; HttpOnly; SameSite=Lax{more}\r\n")
}

/// From now on this browser's login does not count.
pub fn logged_out(head: bool) -> Answer {
    text(head, "200 OK", &cookie("1", ""), "")
}

/// It wants to log in again. The login that it still has is refused this once, and so the browser asks for it.
pub fn log_in_again(head: bool) -> Answer {
    let more = format!("{ASK}{}", cookie("2", ""));
    login(head, "401 Unauthorized", &more, LOGIN_HELP, LOGIN)
}

/// While it is logged out. Without the line that makes a browser ask for a login by itself.
pub fn stays_out(head: bool) -> Answer {
    login(head, "403 Forbidden", "", LOGIN_HELP, LOGIN)
}

/// Home's letters, also for the login page. `None`: something else is asked for.
pub fn letters(request: &Request) -> Option<Answer> {
    let (_, bytes) = LETTERS
        .iter()
        .find(|(path, _)| path.as_bytes() == request.path)?;
    Some(whole(
        request.head,
        "200 OK",
        "",
        "font/woff2",
        bytes.to_vec(),
    ))
}

/// `why`: words for the user.
pub fn busy(head: bool, why: &str) -> Answer {
    let later = format!("Retry-After: {RETRY_AFTER_S}\r\n");
    text(head, "503 Service Unavailable", &later, why)
}

/// What Home said, for our page's program.
pub fn said(json: Vec<u8>) -> Answer {
    whole(false, "200 OK", "", "application/json", json)
}

/// Our page's program shows it.
pub fn refused(why: &str) -> Answer {
    text(false, "409 Conflict", "", why)
}

/// What comes before the live picture, which goes on until one of both ends it.
pub fn live_head() -> Answer {
    Answer {
        bytes: header("200 OK", "", "application/octet-stream", None),
        sent: 0,
        download: None,
        note: None,
    }
}

/// Every answer ends the connection, and a browser is not to keep it. `more`: other lines, each with its end.
fn header(status: &str, more: &str, kind: &str, length: Option<u64>) -> Vec<u8> {
    let length = length.map_or(String::new(), |n| format!("Content-Length: {n}\r\n"));
    format!(
        "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\n{more}Content-Type: {kind}\r\n{length}\r\n"
    )
    .into_bytes()
}

fn whole(head: bool, status: &str, more: &str, kind: &str, body: Vec<u8>) -> Answer {
    let mut bytes = header(status, more, kind, Some(body.len() as u64));
    if !head {
        bytes.extend(body);
    }
    Answer {
        bytes,
        sent: 0,
        download: None,
        note: None,
    }
}

fn text(head: bool, status: &str, more: &str, body: &str) -> Answer {
    whole(head, status, more, TEXT, body.into())
}

/// `name`: as Home writes it, and nothing that leads to another file.
fn small(head: bool, name: &[u8], folder: &Path, most: i32) -> Answer {
    let is_ours = name.len() == 16 && name.iter().all(u8::is_ascii_hexdigit);
    let picture = || {
        let name = std::str::from_utf8(name).ok().filter(|_| is_ours)?;
        let path = folder.join(format!("{name}.tgp"));
        let mut bytes = vec![];
        File::open(path)
            .ok()?
            .take(SMALL_MAX)
            .read_to_end(&mut bytes)
            .ok()?;
        page::small(&bytes, most)
    };
    picture().map_or_else(
        || not_found(head),
        |jpeg| whole(head, "200 OK", "", "image/jpeg", jpeg),
    )
}

fn not_found(head: bool) -> Answer {
    text(head, "404 Not Found", "", "Not found\n")
}

/// It lies in the goggles' own memory: no card is needed for it, but it waits as the recordings do.
fn app(head: bool, path: &Path, around: &May) -> Answer {
    if let May::Not(why) = around {
        return busy(head, &format!("{}\n", page::paused(why)));
    }
    let open = || {
        let file = File::open(path).ok()?;
        let stat = file.metadata().ok().filter(|m| m.is_file())?;
        Some((file, stat.len()))
    };
    let Some((file, left)) = open() else {
        return not_found(head);
    };
    let name = attachment(MAC_APP_FILE.as_bytes());
    let download = Download {
        is_on_card: false,
        file,
        at: 0,
        left,
    };
    Answer {
        bytes: header("200 OK", &name, "application/zip", Some(left)),
        sent: 0,
        download: (!head).then_some(download),
        note: None,
    }
}

fn download(
    r: &Request,
    sent: &[u8],
    plays: bool,
    folder: &OwnedFd,
    site: &Site,
    card: &May,
) -> Answer {
    let Some(name) = path::decode(sent) else {
        return not_found(r.head);
    };
    let kind = if plays {
        played(&name)
    } else {
        Some("application/octet-stream")
    };
    let Some(kind) = kind else {
        return not_found(r.head);
    };
    if let May::Not(why) = card {
        return busy(r.head, &format!("{}\n", page::paused(why)));
    }
    let Some((file, stat)) =
        path::open_file(folder, &name).and_then(|f| f.metadata().ok().map(|m| (f, m)))
    else {
        return not_found(r.head);
    };
    let (size, changed) = (stat.size(), date::http(stat.mtime()));
    let same = r.if_range.is_empty() || r.if_range == changed.as_bytes();
    let range = if same {
        http::range(&r.range, size)
    } else {
        Range::Whole
    };
    let mut more = format!(
        "Accept-Ranges: bytes\r\n{}Last-Modified: {changed}\r\n",
        if plays {
            String::new()
        } else {
            attachment(&name)
        }
    );
    let (status, at, left) = match range {
        Range::Outside => {
            let more = format!("Content-Range: bytes */{size}\r\n");
            return text(
                r.head,
                "416 Range Not Satisfiable",
                &more,
                "The range is outside the file\n",
            );
        }
        Range::Whole => ("200 OK", 0, size),
        Range::Part(from, to) => {
            more += &format!("Content-Range: bytes {from}-{to}/{size}\r\n");
            ("206 Partial Content", from, to - from + 1)
        }
    };
    let bytes = header(status, &more, kind, Some(left));
    if r.head {
        return Answer {
            bytes,
            sent: 0,
            download: None,
            note: None,
        };
    }
    let note = format!(
        "GET {} {at}+{left}/{size} {}",
        String::from_utf8_lossy(&name),
        site.peer
    );
    Answer {
        bytes,
        sent: 0,
        download: Some(Download {
            is_on_card: true,
            file,
            at,
            left,
        }),
        note: Some(note),
    }
}

/// What the player is told that it is. `None`: nothing to play.
fn played(path: &[u8]) -> Option<&'static str> {
    let dot = path.iter().rposition(|b| *b == b'.')?;
    match path[dot + 1..].to_ascii_lowercase().as_slice() {
        b"mp4" => Some("video/mp4"),
        b"mov" => Some("video/quicktime"),
        b"wav" => Some("audio/wav"),
        _ => None,
    }
}

/// The name it is saved under, without what may not be in a header (RFC 6266, 4.1).
fn attachment(path: &[u8]) -> String {
    let name = path.rsplit(|b| *b == b'/').next().unwrap_or(path);
    let safe = |b: &u8| {
        if matches!(b, b' '..=b'~') && !b"\"\\".contains(b) {
            char::from(*b)
        } else {
            '_'
        }
    };
    let name: String = name.iter().take(NAME_MAX).map(safe).collect();
    format!("Content-Disposition: attachment; filename=\"{name}\"\r\n")
}
