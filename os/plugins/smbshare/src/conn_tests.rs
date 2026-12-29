//! A client in a few lines, against the whole of one connection.

use std::fs::File;

use crate::bytes::{int, long, part, short, utf16, Out};
use crate::changes::{self, Changes};
use crate::conn::{Conn, End, Failed, Share, READ_MAX};
use crate::files::Files;
use crate::ntlm;
use crate::sign::{Dialect, Key, Said};
use crate::status::*;
use crate::testing::{damaged, Folder};

struct Client {
    share: Share,
    conn: Conn,
    said: Said,
    key: Option<Key>,
    session: u64,
    tree: u32,
    number: u64,
}

impl Client {
    fn new(card: &Folder) -> Self {
        card.write("DCIM/100MEDIA/a.MP4", b"0123456789");
        card.write("outside", b"secret");
        let share = Share {
            changes: None,
            litter: Default::default(),
            files: Files::new(card.path("DCIM")),
            host: "goggles".into(),
            users: ntlm::tests::users(),
            id: [1; 16],
            started: 1,
            random: File::open("/dev/urandom").unwrap(),
            failed: Failed::default(),
            log: vec![],
        };
        let conn = Conn::new("a test".into());
        Client {
            share,
            conn,
            said: Said([0; 64]),
            key: None,
            session: 0,
            tree: 0,
            number: 0,
        }
    }

    fn message(&mut self, command: u16, body: &[u8]) -> Vec<u8> {
        self.number += 1;
        let flags = if self.key.is_some() { 8 } else { 0 };
        let head = Out::default()
            .put(b"\xfeSMB")
            .short(64)
            .short(1)
            .int(0)
            .short(command)
            .short(9)
            .int(flags);
        let head = head
            .int(0)
            .long(self.number)
            .int(0)
            .int(self.tree)
            .long(self.session)
            .zeros(16);
        let mut message = head.put(body).0;
        self.sign(&mut message);
        message
    }
    fn sign(&self, message: &mut [u8]) {
        if let Some(key) = &self.key {
            key.sign(message);
        }
    }
    fn hear(&mut self, message: &[u8]) -> Result<Vec<u8>, End> {
        self.conn.hear(&mut self.share, message)
    }
    /// How it went, and the answer with its head.
    fn ask(&mut self, command: u16, body: Out) -> (Status, Vec<u8>) {
        let message = self.message(command, &body.0);
        let answer = self.hear(&message).unwrap();
        if let Some(key) = &self.key {
            assert!(key.is_right(&answer), "signed");
        }
        (Status(int(&answer, 8).unwrap()), answer)
    }

    fn greet(&mut self) {
        let body = Out::default()
            .short(36)
            .short(2)
            .short(1)
            .short(0)
            .int(0x7f)
            .put(&[7; 16])
            .zeros(8);
        let message = self.message(0, &body.short(0x0210).short(0x0311).0);
        let answer = self.hear(&message).unwrap();
        assert_eq!(short(&answer, 68), Some(0x0311));
        self.said.add(&message);
        self.said.add(&answer);
    }

    fn log_in(&mut self, password: &str) -> Status {
        let setup = |token: &[u8]| {
            let out = Out::default()
                .short(25)
                .byte(0)
                .byte(1)
                .int(0)
                .int(0)
                .short(88);
            out.short(token.len() as u16).long(0).put(token).0
        };
        let first = ntlm::tests::negotiate();
        let message = self.message(1, &setup(&first));
        self.said.add(&message);
        let answer = self.hear(&message).unwrap();
        self.said.add(&answer);
        assert_eq!(int(&answer, 8), Some(MORE.0));
        self.session = long(&answer, 40).unwrap();
        let (last, key) = ntlm::tests::answer(&first, &answer[72..], "goggles", password);
        let message = self.message(1, &setup(&last));
        self.said.add(&message);
        let answer = self.hear(&message).unwrap();
        let status = Status(int(&answer, 8).unwrap());
        if status == OK {
            self.key = Some(Key::new(Dialect::V311, &key, &self.said));
        }
        status
    }

