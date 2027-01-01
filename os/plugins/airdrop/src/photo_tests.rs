//! A photo for a drone's tile: who may send one, how much of it, and when.

use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;

use super::*;
use crate::theme::CRAFT;

/// Which drone, and by which page.
const WORD: &str = "1.1a2b\n";
/// printf 'made up:1' | xxd -p
pub const PASSWORD: &str = "6d6164652075703a31";

fn picture() -> Vec<u8> {
    let sides = [CRAFT.0, CRAFT.1].map(|n| u16::try_from(n).unwrap().to_le_bytes());
    let pixels = (0..CRAFT.0 * CRAFT.1 * 2).map(|i| (i % 251) as u8);
    b"TGP1"
        .iter()
        .copied()
        .chain(sides.concat())
        .chain(pixels)
        .collect()
}

/// Home, which begins to read only when it is told to.
fn slow_home(b: &Bench) -> (mpsc::Sender<()>, JoinHandle<Vec<u8>>) {
    let path = b.all.path("data/tinkerglass/run/home");
    fs::create_dir_all(&path).unwrap();
    let door = UnixListener::bind(path.join("web.sock")).unwrap();
    let (go, begins): (_, Receiver<()>) = mpsc::channel();
    let home = std::thread::spawn(move || {
        let (mut line, _) = door.accept().unwrap();
        begins.recv().unwrap();
        let mut asked = vec![];
        line.read_to_end(&mut asked).unwrap();
        line.write_all(b"{}").unwrap();
        asked
    });
    (go, home)
}

fn head(b: &Bench, login: &str, token: &str, long: usize) -> TcpStream {
    let line = "POST /settings/photo";
    b.begin(
        line,
        &format!("{login}X-Goggles: {token}\r\nContent-Length: {long}\r\n"),
    )
}

fn upload(b: &Bench, login: &str, token: &str) -> Got {
    let mut stream = head(b, login, token, body().len());
    // refused early it may be closed before the end
    let _ = stream.write_all(&body());
    rest(stream)
}

/// The answer to its first line, before anything of the photo is sent.
pub fn begun(b: &Bench, headers: &str, token: &str) -> String {
    let stream = head(b, headers, token, body().len());
    stream.shutdown(std::net::Shutdown::Write).unwrap();
    rest(stream).body()
}

fn body() -> Vec<u8> {
    [WORD.as_bytes(), &picture()].concat()
}

/// A receiver of ours runs, and its drone is armed.
fn drone_is(b: &Bench) {
    let folder = "data/tinkerglass/run/fpvos";
    b.all
        .write("proc/sys/kernel/random/boot_id", b"this-start\n");
    b.all.write(&format!("{folder}/radio"), b"this-start\n");
    b.all.write(&format!("{folder}/flying"), b"");
}

#[test]
fn it_comes_to_home_whole() {
    let b = trusting("p1", |c| c.idle = SOON);
    let key = token(&b);
    let (go, home) = slow_home(&b);
    let mut stream = head(&b, LOGIN, &key, body().len());
    stream.write_all(&body()).unwrap();
    // meanwhile others are served
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(b.get("/").status(), "200");
    go.send(()).unwrap();
    let got = rest(stream);
    assert_eq!(
        (got.status(), &*got.body()),
        ("200", "{\"why\":\"\",\"home\":{}}")
    );
    let wanted = [b"sure\nphoto\n", &body()[..]].concat();
    assert!(home.join().unwrap() == wanted, "byte for byte");
}

/// The password comes before the photo, and counts for that one. Home hears that it is a guest's, and answers him as one.
#[test]
fn a_guest_sends_one_with_the_password() {
    let b = trusting("p5", |c| c.idle = SOON);
    let key = token(&b);
    let with = |password: &str| format!("X-Password: {password}\r\n");
    for wrong in ["6d6164652075703a32", "xy", ""] {
        assert_eq!(begun(&b, &with(wrong), &key), "Wrong password", "{wrong}");
        assert_eq!(
            upload(&b, &with(PASSWORD), "x").body(),
            "Page expired. Reload"
        );
        // it counts from the first mistake on again
        let (go, home) = slow_home(&b);
        go.send(()).unwrap();
        assert_eq!(upload(&b, &with(PASSWORD), &key).status(), "200");
        let wanted = [b"proven\nguest\nphoto\n", &body()[..]].concat();
        assert!(home.join().unwrap() == wanted, "byte for byte");
        fs::remove_file(b.all.path("data/tinkerglass/run/home/web.sock")).unwrap();
    }
    assert_eq!(
        upload(&b, "", &key).body(),
        "Log in to change",
        "the next one"
    );
    drone_is(&b);
    std::thread::sleep(LOOK * 4);
    let (go, home) = slow_home(&b);
    go.send(()).unwrap();
    assert_eq!(upload(&b, &with(PASSWORD), &key).status(), "200");
    assert!(home
        .join()
        .unwrap()
        .starts_with(b"beside proven\nguest\nphoto\n"));
}

