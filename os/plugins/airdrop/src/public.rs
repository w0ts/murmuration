//! The pages of the shared video: the first page for who has no login, with a card for each picture that the user has opened to everybody;
//! the same for who is in, with every picture that is not off; the page that shows one picture; and "Streaming", with all the settings.
//! What is in a page is decided here, never in the browser.

use plugin_share::rules::Picture;
use plugin_share::{LIVE, LIVE_FEED};

use crate::page::{
    filled, head, END, FILM_PROGRAM, HEAD, ICONS_PROGRAM, LOGIN, RECORDINGS, VIDEO, VIDEO_PROGRAM,
};

/// The page for watching. Without a login it is the first page.
pub const WATCH: &str = "/watch";
pub const STREAMING: &str = "/streaming";
pub const STREAMING_PROGRAM: &str = "/streaming.js";
/// What the first page and "Streaming" share: whole addresses, copying them, and opening VLC.
pub const SHARE_PROGRAM: &str = "/share.js";
/// Of the pages with cards.
pub const WATCH_PROGRAM: &str = "/public.js";
/// Behind the path of a picture's page: the picture itself, see [`crate::watch`].
const STREAM: &str = "/film";

/// What the user calls it.
pub fn name(picture: Picture) -> &'static str {
    match picture {
        Picture::View => "Goggles view",
        Picture::Feed => "Drone view",
    }
}

/// Its page.
pub fn watch_path(picture: Picture) -> &'static str {
    match picture {
        Picture::View => "/watch/goggles-view",
        Picture::Feed => "/watch/drone-view",
    }
}

/// The file for players.
pub fn file_path(picture: Picture) -> &'static str {
    match picture {
        Picture::View => LIVE,
        Picture::Feed => LIVE_FEED,
    }
}

/// Which picture's page this is, and whether the picture itself is meant.
pub fn watched(path: &[u8]) -> Option<(Picture, bool)> {
    Picture::ALL.into_iter().find_map(|picture| {
        let rest = path.strip_prefix(watch_path(picture).as_bytes())?;
        match rest {
            b"" => Some((picture, false)),
            rest => (rest == STREAM.as_bytes()).then_some((picture, true)),
        }
    })
}

/// A row with an address. The program makes it whole and adds the buttons.
fn address(what: &str, help: &str, path: &str, vlc: bool) -> String {
    let opens = if vlc { " data-vlc" } else { "" };
    format!(
        "<div class=\"row\"><b>{what}</b><small>{help}</small><span class=\"side\"><span class=\"value\" data-address=\"{path}\"{opens}>{path}</span></span></div>\n"
    )
}

/// One picture on a page for watching.
pub struct Card {
    pub picture: Picture,
    /// `None`: on the public page, which says nothing of others.
    pub is_private: Option<bool>,
    /// For players: a path, with the secret word of a link when it needs one.
    pub file: String,
}

fn card(card: &Card) -> String {
    let (name, watch, file) = (name(card.picture), watch_path(card.picture), &card.file);
    let mark = match card.is_private {
        None => "",
        Some(true) => "<span class=\"mark private\">Private</span>",
        Some(false) => "<span class=\"mark\">Public</span>",
    };
    format!(
        "<section class=\"feed\"><h2>{name}</h2>{mark}<a class=\"button main\" href=\"{watch}\">Watch</a>\n{}{}{}</section>\n",
        address("Browser", "", watch, false),
        address("VLC", "", file, true),
        address("OBS", "Media Source, Local File off", file, false),
    )
}

/// All that somebody without a login sees. Nothing in it is about these goggles, nor that there is a picture that is not `open`. One that
/// is open and does not come now is not in it.
pub fn first(open: &[Picture]) -> Vec<u8> {
    let all = open.iter().map(|picture| Card {
        picture: *picture,
        is_private: None,
        file: file_path(*picture).into(),
    });
    let top = format!(
        "<header><h1>Murmuration</h1><a class=\"button\" href=\"{LOGIN}\">Log in</a></header>\n"
    );
    let page = watching(&top, "", &all.collect::<Vec<_>>(), "");
    [&filled(HEAD, "Goggles"), &*page, END].concat().into()
}

/// The same for who is in.
pub fn private(goggles: &str, all: &[Card], has_login: bool) -> Vec<u8> {
    let top = format!("<header><h1>Watch</h1>{}</header>\n", log_out(has_login));
    let page = watching(&top, " data-in", all, "<p class=\"dim\">No video</p>\n");
    [&*head(goggles, WATCH), page.as_bytes(), END.as_bytes()].concat()
}

/// `mark`: for the program. `none`: instead of cards.
fn watching(top: &str, mark: &str, all: &[Card], none: &str) -> String {
    let cards: String = if all.is_empty() {
        none.into()
    } else {
        all.iter().map(card).collect()
    };
    format!(
        "<main class=\"public\"{mark}><div id=\"cards\">{top}{cards}</div>\n\
         <script src=\"{ICONS_PROGRAM}\"></script>\n<script src=\"{SHARE_PROGRAM}\"></script>\n<script src=\"{WATCH_PROGRAM}\"></script>\n"
    )
}

fn log_out(has_login: bool) -> &'static str {
    if has_login {
        "<button id=\"out\">Log out</button>"
    } else {
        ""
    }
}

/// The page of one picture. `is_in`: with a login. `small`: visitors get a receiver's picture while there is no video.
pub fn watch(picture: Picture, is_in: bool, small: bool) -> Vec<u8> {
    let path = watch_path(picture);
    let small = if small {
        format!(" data-live=\"{VIDEO}\"")
    } else {
        String::new()
    };
    let (mark, back) = if is_in {
        (" data-in", WATCH)
    } else {
        ("", RECORDINGS)
    };
    let page = format!(
        "<main class=\"watch\" data-film=\"{path}{STREAM}\"{small}{mark}><p class=\"note\">No video</p>\n<canvas hidden></canvas>\n\
         <video muted playsinline disableremoteplayback hidden></video>\n\
         <a class=\"button\" id=\"in\" data-icon=\"left\" href=\"{back}\" title=\"Back\"></a>\n\
         <button id=\"full\" data-icon=\"full\" title=\"Full screen (F)\"></button>\n\
         <button id=\"again\" hidden>Watch</button>\n\
         <script src=\"{ICONS_PROGRAM}\"></script>\n<script src=\"{FILM_PROGRAM}\"></script>\n<script src=\"{VIDEO_PROGRAM}\"></script>\n"
    );
    [&filled(HEAD, name(picture)), &*page, END].concat().into()
}

/// `token`: without it nothing is answered.
pub fn streaming(goggles: &str, token: &str, has_login: bool) -> Vec<u8> {
    let content = format!(
        "<main><div id=\"streaming\" class=\"read\" data-token=\"{token}\"><header><h1>Streaming</h1>{}</header></div>\n\
         <script src=\"{ICONS_PROGRAM}\"></script>\n<script src=\"{SHARE_PROGRAM}\"></script>\n<script src=\"{STREAMING_PROGRAM}\"></script>\n",
        log_out(has_login)
    );
    [
        &*head(goggles, STREAMING),
        content.as_bytes(),
        END.as_bytes(),
    ]
    .concat()
}