    fn connect(&mut self, share: &str) -> Status {
        let path = utf16(&format!("\\\\goggles\\{share}"));
        let (status, answer) = self.ask(
            3,
            Out::default()
                .short(9)
                .short(0)
                .short(72)
                .short(path.len() as u16)
                .put(&path),
        );
        self.tree = int(&answer, 36).unwrap();
        status
    }
    fn open_body(name: &str, wants: u32, way: u32) -> Out {
        let name = utf16(name);
        let out = Out::default()
            .short(57)
            .zeros(22)
            .int(wants)
            .int(0)
            .int(7)
            .int(way)
            .int(0);
        out.short(120)
            .short(name.len() as u16)
            .int(0)
            .int(0)
            .put(&name)
    }
    fn open(&mut self, name: &str, wants: u32, way: u32) -> Result<u64, Status> {
        let (status, answer) = self.ask(5, Self::open_body(name, wants, way));
        if status == OK {
            Ok(long(&answer, 64 + 64).unwrap())
        } else {
            Err(status)
        }
    }
    fn read_body(file: u64, from: u64, count: u32) -> Out {
        Out::default()
            .short(49)
            .short(0)
            .int(count)
            .long(from)
            .long(file)
            .long(file)
            .zeros(17)
    }
}

const READS: u32 = 0x0012_0089;

/// Write the data and the attributes, and delete.
const WRITES: u32 = 0x0013_019f;

fn inside(card: &Folder) -> Client {
    let mut client = Client::new(card);
    client.greet();
    assert_eq!(client.log_in("ABCD-EFGH"), OK);
    assert_eq!(client.connect("Goggles"), OK);
    client
}

#[test]
fn a_file_is_read() {
    let card = Folder::new("conn-read");
    let mut client = inside(&card);
    let file = client.open("100MEDIA\\a.MP4", READS, 1).unwrap();
    let (status, answer) = client.ask(8, Client::read_body(file, 4, 100));
    assert_eq!((status, part(&answer, 80, 6)), (OK, Some(&b"456789"[..])));
    assert_eq!(client.ask(8, Client::read_body(file, 10, 1)).0, END_OF_FILE);
    assert_eq!(
        client.ask(8, Client::read_body(file, u64::MAX, 1)).0,
        END_OF_FILE
    );
    assert_eq!(
        client.ask(8, Client::read_body(file, 0, READ_MAX + 1)).0,
        INVALID
    );
    assert_eq!(client.ask(8, Client::read_body(file + 1, 0, 1)).0, CLOSED);
}

#[test]
fn nothing_is_changed_or_reached_outside() {
    let card = Folder::new("conn-write");
    let mut client = inside(&card);
    for (name, wants, way) in [
        ("100MEDIA\\a.MP4", 2, 1),
        ("100MEDIA\\a.MP4", 0x0001_0000, 1),
        ("100MEDIA\\a.MP4", 0x4000_0000, 1),
        ("100MEDIA\\a.MP4", 0x1000_0000, 1),
        ("100MEDIA\\a.MP4", READS, 0),
        ("100MEDIA\\a.MP4", READS, 5),
        ("100MEDIA\\a.MP4", READS, 2),
        ("new", READS, 2),
        ("new", READS, 3),
        ("..\\outside", READS, 1),
        ("100MEDIA\\..\\..\\outside", READS, 1),
    ] {
        assert!(
            client.open(name, wants, way).is_err(),
            "{name} {wants:x} {way}"
        );
    }
    let file = client.open("100MEDIA\\a.MP4", READS, 1).unwrap();
    let write = Out::default()
        .short(49)
        .short(112)
        .int(1)
        .long(0)
        .long(file)
        .long(file)
        .zeros(16)
        .byte(1);
    assert_eq!(client.ask(9, write).0, READ_ONLY);
    let set = Out::default()
        .short(33)
        .byte(1)
        .byte(13)
        .int(1)
        .short(96)
        .short(0)
        .int(0)
        .long(file)
        .long(file)
        .byte(1);
    assert_eq!(client.ask(17, set).0, READ_ONLY);
    assert_eq!(
        std::fs::read(card.path("DCIM/100MEDIA/a.MP4")).unwrap(),
        b"0123456789"
    );
    assert_eq!(std::fs::read_dir(card.path("DCIM")).unwrap().count(), 1);
}

#[test]
fn nobody_comes_in_without_the_password() {
    let card = Folder::new("conn-login");
    let mut client = Client::new(&card);
    client.greet();
    // before the login: no folder, no file
    let tree = client.message(3, &[0; 9]);
    assert_eq!(client.hear(&tree), Err(End));
    assert_eq!(client.log_in("ABCD-EFGX"), WRONG_LOGIN);
    let mut last = OK;
    for _ in 0..10 {
        client = Client {
            share: client.share,
            ..Client::new(&card)
        };
        client.greet();
        last = client.log_in("wrong-one");
    }
    assert_eq!(last, LOCKED_OUT, "guessing takes too long");
}

