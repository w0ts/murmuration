//! What a request gets: a page, a download or a refusal.

use std::fs::File;
use std::io::{self, Read};
use std::net::IpAddr;
use std::os::fd::OwnedFd;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;

use crate::door::Entry;
use crate::http::{self, Parsed, Range, Request};
use crate::may::May;
use crate::page::{
    self, ABOUT, FILES, FILM_PROGRAM, HOME_PROGRAM, ICONS_PROGRAM, LETTERS, LOGS, MAC_APP, PLAY,
    PLAY_PROGRAM, PRIVATE_PROGRAM, PROGRAM, RECORDINGS, SCREEN, SETTINGS, SMALL, VIDEO,
    VIDEO_PROGRAM,
};
use crate::{date, path};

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
const ASK: &str = "WWW-Authenticate: Basic realm=\"Goggles\", charset=\"UTF-8\"\r\n";

/// Home's small pictures of the recordings, below `/` of the goggles.
const PICTURES: &str = "data/tinkerglass/data/home/previews";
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
    /// There is a choice between the whole view and the feed.
    pub feed: bool,
}

impl Answer {
    /// `card`: whether it may be read now.
    pub fn new(request: &Request, site: &Site, card: &May) -> Self {
        let head = request.head;
        let page = |page| whole(head, "200 OK", POLICY, HTML, page);
        if request.path == SCREEN.as_bytes() {
            return page(page::screen(site.name, site.token, site.remote, site.feed));
        }
        if let Some(path) = [RECORDINGS, SETTINGS, LOGS]
            .into_iter()
            .find(|p| p.as_bytes() == request.path)
        {
            return page(page::home(site.name, site.addresses, path, site.token));
        }
        if request.path == MAC_APP.as_bytes() {
            return page(page::mac_app(site.name, page::MAC_APP_ADDRESS));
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
            (PLAY_PROGRAM, include_bytes!("play.js")),
            (PRIVATE_PROGRAM, include_bytes!("private.js")),
        ];
        let is_it = |(path, _): &(&str, &[u8])| path.as_bytes() == request.path;
        if let Some((_, program)) = programs.into_iter().find(is_it) {
            return whole(head, "200 OK", "", SCRIPT, program.into());
        }
        if let Some(name) = request.path.strip_prefix(SMALL.as_bytes()) {
            return small(head, name, site.root);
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

    /// Whether it is a recording's.
    pub fn is_download(&self) -> bool {
        self.download.is_some()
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

/// To who may not come in. `to`: where the login page asks again.
pub fn closed(head: bool, entry: &Entry, to: &str) -> Answer {
    match entry {
        Entry::Foreign => text(
            head,
            "403 Forbidden",
            "",
            "Wrong address. See goggles: Settings, Network, Web page\n",
        ),
        Entry::Wait(seconds) => login(
            head,
            "429 Too Many Requests",
            &format!("Retry-After: {seconds}\r\n"),
            &format!("Wrong user name or password. Retry in {seconds} s"),
            to,
        ),
        Entry::Ask | Entry::Wrong { .. } | Entry::In | Entry::Free => login(
            head,
            "401 Unauthorized",
            ASK,
            "User name and password: Settings, General, Device",
            to,
        ),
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
        return Some(whole(head, "200 OK", POLICY, HTML, page::video(false)));
    }
    // browsers ask for it by themselves, and are not to open their login for it
    if request.path == b"/favicon.ico" {
        return Some(not_found(head));
    }
    let program = || include_bytes!("video.js").into();
    (request.path == VIDEO_PROGRAM.as_bytes()).then(|| whole(head, "200 OK", "", SCRIPT, program()))
}

/// The same while the whole view is open to everybody.
pub fn open_visitor(request: &Request) -> Option<Answer> {
    let (head, path) = (request.head, &request.path[..]);
    if path == RECORDINGS.as_bytes() {
        return Some(whole(head, "200 OK", POLICY, HTML, page::video(true)));
    }
    if path == VIDEO.as_bytes() {
        return Some(busy(head, "No video"));
    }
    if path == FILM_PROGRAM.as_bytes() {
        return Some(whole(
            head,
            "200 OK",
            "",
            SCRIPT,
            include_bytes!("film.js").into(),
        ));
    }
    visitor(request)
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
        "Wrong or old link. See goggles: Settings, Network, Sharing\n",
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

/// To who has just logged in: the whole page.
pub fn inside(head: bool) -> Answer {
    let to = format!("Location: {RECORDINGS}\r\n");
    text(head, "303 See Other", &to, "")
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
fn small(head: bool, name: &[u8], root: &Path) -> Answer {
    let is_ours = name.len() == 16 && name.iter().all(u8::is_ascii_hexdigit);
    let picture = || {
        let name = std::str::from_utf8(name).ok().filter(|_| is_ours)?;
        let path = root.join(PICTURES).join(format!("{name}.tgp"));
        let mut bytes = vec![];
        File::open(path)
            .ok()?
            .take(SMALL_MAX)
            .read_to_end(&mut bytes)
            .ok()?;
        page::small(&bytes)
    };
    picture().map_or_else(
        || not_found(head),
        |jpeg| whole(head, "200 OK", "", "image/jpeg", jpeg),
    )
}

fn not_found(head: bool) -> Answer {
    text(head, "404 Not Found", "", "Not found\n")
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
        download: Some(Download { file, at, left }),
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
