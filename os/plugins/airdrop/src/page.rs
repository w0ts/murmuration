//! What the pages share. They look like Home: its colours, sizes and letters come from Home's own file. Nothing is loaded from anywhere
//! else.

use tg_panel::jpeg::Jpeg;

use crate::theme;

/// The recordings are below this path.
pub const FILES: &str = "/f/";
/// And their small pictures below this one.
pub const SMALL: &str = "/small/";
/// The drones' photos, for who has logged in or is on the cable.
pub const DRONE: &str = "/drone/";
/// The same files as [`FILES`], for the player in the page.
pub const PLAY: &str = "/play/";
pub const RECORDINGS: &str = "/";
pub const SCREEN: &str = "/screen";
pub const PROGRAM: &str = "/screen.js";
/// Its video, for browsers that can play it.
pub const FILM_PROGRAM: &str = "/film.js";
pub const SETTINGS: &str = "/settings";
pub const LOGS: &str = "/logs";
pub const MAC_APP: &str = "/mac-app";
/// The app itself. It lies beside our program, see [`crate::Places::app`].
pub const MAC_APP_FILE: &str = "/mac-app/Murmuration-Screen-Mirroring.zip";
/// What this is, and whose work.
pub const ABOUT: &str = "/about";
/// Where the source of this version is, which the AGPL asks for. Empty: it is not published, and the page says so.
pub const SOURCE_ADDRESS: &str = "https://github.com/w0ts/murmuration";
/// Of the recordings, the settings and the logs.
pub const HOME_PROGRAM: &str = "/home.js";
/// What takes private lines out of a log before it is saved: made from tinkerglass's filter by `private-js.mjs`.
pub const PRIVATE_PROGRAM: &str = "/private.js";
/// Makes a drone's photo of the user's.
pub const PHOTO_PROGRAM: &str = "/photo.js";
/// The first of each page: the others use it.
pub const ICONS_PROGRAM: &str = "/icons.js";
/// The player of the recordings.
pub const PLAY_PROGRAM: &str = "/play.js";
/// The picture itself, see [`crate::watch`].
pub const LIVE: &str = "/screen/live";
/// The same for a browser that can play the video, see [`crate::film`].
pub const FILM: &str = "/screen/film";
/// Only the receiver's picture, for the same browsers.
pub const FEED: &str = "/screen/feed";
/// For who has no login, see [`crate::serve::visit`]: a receiver's picture, its page's program, and the way in.
pub const VIDEO: &str = "/video/live";
pub const VIDEO_PROGRAM: &str = "/video.js";
/// The link for players as text, for Settings of who has logged in.
pub const LINK: &str = "/live/link";
pub const LINK_FEED: &str = "/live/link-feed";
pub const LOGIN: &str = "/login";
/// Our page's program asks for it.
pub const LOGOUT: &str = "/logout";
/// Home's letters. The login page has them, too: they are no secret.
pub const LETTERS: [(&str, &[u8]); 2] = [
    ("/regular.woff2", include_bytes!("regular.woff2")),
    ("/bold.woff2", include_bytes!("bold.woff2")),
];

pub(crate) const HEAD: &str = include_str!("head.html");
/// At the end of the tabs, over the picture.
const FULL: &str = "<button id=\"full\" data-icon=\"full\" title=\"Full screen (F)\"></button>";
/// The whole view, or only what the receiver gets.
const ONLY_FEED: &str =
    "<button id=\"feed\" data-icon=\"feed\" title=\"Drone view\" aria-pressed=\"false\"></button>";
const KEYS: &str =
    "<button id=\"keys\" data-icon=\"buttons\" title=\"Buttons (I)\" aria-expanded=\"false\"></button>";
/// The tabs are away on this page: they would lie over what is to be clicked. This opens and closes them.
const ARROW: &str =
    "<button id=\"arrow\" data-icon=\"down\" title=\"Tabs\" aria-expanded=\"false\"></button>";