#[test]
fn without_a_right_signature_it_ends() {
    let card = Folder::new("conn-sign");
    let mut client = inside(&card);
    let mut message = client.message(5, &Client::open_body("", READS, 1).0);
    message[100] ^= 1;
    assert_eq!(client.hear(&message), Err(End));
    client.key = None;
    let message = client.message(5, &Client::open_body("", READS, 1).0);
    assert_eq!(client.hear(&message), Err(End));
}

#[test]
fn several_requests_in_one_message() {
    let card = Folder::new("conn-many");
    let mut client = inside(&card);
    let mut open = client.message(5, &Client::open_body("100MEDIA\\a.MP4", READS, 1).0);
    open.resize(open.len().next_multiple_of(8), 0);
    let next = open.len() as u32;
    open[20..24].copy_from_slice(&next.to_le_bytes());
    client.sign(&mut open);
    // it means the file that the first one opens
    let mut read = client.message(8, &Client::read_body(u64::MAX, 0, 10).0);
    read[16] |= 4;
    client.sign(&mut read);
    let answers = client.hear(&[open, read].concat()).unwrap();
    let second = &answers[int(&answers, 20).unwrap() as usize..];
    assert_eq!((int(&answers, 8), int(second, 8)), (Some(0), Some(0)));
    assert!(second.ends_with(b"0123456789") && client.key.as_ref().unwrap().is_right(second));
}

