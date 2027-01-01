//! Reading the display's lists. It writes them for everybody who asks at once into the same place, so a text can have a piece of another
//! one in it. What is wrong once is right a moment later (measured on 30 December: 8 of 8 times).

use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

use crate::display::video_user;

/// The lists have 1 to 6 KB. Asked for in one piece the display writes them once; the standard library begins with 32 bytes.
const ROOM: usize = 16 << 10;
const TRIES: u32 = 4;
/// The other reader is done by then.
const PAUSE: Duration = Duration::from_micros(200);

pub fn whole(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let (mut bytes, mut n) = (vec![0; ROOM], 0);
    loop {
        if n == bytes.len() {
            bytes.resize(n * 2, 0);
        }
        match file.read(&mut bytes[n..]) {
            Ok(0) => break,
            Ok(more) => n += more,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    bytes.truncate(n);
    String::from_utf8(bytes).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// The display's answers, each when the one before was no use.
fn answers(
    read: &mut dyn FnMut() -> Option<String>,
) -> impl Iterator<Item = Option<Option<u32>>> + '_ {
    (0..TRIES).map(move |n| {
        if n > 0 {
            sleep(PAUSE);
        }
        video_user(&read()?)
    })
}

/// The program that has the video, from the first list that says so or that nobody has it.
pub fn user(read: &mut dyn FnMut() -> Option<String>) -> Option<u32> {
    answers(read).flatten().next().flatten()
}

/// "No" has to be said twice: a number can be cut short, and then it looks like another program's.
pub fn is_user(program: u32, read: &mut dyn FnMut() -> Option<String>) -> bool {
    let mut noes = 0;
    for said in answers(read).flatten() {
        if said == Some(program) {
            return true;
        }
        noes += 1;
        if noes == 2 {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: &str = "plane 4 - video: order  0, used by pid 5694";

    fn status(line: &str) -> String {
        format!("DISP USERS: 11\nVOP 0 - vop_lcdc0:\n\t{line}\n\tplane 5 -  gfx0: order  2, used by pid 3013\nVOP 1 - vop_lcdc1:\n\tplane 4 - video: unused\n")
    }

    /// Answers one after the other, the last one again and again. And how often it was asked.
    fn ask<T>(lines: &[&str], of: impl Fn(&mut dyn FnMut() -> Option<String>) -> T) -> (T, usize) {
        let mut n = 0;
        let got = of(&mut || {
            n += 1;
            Some(status(lines[(n - 1).min(lines.len() - 1)]))
        });
        (got, n)
    }

    #[test]
    fn a_half_written_list_is_read_again() {
        for torn in [
            "plane 4 - video: offlin 0, used by pid 5694",
            "plane 4 - video: order  0, used by",
            "plane 4 - video: order  0, used by pid 5694 - gfx0",
            "plane 4 - vid",
            "",
        ] {
            assert_eq!(ask(&[torn, HERE], user), (Some(5694), 2), "{torn}");
            let is = |read: &mut dyn FnMut() -> Option<String>| is_user(5694, read);
            assert_eq!(ask(&[torn, HERE], is), (true, 2), "{torn}");
            assert_eq!(ask(&[torn, torn, torn, HERE], is), (true, 4), "{torn}");
            // it stays so: another firmware
            assert_eq!(ask(&[torn], is), (false, 4), "{torn}");
            assert_eq!(ask(&[torn], user), (None, 4), "{torn}");
        }
    }

    #[test]
    fn a_number_cut_short_is_no_other_program() {
        let cut = "plane 4 - video: order  0, used by pid 569";
        let is = |read: &mut dyn FnMut() -> Option<String>| is_user(5694, read);
        assert_eq!(ask(&[cut, HERE], is), (true, 2));
    }

    #[test]
    fn gone_for_real_is_said_twice() {
        let is = |read: &mut dyn FnMut() -> Option<String>| is_user(5694, read);
        for gone in [
            "plane 4 - video: unused",
            "plane 4 - video: order -1, used by pid 5694",
            "plane 4 - video: order  0, used by pid 951",
        ] {
            assert_eq!(ask(&[gone], is), (false, 2), "{gone}");
            assert_eq!(ask(&["plane 4 - video: offl", gone], is), (false, 3));
        }
        assert_eq!(ask(&[HERE], is), (true, 1));
        let mut nothing = || None;
        assert!(!is_user(5694, &mut nothing) && user(&mut nothing).is_none());
    }

    #[test]
    fn a_long_list_comes_whole() {
        let path = std::env::temp_dir().join(format!("tg-whole-{}", std::process::id()));
        let long = status(HERE).repeat(200);
        std::fs::write(&path, &long).unwrap();
        assert_eq!(whole(&path).unwrap(), long);
        std::fs::remove_file(&path).unwrap();
        assert!(whole(&path).is_err());
    }
}