/// Only on a phone that is held upright: whether the picture lies across it.
const TURN: &str = "<button id=\"turn\" data-icon=\"turn\" title=\"Rotate\" hidden></button>";
const PAD: &str = include_str!("pad.html");
/// With tinkerglass's, which toolya's terms ask for wherever a page has an About.
const NOTICE: &str = include_str!("../../../package/NOTICE");
/// Their names and notices stay, whatever the product is called.
const CREDITS: [(&str, &str); 10] = [
    ("tinkerglass", "Copyright 2026 Zuim"),
    (
        "Based on",
        "toolya — https://toolya.dev, natartos. Copyright 2026 grom-labs",
    ),
    ("Web page", "Quintin"),
    ("Network", "dmitrii-galantsev"),
    ("Screen mirroring to PC", "rodrigoniebla-cyber"),
    ("Analog", "MacieGx, yi5, LAP87 and others"),
    ("fpvOS", "Benedikt Kleiner"),
    ("HDZero", "fpvdangy, yi5, earlynerd, Spacebug"),
    ("ELRS Backpack", "FLORIANSV35, LeoArs06"),
    ("Font", "Atkinson Hyperlegible, Braille Institute: OFL"),
];
/// The same on every page. Their pictures are Home's (rust/home/src/icons.rs), in its numbers; those that it has not are drawn like them.
const TABS: &str = include_str!("tabs.html");
/// One more for a guest. Its place, the eighth, is known to the style: the tabs need more room then.
const LOG_IN: &str = include_str!("log-in.html");
pub const END: &str = "</main></body></html>\n";
/// Of the small pictures' JPEG.
const QUALITY: u8 = 80;

/// Home's colours and sizes, as the pages' style names them.
fn look() -> String {
    let colors = [
        ("back", theme::BACK),
        ("tile", theme::TILE),
        ("lit", theme::LIT),
        ("edge", theme::EDGE),
        ("text", theme::TEXT),
        ("dim", theme::DIM),
        ("accent", theme::ACCENT),
        ("warn", theme::WARN),
        ("bad", theme::BAD),
    ];
    let sizes = [
        ("row", theme::ROW),
        ("gap", theme::GAP),
        ("radius", theme::RADIUS),
        ("pad", theme::PAD),
        ("picture", theme::PICTURE.0),
        ("apart", theme::APART),
        ("letters", theme::LETTERS),
        ("small", theme::SMALL),
        ("title", theme::TITLE),
    ];
    let colors = colors.map(|(name, c)| format!("--{name}:#{:06x};", c & 0xff_ffff));
    let sizes = sizes.map(|(name, n)| format!("--{name}:{n}px;"));
    let (w, h) = theme::PICTURE;
    format!("{}{}--shape:{w}/{h};", colors.concat(), sizes.concat())
}

pub(crate) fn filled(html: &str, name: &str) -> String {
    let name = String::from_utf8_lossy(&as_text(name.as_bytes())).into_owned();
    html.replace("@theme@", &look()).replace("@name@", &name)
}

/// The tabs, and all before them. `name`: the goggles'. `path`: of this page.
pub fn head(name: &str, path: &str) -> Vec<u8> {
    let link = format!("href=\"{path}\"");
    let tabs = TABS.replace(&link, &format!("{link} aria-current=\"page\""));
    [filled(HEAD, name), filled(&tabs, name)].concat().into()
}

/// The same page with the way to the login at the end of its tabs, if it has tabs.
pub fn with_login(page: &[u8]) -> Vec<u8> {
    String::from_utf8_lossy(page)
        .replacen("</nav>", &format!("{LOG_IN}</nav>"), 1)
        .into()
}

/// To who is not in: what the browser shows when its question for the login was closed. `to`: where it is asked again.
pub fn login(why: &str, to: &str) -> Vec<u8> {
    let page = format!(
        "<main class=\"login\"><p class=\"dim\">Murmuration</p><h1>Login</h1><p>{why}</p><p><a class=\"button\" href=\"{to}\">Log in</a></p>\n"
    );
    [&filled(HEAD, "Goggles"), &*page, END].concat().into()
}