/// Also with a right signature: by somebody who knows the password.
#[test]
fn broken_messages_never_crash() {
    let card = Folder::new("conn-broken");
    let mut client = inside(&card);
    let folder = client.open("100MEDIA", READS, 1).unwrap();
    let file = client.open("100MEDIA\\a.MP4", READS, 1).unwrap();
    let star = utf16("*");
    let list = Out::default()
        .short(33)
        .byte(37)
        .byte(1)
        .int(0)
        .long(folder)
        .long(folder)
        .short(96)
        .short(2)
        .int(4096)
        .put(&star);
    let tell = Out::default()
        .short(41)
        .byte(1)
        .byte(18)
        .int(200)
        .int(0)
        .int(0)
        .int(0)
        .int(0)
        .long(file)
        .long(file);
    let control = Out::default()
        .short(57)
        .short(0)
        .int(0x0011_c017)
        .long(file)
        .long(file)
        .int(120)
        .int(4)
        .int(0)
        .int(0)
        .int(0)
        .int(99)
        .int(1)
        .int(0)
        .int(9);
    let mut with_extras = Client::open_body("100MEDIA", READS, 1).0;
    let at = (64 + with_extras.len()) as u32;
    with_extras[48..52].copy_from_slice(&at.to_le_bytes());
    with_extras[52..56].copy_from_slice(&48_u32.to_le_bytes());
    let apple = Out::default()
        .int(0)
        .short(16)
        .short(4)
        .short(0)
        .short(24)
        .int(24)
        .put(b"AAPL")
        .zeros(4)
        .int(1)
        .int(0)
        .long(7)
        .long(7);
    let with_extras = Out(with_extras).put(&apple.0);
    let good = [
        (14, list),
        (16, tell),
        (11, control),
        (5, with_extras),
        (8, Client::read_body(file, 0, 10)),
    ];
    for (command, body) in &good {
        let message = client.message(*command, &body.0);
        let status = int(&client.hear(&message).unwrap(), 8).unwrap();
        assert!(status == 0 || *command == 11, "{command} {status:x}");
    }
    for (command, body) in good {
        let message = client.message(command, &body.0);
        for mut bad in damaged(&message, 3_000) {
            client.sign(&mut bad);
            // it may end, or answer; a new one goes on
            if client.hear(&bad).is_err() || client.conn.is_full() {
                let mut new = inside(&card);
                new.open("100MEDIA", READS, 1).unwrap();
                new.open("100MEDIA\\a.MP4", READS, 1).unwrap();
                client = new;
            }
        }
    }
    let mut stranger = Client::new(&card);
    let hello = stranger.message(0, &[36, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    for bad in damaged(&hello, 3_000) {
        let _ = Conn::new(String::new()).hear(&mut stranger.share, &bad);
    }
}

#[test]
fn many_files_are_read_and_few_are_open() {
    let card = Folder::new("conn-open");
    let mut client = inside(&card);
    let files: Vec<u64> = (0..40)
        .map(|_| client.open("100MEDIA\\a.MP4", READS, 1).unwrap())
        .collect();
    for _ in 0..2 {
        for file in &files {
            assert_eq!(client.ask(8, Client::read_body(*file, 0, 10)).0, OK);
            assert!(client.conn.files_open() <= 8);
        }
    }
    // a client that wants more than there is gets nothing, but the card was read
    let mut greedy = Client::read_body(files[0], 0, 10).0;
    greedy[32] = 99;
    assert_eq!(client.ask(8, Out(greedy)).0, END_OF_FILE);
    assert_eq!(client.conn.read, 10);
}

#[test]
fn another_file_in_its_place_is_not_the_same() {
    let card = Folder::new("conn-swap");
    let mut client = inside(&card);
    let file = client.open("100MEDIA\\a.MP4", READS, 1).unwrap();
    card.write("DCIM/100MEDIA/a.MP4", b"something else");
    assert_eq!(client.ask(8, Client::read_body(file, 0, 10)).0, CLOSED);
}

/// With the User's leave. No other program runs.
fn may_change(card: &Folder) -> Client {
    let mut client = inside(card);
    std::fs::create_dir_all(card.path("proc")).unwrap();
    client.share.changes = Some(Changes::new(card.path("proc")));
    client
}

impl Client {
    fn write(&mut self, file: u64, from: u64, bytes: &[u8]) -> Status {
        let body = Out::default()
            .short(49)
            .short(112)
            .int(bytes.len() as u32)
            .long(from);
        self.ask(9, body.long(file).long(file).zeros(16).put(bytes))
            .0
    }
    fn close(&mut self, file: u64) -> Status {
        self.ask(
            6,
            Out::default()
                .short(24)
                .short(0)
                .int(0)
                .long(file)
                .long(file),
        )
        .0
    }
    fn set(&mut self, file: u64, class: u8, given: Out) -> Status {
        self.ask(17, Self::set_body(file, class, given)).0
    }
    fn set_body(file: u64, class: u8, given: Out) -> Out {
        let body = Out::default()
            .short(33)
            .byte(1)
            .byte(class)
            .int(given.0.len() as u32);
        body.short(96)
            .short(0)
            .int(0)
            .long(file)
            .long(file)
            .put(&given.0)
    }
    fn rename(&mut self, name: &str, to: &str, replace: bool) -> Status {
        let file = match self.open(name, WRITES, 1) {
            Ok(file) => file,
            Err(status) => return status,
        };
        let status = self.set(file, 10, Self::new_name(to, replace));
        assert_eq!(self.close(file), OK);
        status
    }
    fn new_name(to: &str, replace: bool) -> Out {
        let to = utf16(to);
        Out::default()
            .byte(replace.into())
            .zeros(15)
            .int(to.len() as u32)
            .put(&to)
    }
    fn delete(&mut self, name: &str) -> Status {
        let file = match self.open(name, WRITES, 1) {
            Ok(file) => file,
            Err(status) => return status,
        };
        match self.set(file, 13, Out::default().byte(1)) {
            OK => self.close(file),
            no => {
                self.close(file);
                no
            }
        }
    }
    fn copy(&mut self, name: &str, way: u32, bytes: &[u8]) -> Status {
        let file = match self.open(name, WRITES, way) {
            Ok(file) => file,
            Err(status) => return status,
        };
        assert_eq!(self.write(file, 0, bytes), OK);
        self.close(file)
    }
}

/// All below DCIM, also what is hidden.
fn on_card(card: &Folder) -> Vec<String> {
    fn look(folder: &std::path::Path, all: &mut Vec<String>) {
        for item in std::fs::read_dir(folder).unwrap() {
            let path = item.unwrap().path();
            all.push(path.display().to_string());
            if path.is_dir() {
                look(&path, all);
            }
        }
    }
    let mut all = vec![];
    look(&card.path("DCIM"), &mut all);
    let front = format!("{}/", card.path("DCIM").display());
    let mut all: Vec<String> = all.iter().map(|p| p.replace(&front, "")).collect();
    all.sort_unstable();
    all
}

fn read(card: &Folder, name: &str) -> Vec<u8> {
    std::fs::read(card.path("DCIM").join(name)).unwrap()
}

const A: &str = "100MEDIA\\a.MP4";

#[test]
fn a_copy_gets_its_name_when_it_is_whole() {
    let card = Folder::new("conn-copy");
    let mut client = may_change(&card);
    let file = client.open("100MEDIA\\new.MP4", WRITES, 2).unwrap();
    assert_eq!(client.write(file, 5, b"world"), OK);
    assert_eq!(client.write(file, 0, b"hello"), OK);
    assert_eq!(on_card(&card).len(), 3, "a hidden one");
    assert!(!card.path("DCIM/100MEDIA/new.MP4").exists());
    // it is there for who asks here, small or capital
    let again = client.open("100media\\NEW.mp4", READS, 1).unwrap();
    let (status, answer) = client.ask(8, Client::read_body(again, 0, 10));
    assert_eq!(
        (status, part(&answer, 80, 10)),
        (OK, Some(&b"helloworld"[..]))
    );
    assert_eq!(client.close(file), OK);
    assert!(
        !card.path("DCIM/100MEDIA/new.MP4").exists(),
        "one is still open"
    );
    assert_eq!(client.close(again), OK);
    assert_eq!(
        on_card(&card),
        ["100MEDIA", "100MEDIA/a.MP4", "100MEDIA/new.MP4"]
    );
    assert_eq!(read(&card, "100MEDIA/new.MP4"), b"helloworld");
    // in several places at once, as macOS writes a large one
    let file = client.open("large.MP4", WRITES, 2).unwrap();
    for at in [48 << 20, 0, 32 << 20, 16 << 20] {
        assert_eq!(client.write(file, at, b"piece"), OK);
    }
    assert_eq!(client.close(file), OK);
    assert_eq!(read(&card, "large.MP4").len(), (48 << 20) + 5);
    assert_eq!(client.delete("large.MP4"), OK);
    // first only made, then opened again and filled, as macOS does it
    assert_eq!(client.copy("two", 2, b""), OK);
    assert_eq!(client.copy("two", 1, b"filled"), OK);
    assert_eq!(read(&card, "two"), b"filled");
}

#[test]
fn a_copy_that_breaks_off_leaves_nothing() {
    let card = Folder::new("conn-cut");
    let mut client = may_change(&card);
    for (name, way) in [("new.MP4", 2), (A, 5)] {
        let file = client.open(name, WRITES, way).unwrap();
        assert_eq!(client.write(file, 0, b"half"), OK);
        assert_eq!(on_card(&card).len(), 3);
        let share = std::mem::replace(&mut client, Client::new(&card)).share;
        client = Client {
            share,
            ..Client::new(&card)
        };
        client.greet();
        assert_eq!(client.log_in("ABCD-EFGH"), OK);
        assert_eq!(client.connect("Goggles"), OK);
        assert_eq!(on_card(&card), ["100MEDIA", "100MEDIA/a.MP4"]);
        assert_eq!(read(&card, "100MEDIA/a.MP4"), b"0123456789");
    }
    // much shorter than the client said
    let file = client.open("new.MP4", WRITES, 2).unwrap();
    assert_eq!(client.set(file, 20, Out::default().long(20_000_000)), OK);
    assert_eq!(client.write(file, 0, b"half"), OK);
    assert_eq!(client.close(file), CARD);
    assert_eq!(on_card(&card).len(), 2);
    // a piece far behind the others is refused, and then the whole copy
    let file = client.open("new.MP4", WRITES, 2).unwrap();
    assert_eq!(client.write(file, 0, b"half"), OK);
    assert_eq!(client.write(file, 1 << 40, b"far"), NOT_SUPPORTED);
    assert_eq!(client.close(file), NOT_SUPPORTED);
    assert_eq!(on_card(&card).len(), 2);
    // the goggles lost their power in the middle of one
    card.write("DCIM/100MEDIA/.tg-copy-1-1", b"half");
    changes::sweep(&may_change(&card).share.files);
    assert_eq!(on_card(&card).len(), 2);
}

/// The Mac's connection hangs, it comes back with a new one and writes on; then the old one ends.
#[test]
fn a_copy_that_lost_one_of_two_clients_is_not_said_to_be_whole() {
    let card = Folder::new("conn-two");
    for name in ["new.MP4", A] {
        let mut old = may_change(&card);
        let file = old.open(name, WRITES, 5).unwrap();
        assert_eq!(old.write(file, 0, b"half"), OK);
        let mut new = inside(&card);
        std::mem::swap(&mut old.share, &mut new.share);
        let file = new.open(name, WRITES, 1).unwrap();
        assert_eq!(new.write(file, 4, b"more"), OK);
        drop(old);
        assert_eq!(new.write(file, 8, b"more"), CARD);
        assert_eq!(new.close(file), CARD);
        assert_eq!(on_card(&card), ["100MEDIA", "100MEDIA/a.MP4"]);
        assert_eq!(read(&card, "100MEDIA/a.MP4"), b"0123456789");
        // from the start it works
        assert_eq!(new.copy(name, 5, b"whole"), OK);
        assert_eq!(
            new.delete("new.MP4"),
            if name == A { NOT_FOUND } else { OK }
        );
    }
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"whole");
}

#[test]
fn what_is_there_is_replaced_only_when_asked() {
    let card = Folder::new("conn-replace");
    let mut client = may_change(&card);
    assert_eq!(client.copy(A, 2, b"new"), EXISTS);
    let file = client.open(A, WRITES, 1).unwrap();
    assert_eq!(client.write(file, 10, b"more"), OK);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"0123456789");
    assert_eq!(client.close(file), OK);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"0123456789more");
    // a long one is replaced as a whole, or not at all
    let long = vec![7; 1_100_000];
    card.write("DCIM/long.MP4", &long);
    let file = client.open("long.MP4", WRITES, 1).unwrap();
    assert_eq!(client.write(file, 3, b"new"), DENIED);
    assert_eq!(client.set(file, 20, Out::default().long(4)), DENIED);
    assert_eq!(client.close(file), OK);
    assert!(read(&card, "long.MP4") == long);
    assert_eq!(client.delete("long.MP4"), OK);
    assert_eq!(client.copy(A, 5, b"new"), OK);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"new");
    // opened, emptied, written: as macOS does it
    let file = client.open(A, WRITES, 1).unwrap();
    assert_eq!(client.set(file, 20, Out::default().long(0)), OK);
    assert_eq!(client.write(file, 0, b"newer"), OK);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"new");
    assert_eq!(client.close(file), OK);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"newer");

    assert_eq!(client.copy("b.MP4", 2, b"b"), OK);
    assert_eq!(client.rename("b.MP4", A, false), EXISTS);
    assert_eq!(client.rename("b.MP4", A, true), OK);
    assert_eq!(client.rename(A, "100MEDIA\\A.mp4", false), OK);
    assert_eq!(on_card(&card), ["100MEDIA", "100MEDIA/A.mp4"]);
    assert_eq!(read(&card, "100MEDIA/A.mp4"), b"b");
}

