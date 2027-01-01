//! The little of HTTP/1.1 that is needed: one GET or HEAD per connection, and one range of bytes, so that a download that
//! was cut can go on (RFC 9110, 14). And a short POST to one address, for Settings, and a longer one for a drone's photo.

use crate::theme;

/// A longer path is refused, and the page offers no such link.
pub const PATH_MAX: usize = 1024;
/// Of the longest user name and password (RFC 7617).
const LOGIN_MAX: usize = 160;
const VALUE_MAX: usize = 64;
/// The header that our page's program sends, see [`Request::is_ours`].
const OURS: &[u8] = b"X-Goggles";
/// Before a photo our page sends the password in this one, its bytes as hex digits: there a guest is asked who he is before the photo is read.
const PASSWORD: &[u8] = b"X-Password";
/// Only this takes a POST.
pub const ASK: &str = "/settings/ask";
/// And this one: a photo for a drone's tile, as Home keeps it (rust/home/src/previews.rs). It is longer than a request may be, and what
/// is missing is taken only after it is known who sends it: see [`Request::left`].
pub const PHOTO: &str = "/settings/photo";
/// Eight bytes and the pixels, and before them a line that says which drone.
const PHOTO_LEAST: usize = 8 + (theme::CRAFT.0 * theme::CRAFT.1 * 2) as usize;
const PHOTO_WORD: usize = 40;
/// Our cookie. It only takes rights away: whoever makes one up is logged out.
pub const OUT: &str = "goggles-out";
/// A condition that nothing meets.
const NEVER: &[u8] = b"?";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Request {
    /// Answer without a body.
    pub head: bool,
    /// Up to the `?`, as it was sent.
    pub path: Vec<u8>,
    /// As it was sent, without a port when there was none.
    pub host: Vec<u8>,
    /// The site whose page asks. Browsers send it with what a page's own program asks for.
    pub origin: Vec<u8>,
    /// Behind `Basic`.
    pub login: Vec<u8>,
    /// This browser was logged out, see [`Out`].
    pub out: Out,
    /// Our page's program asks: another site's page cannot send this without being allowed to first.
    pub is_ours: bool,
    /// What our page's program sends with it, see [`crate::home`].
    pub token: Vec<u8>,
    /// The password that came with a photo, for it alone. Empty: none.
    pub password: Vec<u8>,
    /// `None`: no POST.
    pub body: Option<Vec<u8>>,
    /// So much of a photo's body is still to come.
    pub left: usize,
    pub range: Vec<u8>,
    pub if_range: Vec<u8>,
}

/// A browser goes on sending a login until one is refused, so it has to say itself that its user has logged out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Out {
    #[default]
    No,
    /// The login that it sends is an old one.
    Yes,
    /// That one was refused: what comes now to log in was typed anew.
    Asked,
}

#[derive(Debug, PartialEq)]
pub enum Parsed {
    /// Not complete yet.
    More,
    Request(Box<Request>),
    Bad,
    OtherMethod,
    TooLarge,
}

/// `got`: all that came so far, of which `max` bytes are taken at most.
pub fn parse(got: &[u8], max: usize) -> Parsed {
    let Some(end) = block_end(got) else {
        return if got.len() >= max {
            Parsed::TooLarge
        } else {
            Parsed::More
        };
    };
    let mut lines = got[..end]
        .split(|b| *b == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line));
    let Some((mut request, known)) = lines.next().and_then(first_line) else {
        return Parsed::Bad;
    };
    let mut long = None;
    for line in lines {
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            continue;
        };
        let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
        let is = |other: &[u8]| name.eq_ignore_ascii_case(other);
        if is(b"Host") {
            // two of them could be read in two ways (RFC 9112, 3.2)
            if !request.host.is_empty() {
                return Parsed::Bad;
            }
            request.host = whole(value);
        }
        if is(b"Origin") {
            request.origin = whole(value);
        }
        if is(b"Authorization") {
            request.login = login_in(value);
        }
        if is(b"Cookie") {
            request.out = out_in(value);
        }
        if is(OURS) {
            request.is_ours = true;
            request.token = whole(value);
        }
        if is(PASSWORD) {
            request.password = password_in(value);
        }
        if is(b"Content-Length") {
            let length = std::str::from_utf8(value).ok().and_then(number);
            // two could be read in two ways, too
            if length.is_none() || long.replace(length).is_some() {
                return Parsed::Bad;
            }
        }
        if is(b"Transfer-Encoding") {
            return Parsed::Bad;
        }
        if is(b"Range") {
            request.range = short(value, VALUE_MAX);
        }
        if is(b"If-Range") {
            request.if_range = whole(value);
        }
    }
    if !known {
        return Parsed::OtherMethod;
    }
    if request.body.is_some() {
        let Some(long) = long.flatten().and_then(|n| usize::try_from(n).ok()) else {
            return Parsed::Bad;
        };
        let body = &got[end..];
        if request.path == PHOTO.as_bytes() {
            if !(PHOTO_LEAST..=PHOTO_LEAST + PHOTO_WORD).contains(&long) {
                return Parsed::TooLarge;
            }
            let there = body.len().min(long);
            (request.body, request.left) = (Some(body[..there].into()), long - there);
            return Parsed::Request(Box::new(request));
        }
        if long > max.saturating_sub(end) {
            return Parsed::TooLarge;
        }
        if body.len() < long {
            return Parsed::More;
        }
        request.body = Some(body[..long].into());
    }
    Parsed::Request(Box::new(request))
}