/// All that a visitor sees who may see a receiver's picture. Nothing in it is about these goggles.
pub fn video() -> Vec<u8> {
    let page = format!(
        "<style>body:has(canvas){{cursor:default}}\
         #in{{position:fixed;z-index:1;top:calc(10px + var(--up));right:14px;opacity:.5}}#in:hover,#in:focus-visible{{opacity:1}}</style>\
         <main><p class=\"note\">No video</p>\n<canvas hidden></canvas>\n<a class=\"button\" id=\"in\" href=\"{LOGIN}\">Log in</a>\n\
         <script src=\"{VIDEO_PROGRAM}\"></script>\n"
    );
    [&filled(HEAD, "Goggles"), &*page, END].concat().into()
}

/// `remote`: this one may press the goggles' buttons. `token`: without it none is taken.
pub fn screen(name: &str, token: &str, remote: bool, feed: bool) -> Vec<u8> {
    let canvas = "<p class=\"note\" id=\"why\">Connecting</p>\n<p class=\"dim\" id=\"small\" hidden></p>\n\
        <canvas width=\"960\" height=\"540\"></canvas>\n<video muted playsinline disableremoteplayback hidden></video>\n";
    // to a guest the page says what is needed, and asks whether it still is
    let keys = if remote {
        KEYS.to_string()
    } else {
        KEYS.replace("<button", "<button hidden")
    };
    // the button only where there is something to choose
    let feed = if feed { ONLY_FEED } else { "" };
    let pad = PAD.replace("@token@", token);
    let program = format!(
        "{pad}<script src=\"{ICONS_PROGRAM}\"></script>\n<script src=\"{FILM_PROGRAM}\"></script>\n<script src=\"{PROGRAM}\"></script>\n"
    );
    [
        String::from_utf8_lossy(&head(name, SCREEN))
            .replace(
                "</nav></header>",
                &format!("</nav>{feed}{keys}{FULL}</header>{ARROW}{TURN}<main>"),
            )
            .as_bytes(),
        canvas.as_bytes(),
        program.as_bytes(),
        END.as_bytes(),
    ]
    .concat()
}

/// Recordings, Settings or Logs, as `path` says. `addresses`: where the page is, at the end. `token`: without it nothing is
/// answered. `over_cable`: only the page is there, no shared folder.
pub fn home(
    name: &str,
    addresses: &[String],
    path: &str,
    token: &str,
    over_cable: bool,
) -> Vec<u8> {
    let cable = if over_cable { " data-cable" } else { "" };
    let program = |path| format!("<script src=\"{path}\"></script>\n");
    let more = match path {
        RECORDINGS => program(PLAY_PROGRAM),
        SETTINGS => program(PHOTO_PROGRAM),
        _ => String::new(),
    };
    // long rows are hard to read
    let (sections, class) = if path == SETTINGS {
        (
            "<nav id=\"sections\" aria-label=\"Sections\"></nav>",
            " class=\"read\"",
        )
    } else {
        ("", "")
    };
    let at = addresses.join("<br>");
    let content = format!(
        "{sections}<main><div id=\"home\"{class}{cable} data-token=\"{token}\"></div>\n<p class=\"at\">{at}</p>\n<p class=\"at\"><a href=\"{ABOUT}\">About Murmuration</a></p>\n\
         <script src=\"{ICONS_PROGRAM}\"></script>\n{more}<script src=\"{HOME_PROGRAM}\"></script>\n"
    );
    [&*head(name, path), content.as_bytes(), END.as_bytes()].concat()
}