#[test]
fn folders_and_deleting() {
    let card = Folder::new("conn-delete");
    let mut client = may_change(&card);
    let folder = |client: &mut Client, name: &str| {
        let mut body = Client::open_body(name, WRITES, 2).0;
        body[40] = 1;
        client.ask(5, Out(body)).0
    };
    for name in ["x", "x\\y", "x\\y\\z"] {
        assert_eq!(folder(&mut client, name), OK);
    }
    assert_eq!(folder(&mut client, "x\\y\\z\\deep"), DENIED);
    assert_eq!(folder(&mut client, "X"), EXISTS);
    assert_eq!(client.delete("x"), NOT_EMPTY);
    assert_eq!(client.rename("x", "x\\y\\x", false), DENIED);
    assert_eq!(client.rename("x\\y", "why", false), OK);
    assert_eq!(client.delete("why\\z"), OK);
    assert_eq!(client.delete("why"), OK);
    assert_eq!(client.delete("x"), OK);
    assert_eq!(client.delete(""), DENIED);
    assert_eq!(client.delete(A), OK);
    assert_eq!(on_card(&card), ["100MEDIA"]);
}

#[test]
fn names_that_are_refused() {
    let card = Folder::new("conn-names");
    let mut client = may_change(&card);
    std::os::unix::fs::symlink(card.path("outside"), card.path("DCIM/leak")).unwrap();
    let long = "x".repeat(256);
    let before = on_card(&card);
    for bad in [
        "..\\new",
        "100MEDIA\\..\\..\\new",
        ".tg-copy-1-1",
        ".",
        ".a:b",
        ".hidden\\new",
        ".end.",
        "a:b",
        "a?",
        "a*",
        "a|b",
        "a<b",
        "a\"b",
        "end.",
        "end ",
        "a/b",
        "none\\new",
        "leak",
        "a.MP4\\new",
        "100MEDIA\\a.MP4\\new",
        &long,
        "tab\t",
    ] {
        for way in [0, 2, 3, 5] {
            assert_ne!(client.copy(bad, way, b"x"), OK, "{bad} {way}");
        }
        assert_ne!(client.rename(A, bad, true), OK, "{bad}");
    }
    assert_eq!(on_card(&card), before);
    assert_eq!(std::fs::read(card.path("outside")).unwrap(), b"secret");
    // what macOS leaves everywhere is taken, and not kept
    for litter in [".DS_Store", "100MEDIA\\._a.MP4"] {
        assert_eq!(client.copy(litter, 5, b"notes"), OK);
        // for a moment it can be read again
        let file = client.open(litter, READS, 1).unwrap();
        let (status, answer) = client.ask(8, Client::read_body(file, 0, 9));
        assert_eq!((status, part(&answer, 80, 5)), (OK, Some(&b"notes"[..])));
        assert_eq!(client.close(file), OK);
        assert_eq!(client.delete(litter), OK);
        assert_eq!(client.open(litter, READS, 1), Err(NOT_FOUND));
    }
    assert_eq!(on_card(&card), before);
}