/// In a trusted network everybody sees the page: a photo is for who has logged in, or gives the password.
#[test]
fn a_guest_sends_none_and_sees_none() {
    let b = trusting("p2", |c| c.idle = SOON);
    let key = token(&b);
    let folder = "data/tinkerglass/data/home/pictures";
    b.all
        .write(&format!("{folder}/0123456789abcdef.tgp"), &picture());
    b.all.write(
        &format!("{folder}/00000000000000aa.tgp"),
        b"TGP1 is not one",
    );
    let got = upload(&b, "", &key);
    assert_eq!((got.status(), &*got.body()), ("409", "Log in to change"));
    // nor is there another way in
    let ask = format!("X-Goggles: {key}\r\nContent-Length: 7\r\n");
    let mut other = b.begin("POST /settings/ask", &ask);
    other.write_all(b"\nphoto\n").unwrap();
    assert_eq!(rest(other).status(), "400");
    let of = |login: &str, name: &str| b.as_guest(&format!("GET /drone/{name}"), login);
    assert_eq!(of("", "0123456789abcdef").status(), "404");
    let got = of(LOGIN, "0123456789abcdef");
    assert!(got.status() == "200" && got.has("Content-Type: image/jpeg"));
    for other in ["00000000000000aa", "0123456789abcdee", "../aircraft", ""] {
        assert_eq!(of(LOGIN, other).status(), "404", "{other}");
    }
    // no other page, and nobody from outside
    assert_eq!(upload(&b, LOGIN, "x").body(), "Page expired. Reload");
    b.all.write("wifi", b"");
    std::thread::sleep(LOOK * 3);
    assert_eq!(head(&b, "", &key, body().len()).peek_status(), "401");
    assert_eq!(of("", "0123456789abcdef").status(), "401");
}

trait Status {
    fn peek_status(self) -> String;
}
impl Status for TcpStream {
    /// Nothing more is sent
    fn peek_status(self) -> String {
        self.shutdown(std::net::Shutdown::Write).unwrap();
        rest(self).status().into()
    }
}

/// Nothing is closed to who is logged in, whatever flies. Home hears of it.
#[test]
fn also_with_a_receiver_and_an_armed_drone() {
    let b = trusting("p3", |c| c.idle = SOON);
    let key = token(&b);
    let (go, home) = slow_home(&b);
    go.send(()).unwrap();
    // it comes in the middle of the upload
    let mut begun = head(&b, LOGIN, &key, body().len());
    begun.write_all(&body()[..100_000]).unwrap();
    std::thread::sleep(LOOK * 2);
    drone_is(&b);
    std::thread::sleep(LOOK * 4);
    begun.write_all(&body()[100_000..]).unwrap();
    assert_eq!(rest(begun).status(), "200");
    let wanted = [b"beside sure\nphoto\n", &body()[..]].concat();
    assert!(home.join().unwrap() == wanted);
    assert_eq!(upload(&b, "", &key).body(), "Log in to change");
}

#[test]
fn not_more_than_one_photo_and_not_for_ever() {
    let b = trusting("p4", |_| {});
    let key = token(&b);
    let least = picture().len();
    for long in [0, 100, least - 1, least + 41, usize::MAX / 4] {
        assert_eq!(head(&b, LOGIN, &key, long).peek_status(), "431", "{long}");
    }
    let begin = Instant::now();
    let mut one = head(&b, LOGIN, &key, least + 20);
    std::thread::sleep(LOOK * 2);
    assert_eq!(
        rest(head(&b, LOGIN, &key, least + 20)).body(),
        "Other upload active"
    );
    // every byte comes in time, the whole photo does not
    while one.write_all(b"x").is_ok() && begin.elapsed() < SOON {
        std::thread::sleep(IDLE / 10);
    }
    assert!(begin.elapsed() >= IDLE && begin.elapsed() < SOON);
}

/// The page's program has the tile's size, too.
#[test]
fn the_page_cuts_it_as_large_as_the_tile() {
    let (w, h) = CRAFT;
    assert!(include_str!("photo.js").contains(&format!("const WIDE = {w}, HIGH = {h};")));
    assert!(include_str!("head.html").contains(&format!("aspect-ratio:{w}/{h};")));
}