/// The app that shows a Mac's screen in the goggles. `size`: of its download, in bytes. `None`: this version has none.
pub fn mac_app(name: &str, size: Option<u64>) -> Vec<u8> {
    let download = match size {
        None => "<button disabled>Download</button> Not in this version".to_string(),
        Some(size) => {
            let tenths = size.div_ceil(100_000);
            let (whole, rest) = (tenths / 10, tenths % 10);
            format!("<a class=\"button\" href=\"{MAC_APP_FILE}\" download>Download</a> {whole}.{rest} MB")
        }
    };
    let row = |(what, how): (&str, &str)| {
        format!("<div class=\"row\"><b>{what}</b><small>{how}</small></div>\n")
    };
    let needs = [
        ("Required", "macOS 26 or later, Apple silicon"),
        ("USB", "adb (Android platform tools)"),
        ("License", "MIT, 2026 w0ts"),
    ];
    // it has no signature that Apple knows, and nobody is told otherwise
    let first = [
        (
            "Apple check",
            "None: not notarized. macOS blocks the first start",
        ),
        (
            "Permission",
            "System Settings, Privacy &amp; Security, Open Anyway",
        ),
        (
            "Screen Recording",
            "Permission required, again after each app update",
        ),
        (
            "Local Network",
            "Permission required for Wi-Fi mode, not for USB",
        ),
    ];
    let content = format!(
        "<main class=\"about\"><h1>Murmuration Screen Mirroring</h1><p>Mac screen to goggles, USB or Wi-Fi</p>\n<p>{download}</p>\n{}<h2>First start</h2>\n{}",
        needs.map(row).concat(),
        first.map(row).concat()
    );
    [&*head(name, MAC_APP), content.as_bytes(), END.as_bytes()].concat()
}

/// `version`: of the package that runs. `source`: where its source is.
pub fn about(name: &str, version: Option<&str>, source: &str) -> Vec<u8> {
    let row = |(what, who): (&str, &str)| {
        format!("<div class=\"row\"><b>{what}</b><small>{who}</small></div>\n")
    };
    let source = if source.is_empty() {
        "Not published yet".to_string()
    } else {
        format!("<a class=\"button\" href=\"{source}\" target=\"_blank\" rel=\"noopener noreferrer\">Source code</a>")
    };
    let ours = [
        ("Version", version.unwrap_or("Unknown")),
        ("Copyright", "2026 w0ts"),
        ("License", "AGPL-3.0 or later, no warranty"),
        ("Source code", &source),
    ];
    let content = format!(
        "<main class=\"about\"><h1>Murmuration</h1><p>Goggles system, built on tinkerglass. Not affiliated with DJI</p>\n\
         {}<h2>Credits</h2>\n{}<details><summary>Notices</summary><pre>{}</pre></details>\n",
        ours.map(row).concat(),
        CREDITS.map(row).concat(),
        String::from_utf8_lossy(&as_text(NOTICE.as_bytes()))
    );
    [&*head(name, ABOUT), content.as_bytes(), END.as_bytes()].concat()
}

/// Home's small picture of a recording, or its photo of a drone (rust/home/src/previews.rs: "TGP1", both sides, RGB565), as a browser
/// takes it. `most`: of each side.
pub fn small(bytes: &[u8], most: i32) -> Option<Vec<u8>> {
    let (head, body) = bytes.split_at_checked(8)?;
    let side = |at: usize| usize::from(u16::from_le_bytes([head[at], head[at + 1]]));
    let (wide, high) = (side(4), side(6));
    let most = usize::try_from(most).ok()?;
    if !head.starts_with(b"TGP1") || wide > most || high > most || body.len() != wide * high * 2 {
        return None;
    }
    // the colours are at half the size
    let (w, h) = (wide & !1, high & !1);
    if w == 0 || h == 0 {
        return None;
    }
    let pixel = |x: usize, y: usize| {
        let at = (y * wide + x) * 2;
        let p = u16::from_le_bytes([body[at], body[at + 1]]);
        [
            f32::from(p >> 11) * 255.0 / 31.0,
            f32::from(p >> 5 & 63) * 255.0 / 63.0,
            f32::from(p & 31) * 255.0 / 31.0,
        ]
    };
    // JFIF's colours; a cast stays within a byte
    let mut planes: Vec<u8> = (0..w * h)
        .map(|i| {
            let [r, g, b] = pixel(i % w, i / w);
            (0.299 * r + 0.587 * g + 0.114 * b + 0.5) as u8
        })
        .collect();
    for [red, green, blue] in [[-0.1687, -0.3313, 0.5], [0.5, -0.4187, -0.0813]] {
        planes.extend((0..w / 2 * (h / 2)).map(|i| {
            let [r, g, b] = pixel(i % (w / 2) * 2, i / (w / 2) * 2);
            (128.5 + red * r + green * g + blue * b) as u8
        }));
    }
    Some(Jpeg::new(QUALITY).file(&planes, w, h))
}