/// As `ditto` and rsync copy.
#[test]
fn a_copy_under_a_hidden_name_that_is_renamed() {
    let card = Folder::new("conn-hidden");
    let mut client = may_change(&card);
    for (to, replace) in [("100MEDIA\\new.MP4", false), (A, true)] {
        assert_eq!(client.copy("100MEDIA\\.BC.T_x", 2, b"whole"), OK);
        // the client heard that all is well: it is safe on the card, whatever comes next
        assert_eq!(read(&card, "100MEDIA/.BC.T_x"), b"whole");
        let file = client.open("100MEDIA\\.BC.T_x", READS, 1).unwrap();
        let (status, answer) = client.ask(8, Client::read_body(file, 0, 9));
        assert_eq!((status, part(&answer, 80, 5)), (OK, Some(&b"whole"[..])));
        assert_eq!(client.close(file), OK);
        assert_eq!(
            client.rename("100MEDIA\\.BC.T_x", "100MEDIA\\.other", false),
            OK
        );
        assert_eq!(client.open("100MEDIA\\.BC.T_x", READS, 1), Err(NOT_FOUND));
        if replace {
            assert_eq!(client.rename("100MEDIA\\.other", to, false), EXISTS);
        }
        assert_eq!(client.rename("100MEDIA\\.other", to, replace), OK);
        assert_eq!(read(&card, &to.replace('\\', "/")), b"whole");
        assert_eq!(client.open("100MEDIA\\.other", READS, 1), Err(NOT_FOUND));
    }
    let all = ["100MEDIA", "100MEDIA/a.MP4", "100MEDIA/new.MP4"];
    assert_eq!(on_card(&card), all);
    // one that is deleted, and one that never gets another name
    assert_eq!(client.copy(".gone", 2, b"x"), OK);
    assert_eq!(client.delete(".gone"), OK);
    assert_eq!(on_card(&card), all);
    // nobody renames it, and the server ends
    assert_eq!(client.copy(".left", 2, b"x"), OK);
    drop(client);
    let mut client = may_change(&card);
    changes::sweep(&client.share.files);
    assert_eq!(read(&card, ".left"), b"x");
    // what others hid stays unknown
    for way in [1, 4] {
        assert_eq!(client.open(".left", WRITES, way), Err(NOT_FOUND));
    }
    assert_eq!(client.copy(".left", 5, b"y"), EXISTS);
    // one that breaks off
    let file = client.open(".half", WRITES, 2).unwrap();
    assert_eq!(client.write(file, 0, b"half"), OK);
    drop(client);
    assert_eq!(on_card(&card).len(), 4);
    // a recording is not hidden
    let mut client = may_change(&card);
    assert_eq!(client.rename(A, ".hidden", false), BAD_NAME);
}

