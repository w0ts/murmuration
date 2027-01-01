//! With a made-up PC Display: a script for its process, and this test for its connection.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::thread::JoinHandle;

use super::*;
use crate::testing::Folder;

const SCRIPT: &str = "#!/bin/sh
echo $$ > \"$TG_RUN_DIR/ready.new\" && mv \"$TG_RUN_DIR/ready.new\" \"$TG_RUN_DIR/ready\"
while [ ! -e \"$TG_RUN_DIR/end\" ]; do sleep 0.02; done
exit \"$(cat \"$TG_RUN_DIR/end\")\"
";

/// Written by another process: while ours has it open for that, a test beside this one may start a program, which has it open too
/// for a moment. Then the system does not start it ("Text file busy").
fn program(folder: &Folder, script: &str) -> PathBuf {
    let text = folder.put("script", script);
    fs::set_permissions(&text, fs::Permissions::from_mode(0o755)).unwrap();
    let program = folder.0.join("program");
    let copied = Command::new("cp").arg(text).arg(&program).status();
    assert!(copied.unwrap().success());
    program
}

struct Fake {
    folder: Folder,
    bridge: Bridge,
    listener: UnixListener,
}

fn fake(name: &str) -> Fake {
    fake_with(name, SCRIPT)
}

fn fake_with(name: &str, script: &str) -> Fake {
    let folder = Folder::new(name);
    let program = program(&folder, script);
    // paths of sockets are short: not below the build's folder
    let run = folder.0.join("run");
    fs::create_dir_all(run.join("pcdisplay")).unwrap();
    let listener = UnixListener::bind(run.join("pcdisplay/stream.sock")).unwrap();
    Fake {
        folder,
        bridge: Bridge {
            program,
            run,
            hurry: Arc::default(),
        },
        listener,
    }
}

fn next(stream: &mut UnixStream) -> Option<Vec<u8>> {
    let mut head = [0; 4];
    stream.read_exact(&mut head).ok()?;
    let mut message = vec![0; u32::from_be_bytes(head) as usize];
    stream.read_exact(&mut message).ok()?;
    Some(message)
}

fn say(stream: &mut UnixStream, message: &[u8]) {
    let head = (message.len() as u32).to_be_bytes();
    stream.write_all(&[&head, message].concat()).unwrap();
}

impl Fake {
    /// Answers the setup with `status`, then takes messages until the end. `reports`: also that each picture is shown.
    fn serve(&self, status: u64, reports: bool) -> JoinHandle<Vec<Vec<u8>>> {
        let listener = self.listener.try_clone().unwrap();
        let end = self.bridge.run.join("pcdisplay/end");
        thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut got = vec![next(&mut stream).unwrap()];
            say(&mut stream, &message(59, &number(1, 4)));
            say(
                &mut stream,
                &message(wire::CONFIGURE_ACK, &number(1, status)),
            );
            while let Some(one) = next(&mut stream) {
                if let Some((_, Field::Bytes(video))) = Fields(&one).find(|f| f.0 == wire::VIDEO) {
                    if let (true, Some((1, Field::Number(time)))) = (reports, Fields(video).next())
                    {
                        say(&mut stream, &message(wire::FRAME, &number(1, time)));
                    }
                }
                let quits = one == message(wire::CONTROL, &number(1, wire::QUIT));
                got.push(one);
                if quits {
                    break;
                }
            }
            fs::write(end, "0").unwrap();
            got
        })
    }
}

#[test]
fn a_picture_goes_there_and_it_ends_with_us() {
    let fake = fake("br-ok");
    let served = fake.serve(0, true);
    let mut shown = fake.bridge.open(PANEL, &|| false).unwrap();
    for n in 0..40 {
        shown.show(&[0, 0, 0, 1, 0x65, n], n == 0).unwrap();
    }
    shown.still().unwrap();
    drop(shown);
    let got = served.join().unwrap();
    // number 1, and a setup without a window: H.264 on the whole panel
    assert_eq!(got[0], [10, 1, b'1', 0x8a, 4, 0]);
    assert_eq!(got.len(), 1 + 40 + 1 + 1);
    let picture = bytes(4, &[0, 0, 0, 1, 0x65, 7]);
    assert!(got[8].ends_with(&picture));
}