/// So that a browser takes it for text only.
pub fn as_text(name: &[u8]) -> Vec<u8> {
    let escape = |b: &u8| match b {
        b'&' => b"&amp;".to_vec(),
        b'<' => b"&lt;".to_vec(),
        b'>' => b"&gt;".to_vec(),
        b'"' => b"&quot;".to_vec(),
        b'\'' => b"&#39;".to_vec(),
        other => vec![*other],
    };
    name.iter().flat_map(escape).collect()
}

/// `why`: words of ours, without anything that HTML would read in another way.
pub fn paused(why: &str) -> String {
    format!("Downloads: {why}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_look_is_homes() {
        let page = String::from_utf8(head("A<b>", SETTINGS)).unwrap();
        assert!(page.contains(&format!("--back:#{:06x};", theme::BACK & 0xff_ffff)));
        assert!(page.contains("A&lt;b&gt;"));
        assert!(page.contains("<a href=\"/settings\" aria-current=\"page\" title=\"Settings\">"));
        for left in ["@theme@", "@name@", "prefers-color-scheme", "http"] {
            assert!(!page.contains(left), "{left}");
        }
        // every name that the style uses has a value
        for used in page.split("var(--").skip(1) {
            let name = used.split(')').next().unwrap();
            assert!(page.contains(&format!("--{name}:")), "{name}");
        }
    }

    #[test]
    fn the_addresses_are_at_the_end() {
        let all = ["mia.local", "192.168.1.7", "USB: goggles.local"].map(String::from);
        let page = String::from_utf8(home("Mia", &all, SETTINGS, "x", false)).unwrap();
        let there =
            "</div>\n<p class=\"at\">mia.local<br>192.168.1.7<br>USB: goggles.local</p>\n<p class=\"at\"><a href=\"/about\">About Murmuration</a></p>\n<script";
        assert!(page.contains(there) && !page.contains("Brol"));
        let page = String::from_utf8(home("Mia", &all[2..], SETTINGS, "x", false)).unwrap();
        assert!(page.contains("</div>\n<p class=\"at\">USB: goggles.local</p>\n"));
    }

    #[test]
    fn the_same_tabs_are_on_every_page() {
        let bar = |page: Vec<u8>| {
            let page = String::from_utf8(page).unwrap();
            let (from, to) = (page.find("<header").unwrap(), page.find("</nav>").unwrap());
            assert_eq!(page.matches("<main").count(), 1);
            assert!(page.find("</header>").unwrap() < page.find("<main").unwrap());
            let mine = " aria-current=\"page\"";
            assert_eq!(page[from..to].matches(mine).count(), 1);
            page[from..to].replace(mine, "")
        };
        let all = [RECORDINGS, SETTINGS, LOGS].map(|path| bar(home("Mia", &[], path, "x", false)));
        assert_eq!(bar(crate::public::streaming("Mia", "x", true)), all[0]);
        let screens = [true, false].map(|remote| bar(screen("Mia", "x", remote, false)));
        assert!(all.iter().chain(&screens).all(|b| *b == all[0]));
        assert_eq!(bar(mac_app("Mia", None)), all[0]);
        assert!(all[0].ends_with("<span data-name=\"Mac app\">Mac app</span></a>"));
    }

    #[test]
    fn every_tab_has_a_picture_and_its_word() {
        let page = String::from_utf8(with_login(&head("Mia", LOGS))).unwrap();
        let links: Vec<&str> = page.split("<a href=\"").skip(2).collect();
        assert_eq!(links.len(), 8);
        assert!(links[7].starts_with(&format!("{LOGIN}\"")));
        for link in links {
            let word = link.split("title=\"").nth(1).unwrap();
            let word = word.split('"').next().unwrap();
            // the word says it: a screen reader leaves the picture out
            assert_eq!(
                link.matches("<svg viewBox=\"-24 -24 48 48\" aria-hidden=\"true\">")
                    .count(),
                1,
                "{word}"
            );
            assert!(
                link.contains(&format!(
                    "</svg><span data-name=\"{word}\">{word}</span></a>"
                )),
                "{word}"
            );
        }
    }

    #[test]
    fn the_mac_app_is_offered_when_it_is_there() {
        let page = |size| String::from_utf8(mac_app("Mia", size)).unwrap();
        let (without, with) = (page(None), page(Some(713_766)));
        assert!(without.contains("<button disabled>Download</button> Not in this version"));
        assert!(!without.contains(MAC_APP_FILE));
        let link =
            "<a class=\"button\" href=\"/mac-app/Murmuration-Screen-Mirroring.zip\" download>Download</a> 0.8 MB";
        assert!(with.contains(link) && !with.contains("<button"));
        // what macOS does with it is said before it is loaded
        for page in [&without, &with] {
            assert!(page.contains("not notarized") && page.contains("Open Anyway"));
            assert!(!page.contains("http"));
        }
    }

    #[test]
    fn the_product_and_the_goggles_have_both_their_names() {
        let page = String::from_utf8(head("Mia", SETTINGS)).unwrap();
        assert!(page.contains("<title>Mia, Murmuration</title>"));
        assert!(page.contains("<a href=\"/about\">Murmuration</a><small>Mia</small>"));
        let login = String::from_utf8(login("x", "/")).unwrap();
        assert!(login.contains("<title>Goggles, Murmuration</title>"));
        assert!(login.contains("Murmuration</p><h1>Login</h1>"));
    }

    #[test]
    fn about_has_the_version_the_licence_and_everybody() {
        let page = |version, source| String::from_utf8(about("Mia", version, source)).unwrap();
        let now = page(Some("1.2-x"), "");
        for word in [
            "<b>Version</b><small>1.2-x</small>",
            "2026 w0ts",
            "AGPL-3.0 or later",
            "<b>Source code</b><small>Not published yet</small>",
            "<b>tinkerglass</b><small>Copyright 2026 Zuim</small>",
            "toolya — https://toolya.dev",
            "Copyright (c) 2026 grom-labs",
            "Additional terms under section 7(b)",
            "Not affiliated with, authorized, or endorsed by DJI",
        ] {
            assert!(now.contains(word), "{word}");
        }
        assert!(!now.contains("href=\"http"));
        assert!(page(None, "").contains("<small>Unknown</small>"));
        let after = page(None, "https://example.org/s");
        assert!(
            after.contains("href=\"https://example.org/s\"") && !after.contains("Not published")
        );
        assert!(SOURCE_ADDRESS.is_empty() || SOURCE_ADDRESS.starts_with("https://"));
    }

    #[test]
    fn only_settings_have_sections() {
        let has = |path| {
            let page = String::from_utf8(home("Mia", &[], path, "x", false)).unwrap();
            page.contains("</header><nav id=\"sections\"")
        };
        assert_eq!([RECORDINGS, SETTINGS, LOGS].map(has), [false, true, false]);
    }

    #[test]
    fn a_small_picture() {
        let of = |w: u16, h: u16, pixels: usize| {
            let sides = [w.to_le_bytes(), h.to_le_bytes()].concat();
            [&b"TGP1"[..], &sides, &vec![0x1f; pixels * 2]].concat()
        };
        let jpeg = small(&of(328, 185, 328 * 185), 328).unwrap();
        assert!(jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]));
        assert!(jpeg.windows(4).any(|b| b == [0, 184, 1, 72]), "its size");
        for bad in [of(2, 2, 3), of(400, 2, 800), of(1, 1, 1), b"TGP".to_vec()] {
            assert!(small(&bad, 328).is_none());
        }
    }
}