/// Another computer renamed or replaced the file meanwhile.
#[test]
fn only_the_file_that_was_opened_is_deleted_or_renamed() {
    let card = Folder::new("conn-still");
    let mut client = may_change(&card);
    let file = client.open(A, WRITES, 1).unwrap();
    assert_eq!(client.set(file, 13, Out::default().byte(1)), OK);
    card.write("DCIM/100MEDIA/a.MP4", b"another recording");
    assert_eq!(client.close(file), CLOSED);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"another recording");
    let file = client.open(A, WRITES, 1).unwrap();
    card.write("DCIM/100MEDIA/a.MP4", b"a third one");
    assert_eq!(client.set(file, 13, Out::default().byte(1)), CLOSED);
    assert_eq!(
        client.set(file, 10, Client::new_name("b.MP4", false)),
        CLOSED
    );
    assert_eq!(client.close(file), OK);
    // its own change of the time does not count
    let (one, other) = (
        client.open(A, WRITES, 1).unwrap(),
        client.open(A, WRITES, 1).unwrap(),
    );
    let time = Out::default()
        .long(0)
        .long(0)
        .long(133_000_000_000_000_000)
        .long(0)
        .long(0);
    assert_eq!(client.set(one, 4, time), OK);
    assert_eq!(client.set(other, 13, Out::default().byte(1)), OK);
    assert_eq!(client.close(other), OK);
    assert_eq!(client.close(one), OK);
    assert_eq!(on_card(&card), ["100MEDIA"]);
}