#[test]
fn other_sizes_get_a_window_in_the_middle() {
    let phone = Size {
        width: 498,
        height: 1080,
    };
    let window = [
        number(1, 711),
        number(3, 498),
        number(4, 1080),
        number(5, 2),
    ]
    .concat();
    let expected = message(wire::CONFIGURE, &bytes(3, &window));
    assert_eq!(configure(phone), expected);
}

#[test]
fn what_it_refuses_is_told() {
    let fake = fake("br-no");
    let served = fake.serve(3, true);
    let why = fake.bridge.open(PANEL, &|| false).err();
    let expected = "1920 x 1080 not supported (code 3)";
    assert_eq!(why, Some(Over::Broken(expected.into())));
    served.join().unwrap();
}

#[test]
fn back_is_told_apart_from_a_crash() {
    for (code, back) in [("0", true), ("1", false)] {
        let fake = fake(&format!("br-back{code}"));
        let listener = fake.listener.try_clone().unwrap();
        let end = fake.bridge.run.join("pcdisplay/end");
        let served = thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            next(&mut stream).unwrap();
            say(&mut stream, &message(wire::CONFIGURE_ACK, &[]));
            fs::write(end, code).unwrap();
        });
        let mut shown = fake.bridge.open(PANEL, &|| false).unwrap();
        served.join().unwrap();
        assert_eq!(shown.still(), Err(if back { Over::User } else { gone() }));
        drop(shown);
        assert!(fake.folder.0.exists());
    }
}

#[test]
fn one_that_never_reports_does_not_stop_the_picture() {
    let fake = fake("br-mute");
    let served = fake.serve(0, false);
    let mut shown = fake.bridge.open(PANEL, &|| false).unwrap();
    for n in 0..20 {
        shown.show(&[0, 0, 0, 1, 0x65, n], n == 0).unwrap();
    }
    drop(shown);
    assert_eq!(served.join().unwrap().len(), 1 + 20 + 1);
}

#[test]
fn without_the_program_the_reason_is_told() {
    let folder = Folder::new("br-none");
    let bridge = Bridge {
        program: "/does/not/exist".into(),
        run: folder.0.join("run"),
        hurry: Arc::default(),
    };
    let Err(Over::Broken(why)) = bridge.open(PANEL, &|| false).map(|_| ()) else {
        panic!("it opened");
    };
    assert!(why.starts_with("PC Display start failed"));
    assert!(folder.0.join("run/pcdisplay").is_dir());
}

/// Neither starts nor hears a word or a signal: the longest end there is.
const DEAF: &str = "#!/bin/sh
trap '' TERM
touch \"$TG_RUN_DIR/begun\"
while :; do sleep 0.05; done
";

#[test]
fn it_ends_in_time_while_it_starts() {
    let fake = fake_with("br-deaf", DEAF);
    let begun = fake.bridge.run.join("pcdisplay/begun");
    fake.bridge.hurry();
    let from = std::cell::Cell::new(None);
    let over = || {
        if from.get().is_none() && begun.exists() {
            from.set(Some(Instant::now()));
        }
        from.get().is_some()
    };
    let why = fake.bridge.open(PANEL, &over).err();
    let took = from.get().unwrap_or_else(|| panic!("{why:?}")).elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
}

#[test]
fn it_ends_in_time_without_an_answer_to_the_setup() {
    let fake = fake("br-silent");
    let listener = fake.listener.try_clone().unwrap();
    let (tell, asked) = std::sync::mpsc::channel();
    let served = thread::spawn(move || {
        let mut stream = listener.accept().unwrap().0;
        next(&mut stream).unwrap();
        tell.send(Instant::now()).unwrap();
        // the end of the connection
        while next(&mut stream).is_some() {}
    });
    fake.bridge.hurry();
    let from = std::cell::Cell::new(None);
    let over = || {
        from.set(from.get().or_else(|| asked.try_recv().ok()));
        from.get().is_some()
    };
    let why = fake.bridge.open(PANEL, &over).err();
    let took = from.get().unwrap_or_else(|| panic!("{why:?}")).elapsed();
    assert!(took < Duration::from_secs(3), "{took:?}");
    served.join().unwrap();
}