/// Behind the empty line. A line may also end without a carriage return (RFC 9112, 2.2).
fn block_end(got: &[u8]) -> Option<usize> {
    (0..got.len())
        .filter(|i| got[*i] == b'\n')
        .find_map(|i| match &got[i + 1..] {
            [b'\n', ..] => Some(i + 2),
            [b'\r', b'\n', ..] => Some(i + 3),
            _ => None,
        })
}

/// Nothing when it is too long: a part of it would be another value.
fn short(value: &[u8], max: usize) -> Vec<u8> {
    if value.len() < max {
        value.into()
    } else {
        vec![]
    }
}

/// It was there: when it is empty or too long, nothing equals it.
fn whole(value: &[u8]) -> Vec<u8> {
    if (1..VALUE_MAX).contains(&value.len()) {
        value.into()
    } else {
        NEVER.into()
    }
}

/// The request, and whether its method is one that is answered.
fn first_line(line: &[u8]) -> Option<(Request, bool)> {
    let mut words = line.split(|b| *b == b' ');
    let (method, target, version) = (words.next()?, words.next()?, words.next()?);
    let digit = version.strip_prefix(b"HTTP/1.")?;
    let well = words.next().is_none()
        && !method.is_empty()
        && method.iter().all(u8::is_ascii_uppercase)
        && target.starts_with(b"/")
        && matches!(digit, [d] if d.is_ascii_digit());
    let path = target.split(|b| *b == b'?').next()?;
    if !well || path.len() >= PATH_MAX {
        return None;
    }
    let head = method == b"HEAD";
    let asks = [ASK, PHOTO].iter().any(|p| p.as_bytes() == path);
    let request = Request {
        head,
        path: path.into(),
        body: (asks && method == b"POST").then(Vec::new),
        ..Request::default()
    };
    let known = head || method == b"GET";
    let is_known = if asks { request.body.is_some() } else { known };
    Some((request, is_known))
}

/// Something of another kind, or too long, is a wrong login, not none.
fn login_in(value: &[u8]) -> Vec<u8> {
    let (kind, login) = value.split_at(value.len().min(6));
    let login = login.trim_ascii();
    if kind.eq_ignore_ascii_case(b"Basic ") && (1..LOGIN_MAX).contains(&login.len()) {
        login.into()
    } else {
        NEVER.into()
    }
}

/// What is none, or too long, is a wrong one.
fn password_in(value: &[u8]) -> Vec<u8> {
    let digit = |b: u8| char::from(b).to_digit(16);
    let byte = |two: &[u8]| match two {
        [a, b] => u8::try_from(digit(*a)? << 4 | digit(*b)?).ok(),
        _ => None,
    };
    let bytes = value.chunks(2).map(byte).collect::<Option<Vec<u8>>>();
    bytes
        .filter(|_| (1..LOGIN_MAX).contains(&value.len()))
        .unwrap_or(NEVER.into())
}

/// What it does not know means the most careful one.
fn out_in(value: &[u8]) -> Out {
    let mut all = value.split(|b| *b == b';').map(<[u8]>::trim_ascii);
    let ours = all.find_map(|one| one.strip_prefix(OUT.as_bytes())?.strip_prefix(b"="));
    match ours {
        None => Out::No,
        Some(b"2") => Out::Asked,
        Some(_) => Out::Yes,
    }
}

#[derive(Debug, PartialEq)]
pub enum Range {
    /// No range that can be used.
    Whole,
    /// Both with the byte they name.
    Part(u64, u64),
    Outside,
}