#[test]
fn everybody_hears_that_a_copy_failed() {
    let card = Folder::new("conn-all-hear");
    let mut client = may_change(&card);
    let one = client.open("new.MP4", WRITES, 2).unwrap();
    let other = client.open("new.MP4", WRITES, 1).unwrap();
    assert_eq!(client.write(one, 1 << 40, b"far"), NOT_SUPPORTED);
    assert_eq!(client.close(one), NOT_SUPPORTED);
    assert_eq!(client.close(other), NOT_SUPPORTED);
    assert_eq!(on_card(&card), ["100MEDIA", "100MEDIA/a.MP4"]);
}

/// Home's player, a preview that is made, another copy.
#[test]
fn what_another_program_has_open_stays() {
    let card = Folder::new("conn-open-there");
    let mut client = may_change(&card);
    std::fs::create_dir_all(card.path("proc/1/fd")).unwrap();
    std::os::unix::fs::symlink(card.path("DCIM/100MEDIA/a.MP4"), card.path("proc/1/fd/3")).unwrap();
    assert_eq!(client.delete(A), IN_USE);
    assert_eq!(client.rename(A, "b.MP4", false), IN_USE);
    assert_eq!(client.rename("100MEDIA", "200MEDIA", false), IN_USE);
    assert_eq!(client.copy(A, 5, b"new"), IN_USE);
    assert_eq!(client.copy("b.MP4", 2, b"b"), OK);
    assert_eq!(client.rename("b.MP4", A, true), IN_USE);
    // it is opened while a copy is on its way
    std::fs::remove_file(card.path("proc/1/fd/3")).unwrap();
    let file = client.open(A, WRITES, 5).unwrap();
    assert_eq!(client.write(file, 0, b"new"), OK);
    std::os::unix::fs::symlink(card.path("DCIM/100MEDIA/a.MP4"), card.path("proc/1/fd/3")).unwrap();
    assert_eq!(client.close(file), IN_USE);
    assert_eq!(read(&card, "100MEDIA/a.MP4"), b"0123456789");
    assert_eq!(on_card(&card), ["100MEDIA", "100MEDIA/a.MP4", "b.MP4"]);
}

#[test]
fn broken_changes_never_crash_and_stay_inside() {
    let card = Folder::new("conn-broken-write");
    let mut client = may_change(&card);
    let round = |client: &mut Client| {
        let file = client.open("new.MP4", WRITES, 5).unwrap();
        let write = Out::default()
            .short(49)
            .short(112)
            .int(4)
            .long(0)
            .long(file)
            .long(file)
            .zeros(16)
            .put(b"abcd");
        [
            (9, write),
            (
                17,
                Client::set_body(file, 10, Client::new_name("100MEDIA\\c.MP4", true)),
            ),
            (17, Client::set_body(file, 20, Out::default().long(9))),
            (
                17,
                Client::set_body(
                    file,
                    4,
                    Out::default().long(1).long(1).long(1).long(1).long(0),
                ),
            ),
            (17, Client::set_body(file, 13, Out::default().byte(1))),
            (5, Client::open_body("100MEDIA\\d.MP4", WRITES, 5)),
            (
                6,
                Out::default()
                    .short(24)
                    .short(0)
                    .int(0)
                    .long(file)
                    .long(file),
            ),
        ]
    };
    for which in 0..7 {
        for n in 0..60 {
            let (command, body) = round(&mut client).into_iter().nth(which).unwrap();
            let message = client.message(command, &body.0);
            let mut ended = false;
            for mut bad in damaged(&message, 8 + n % 5) {
                client.sign(&mut bad);
                ended |= client.hear(&bad).is_err();
            }
            if ended || client.conn.is_full() || n % 10 == 0 {
                client = may_change(&card);
            }
            // all of them can be open at once
            client.conn.let_go_of_all();
        }
    }
    assert_eq!(std::fs::read(card.path("outside")).unwrap(), b"secret");
    let mut around: Vec<_> = std::fs::read_dir(card.path(""))
        .unwrap()
        .map(|f| f.unwrap().file_name())
        .collect();
    around.sort_unstable();
    assert_eq!(around, ["DCIM", "outside", "proc"]);
}
