//! The core in the folders of an installed version says which one it is.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, thread};

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn it_says_the_installed_version_right_after_the_greeting() {
    let dir = std::env::temp_dir().join(format!("p{}", std::process::id()));
    let ours = dir.join("v1/mods/screencast");
    for folder in [
        ours.join("bin"),
        ours.join("assets"),
        dir.join("data/tinkerglass/log"),
    ] {
        fs::create_dir_all(folder).unwrap();
    }
    let program = ours.join("bin/tinkerglass_core");
    fs::copy(env!("CARGO_BIN_EXE_tinkerglass_core"), &program).unwrap();
    fs::write(
        dir.join("v1/index"),
        "tinkerglass-index 1\nversion 1.2.3-dev\nid 00000000\n",
    )
    .unwrap();
    let _core = Running(
        Command::new(&program)
            .arg(&dir)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );

    let end = Instant::now() + Duration::from_secs(15);
    let stream = loop {
        match UnixStream::connect(dir.join("data/tinkerglass/run/core/core.sock")) {
            Ok(stream) => break stream,
            Err(e) => assert!(Instant::now() < end, "{e}"),
        }
        thread::sleep(Duration::from_millis(10));
    };
    let lines: Vec<String> = BufReader::new(stream)
        .lines()
        .take(3)
        .map(Result::unwrap)
        .collect();
    let name = include_str!("../../package/NAME").trim();
    assert_eq!(
        lines,
        [
            "tg-core\t1".into(),
            format!("product\t{name}\t1.2.3-dev"),
            "state".into()
        ]
    );
    drop(_core);
    fs::remove_dir_all(dir).unwrap();
}