/// `value`: of a Range header, for a file of `size` bytes.
pub fn range(value: &[u8], size: u64) -> Range {
    let Some((from, to)) = std::str::from_utf8(value)
        .ok()
        .and_then(|v| v.strip_prefix("bytes=")?.split_once('-'))
    else {
        return Range::Whole;
    };
    match (from, number(from), number(to)) {
        // the last bytes
        ("", _, Some(last)) if last == 0 || size == 0 => Range::Outside,
        ("", _, Some(last)) => Range::Part(size.saturating_sub(last), size - 1),
        (_, Some(from), None) if to.is_empty() => part(from, u64::MAX, size),
        (_, Some(from), Some(to)) if from <= to => part(from, to, size),
        _ => Range::Whole,
    }
}

fn part(from: u64, to: u64, size: u64) -> Range {
    if from >= size {
        Range::Outside
    } else {
        Range::Part(from, to.min(size - 1))
    }
}

/// Digits only; `parse` alone would take a plus sign.
fn number(text: &str) -> Option<u64> {
    text.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| text.parse().ok())?
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: usize = 2048;

    fn request(lines: &[&str]) -> Parsed {
        parse((lines.join("\r\n") + "\r\n\r\n").as_bytes(), MAX)
    }
    /// Method, path, login and range.
    fn seen(lines: &[&str]) -> (bool, String, String, String) {
        let Parsed::Request(r) = request(lines) else {
            panic!("not a request: {lines:?}")
        };
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        (r.head, text(r.path), text(r.login), text(r.range))
    }
    fn got(head: bool, path: &str, login: &str, range: &str) -> (bool, String, String, String) {
        (head, path.into(), login.into(), range.into())
    }

    #[test]
    fn get_and_head() {
        assert_eq!(
            seen(&["GET / HTTP/1.1", "Host: 192.168.4.1:47820"]),
            got(false, "/", "", "")
        );
        assert_eq!(
            seen(&["HEAD /f/100MEDIA/a.MP4 HTTP/1.1", "Host: x"]),
            got(true, "/f/100MEDIA/a.MP4", "", "")
        );
        assert_eq!(
            seen(&["GET /f/a.MP4 HTTP/1.0"]),
            got(false, "/f/a.MP4", "", "")
        );
    }

    #[test]
    fn who_asks() {
        assert_eq!(
            seen(&["GET /f/a.MP4?x=1 HTTP/1.1", "authorization: basic  YTpi "]),
            got(false, "/f/a.MP4", "YTpi", "")
        );
        let long = format!("Basic {}", "A".repeat(200));
        for other in ["Bearer YTpi", "Basic", "", &long] {
            let line = format!("Authorization: {other}");
            assert_eq!(seen(&["GET / HTTP/1.1", &line]).2, "?", "{other}");
        }
        let of = |lines: &[&str]| match request(lines) {
            Parsed::Request(r) => (r.host, r.origin, r.is_ours),
            other => panic!("{other:?}"),
        };
        let first = "GET / HTTP/1.1";
        assert_eq!(
            of(&[first, "host: a:80", "ORIGIN: http://a", "x-goggles: 1"]),
            (b"a:80".to_vec(), b"http://a".to_vec(), true)
        );
        assert_eq!(of(&[first]), (vec![], vec![], false));
        let long = format!("Origin: http://{}", "a".repeat(80));
        for odd in ["Origin:", &long] {
            assert_eq!(of(&[first, odd]).1, NEVER, "{odd}");
        }
        assert_eq!(request(&[first, "Host: a", "Host: b"]), Parsed::Bad);
        assert_eq!(request(&[first, "Host:", "Host: b"]), Parsed::Bad);
    }

    #[test]
    fn the_password_of_a_photo() {
        let of = |value: &str| {
            let line = format!("X-Password: {value}");
            match request(&["GET / HTTP/1.1", &line]) {
                Parsed::Request(r) => r.password,
                other => panic!("{other:?}"),
            }
        };
        assert_eq!(of("6d61646520c3A9"), "made é".as_bytes());
        for bad in ["", "6", "6d6", "xy", "+1", &"61".repeat(80)] {
            assert_eq!(of(bad), NEVER, "{bad}");
        }
    }

    #[test]
    fn header_names_in_any_letter_case() {
        assert_eq!(
            seen(&["GET /f/a HTTP/1.1", "RANGE:  bytes=5-9 "]),
            got(false, "/f/a", "", "bytes=5-9")
        );
        assert_eq!(
            seen(&["GET /f/a HTTP/1.1", "range:bytes=5-"]),
            got(false, "/f/a", "", "bytes=5-")
        );
    }

    #[test]
    fn plain_line_ends_are_enough() {
        assert!(matches!(
            parse(b"GET / HTTP/1.1\nHost: x\n\n", MAX),
            Parsed::Request(_)
        ));
    }

    #[test]
    fn an_unfinished_request_waits_until_the_limit() {
        assert_eq!(parse(b"GET / HTTP/1.1\r\nHost: x\r\n", MAX), Parsed::More);
        assert_eq!(parse(b"GET / HT", MAX), Parsed::More);
        assert_eq!(parse(&[b'a'; 40], 32), Parsed::TooLarge);
    }

    #[test]
    fn other_methods_and_nonsense() {
        for method in ["POST", "PUT", "DELETE", "OPTIONS", "PATCH"] {
            assert_eq!(
                request(&[&format!("{method} / HTTP/1.1")]),
                Parsed::OtherMethod
            );
        }
        for bad in [
            "GET",
            "GET /",
            "GET / FTP/1.1",
            "GET x HTTP/1.1",
            "GET  / HTTP/1.1",
            " GET / HTTP/1.1",
            "get / HTTP/1.1",
            "",
        ] {
            assert_eq!(request(&[bad]), Parsed::Bad, "{bad}");
        }
        assert_eq!(
            request(&[&format!("GET /{} HTTP/1.1", "a".repeat(1100))]),
            Parsed::Bad
        );
    }

    #[test]
    fn a_value_that_is_too_long_is_not_cut() {
        assert_eq!(
            seen(&[&format!("GET /?k={} HTTP/1.1", "A".repeat(60))]),
            got(false, "/", "", "")
        );
        assert_eq!(
            seen(&[
                "GET / HTTP/1.1",
                &format!("Range: bytes={}-", "1".repeat(80))
            ]),
            got(false, "/", "", "")
        );
        let Parsed::Request(r) =
            request(&["GET / HTTP/1.1", &format!("If-Range: {}", "x".repeat(80))])
        else {
            panic!()
        };
        assert_eq!(r.if_range, NEVER);
    }

    #[test]
    fn a_range_inside_the_file() {
        for (value, from, to) in [
            ("0-0", 0, 0),
            ("2-5", 2, 5),
            ("5-", 5, 9),
            ("5-99", 5, 9),
            ("-3", 7, 9),
            ("-99", 0, 9),
        ] {
            assert_eq!(
                range(format!("bytes={value}").as_bytes(), 10),
                Range::Part(from, to),
                "{value}"
            );
        }
        assert_eq!(
            range(b"bytes=4294967296-", 8589934592),
            Range::Part(4294967296, 8589934591)
        );
    }

    #[test]
    fn a_range_outside_the_file() {
        for (value, size) in [
            ("10-", 10),
            ("99-100", 10),
            ("-0", 10),
            ("0-", 0),
            ("-5", 0),
        ] {
            assert_eq!(
                range(format!("bytes={value}").as_bytes(), size),
                Range::Outside,
                "{value}"
            );
        }
    }

    #[test]
    fn what_is_not_one_plain_range_is_ignored() {
        let bad = [
            "",
            "bytes=",
            "bytes=-",
            "bytes=a-b",
            "bytes=5-2",
            "bytes=0-1,4-5",
            "items=0-1",
            "bytes=1-2x",
            "bytes= 1-2",
            "bytes=99999999999999999999999-",
            "bytes=+1-2",
            "bytes=1-99999999999999999999999",
            "bytes=--1",
        ];
        for value in bad {
            assert_eq!(range(value.as_bytes(), 10), Range::Whole, "{value}");
        }
    }

    #[test]
    fn a_question_with_a_body() {
        let of = |more: &str, body: &str| {
            let head = format!("POST {ASK} HTTP/1.1\r\n{more}\r\n");
            parse((head + body).as_bytes(), MAX)
        };
        let body = |p: Parsed| match p {
            Parsed::Request(r) => r.body,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            body(of("Content-Length: 3\r\n", "a\nbc")),
            Some(b"a\nb".to_vec())
        );
        assert_eq!(body(of("Content-Length: 0\r\n", "")), Some(vec![]));
        assert_eq!(of("Content-Length: 3\r\n", "a"), Parsed::More);
        let far = format!("Content-Length: {MAX}\r\n");
        assert_eq!(of(&far, ""), Parsed::TooLarge);
        for bad in [
            "",
            "Content-Length: x\r\n",
            "Content-Length: 1\r\nContent-Length: 1\r\n",
            "Transfer-Encoding: chunked\r\nContent-Length: 1\r\n",
        ] {
            assert_eq!(of(bad, "a"), Parsed::Bad, "{bad}");
        }
        let line = format!("GET {ASK} HTTP/1.1");
        assert_eq!(request(&[&line]), Parsed::OtherMethod);
        assert_eq!(request(&["POST /settings HTTP/1.1"]), Parsed::OtherMethod);
    }
}
