//! The word in the link for players that cannot log in. It is as good as a password: it is in no log and no status, and its file is not
//! where tinkerglass's report looks.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::OFlags;
use tg_sys::spare;

use crate::rules::Picture;

/// Below `/` of the goggles. A report leaves out all that begin with `link` (forks/tinkerglass, diagnostics.ts).
fn file(root: &Path, picture: Picture) -> PathBuf {
    let folder = root.join("data/tinkerglass/data/share");
    folder.join(match picture {
        Picture::View => "link",
        Picture::Feed => "link-feed",
    })
}

const BOOT: &str = "proc/sys/kernel/random/boot_id";
/// In place of the start for which it counts.
const LASTING: &str = "lasting";
/// Without those that look alike.
const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
/// 59 bits: at the door's one try in two seconds nobody finds it.
const LENGTH: usize = 12;

pub struct Link {
    file: PathBuf,
    boot: String,
    word: String,
}

impl Link {
    /// The one from before, while it still counts, else a new one. `Err`: it is not kept, and why.
    pub fn open(
        root: &Path,
        picture: Picture,
        lasting: bool,
    ) -> io::Result<(Self, io::Result<()>)> {
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        let mut link = Link {
            file: file(root, picture),
            boot: boot.trim().into(),
            word: String::new(),
        };
        link.word = match link.read() {
            Some(word) => word,
            None => random()?,
        };
        let kept = link.keep(lasting);
        Ok((link, kept))
    }

    pub fn word(&self) -> &str {
        &self.word
    }

    /// The one before ends.
    pub fn renew(&mut self, lasting: bool) -> io::Result<()> {
        self.word.clear();
        let kept = random().and_then(|word| {
            self.word = word;
            self.keep(lasting)
        });
        // without room for the new one the old one must not come back when this service begins again
        kept.or_else(|e| remove(&self.file).and(Err(e)))
    }

    /// Until the goggles start again, or until the user wants another one.
    pub fn keep(&self, lasting: bool) -> io::Result<()> {
        let until = if lasting { LASTING } else { &self.boot };
        let text = format!("{until}\n{}\n", self.word);
        let part = self.file.with_extension("new");
        spare::save(&self.file, text.len(), || {
            if let Some(folder) = self.file.parent() {
                DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(folder)?;
            }
            // a link in its place would lead the write elsewhere
            let mut file = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .custom_flags(OFlags::NOFOLLOW.bits() as i32)
                .open(&part)?;
            file.write_all(text.as_bytes())?;
            fs::rename(&part, &self.file)
        })
    }

    /// Nothing opens with it any more.
    pub fn forget(root: &Path, picture: Picture) -> io::Result<()> {
        remove(&file(root, picture))
    }

    fn read(&self) -> Option<String> {
        let text = fs::read_to_string(&self.file).ok()?;
        let mut lines = text.lines();
        let until = lines.next()?;
        let word = lines.next()?;
        let counts = until == LASTING || !self.boot.is_empty() && until == self.boot;
        let is_word = word.len() == LENGTH && word.bytes().all(|c| LETTERS.contains(&c));
        (counts && is_word).then(|| word.into())
    }
}

fn remove(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Every letter is looked at, so the time it takes does not tell where the first wrong one is.
pub fn is_same(ours: &str, sent: &[u8]) -> bool {
    let letters = ours.bytes().zip(sent);
    let wrong = letters.fold(0, |wrong, (a, b)| wrong | (a ^ b));
    std::hint::black_box(wrong) == 0 && ours.len() == sent.len() && !ours.is_empty()
}

fn random() -> io::Result<String> {
    let mut source = File::open("/dev/urandom")?;
    let mut text = String::new();
    // a byte above the last whole round would make the first letters more likely
    let whole = u8::MAX - u8::MAX % LETTERS.len() as u8;
    while text.len() < LENGTH {
        let mut one = [0];
        source.read_exact(&mut one)?;
        if one[0] < whole {
            text.push(LETTERS[usize::from(one[0]) % LETTERS.len()].into());
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use super::*;
    use crate::testing::Goggles;

    const FILE: &str = "data/tinkerglass/data/share/link";

    fn word(g: &Goggles, lasting: bool) -> String {
        let (link, kept) = Link::open(g.root(), Picture::View, lasting).unwrap();
        kept.unwrap();
        link.word().into()
    }

    #[test]
    fn it_ends_with_the_restart_unless_it_is_lasting() {
        let g = Goggles::new("link");
        let first = word(&g, false);
        assert_eq!(first.len(), LENGTH);
        assert_eq!(word(&g, false), first, "only the service began anew");
        g.write(BOOT, "another-start\n");
        let second = word(&g, false);
        assert_ne!(second, first);
        assert_eq!(word(&g, true), second);
        g.write(BOOT, "a-third-start\n");
        assert_eq!(word(&g, true), second);
        // lasting no more: from now on it counts for this start
        assert_eq!(word(&g, false), second);
        g.write(BOOT, "a-fourth-start\n");
        assert_ne!(word(&g, false), second);
        let mode = fs::metadata(file(g.root(), Picture::View)).unwrap().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn each_picture_has_its_own() {
        let g = Goggles::new("two");
        let of = |picture| Link::open(g.root(), picture, true).unwrap().0;
        let (view, feed) = (of(Picture::View), of(Picture::Feed));
        assert_ne!(view.word(), feed.word());
        Link::forget(g.root(), Picture::View).unwrap();
        assert_eq!(of(Picture::Feed).word(), feed.word());
        assert_ne!(of(Picture::View).word(), view.word());
    }

    #[test]
    fn a_new_one_ends_the_old_one() {
        let g = Goggles::new("renew");
        let (mut link, _) = Link::open(g.root(), Picture::View, true).unwrap();
        let old = link.word().to_string();
        link.renew(true).unwrap();
        assert_ne!(link.word(), old);
        assert_eq!(word(&g, true), link.word());
        Link::forget(g.root(), Picture::View).unwrap();
        Link::forget(g.root(), Picture::View).unwrap();
        assert_ne!(word(&g, true), link.word());
    }

    #[test]
    fn the_old_one_does_not_come_back_when_the_new_one_is_not_kept() {
        let g = Goggles::new("full");
        let (mut link, _) = Link::open(g.root(), Picture::View, true).unwrap();
        let old = link.word().to_string();
        // it cannot be written
        fs::create_dir(file(g.root(), Picture::View).with_extension("new")).unwrap();
        assert!(link.renew(true).is_err());
        assert!(!link.word().is_empty() && link.word() != old);
        assert!(!file(g.root(), Picture::View).exists());
    }

    #[test]
    fn a_damaged_file_or_no_start_counts_as_none() {
        let g = Goggles::new("damaged");
        for text in [
            "",
            "lasting",
            "lasting\nshort\n",
            "lasting\nABCDEFGHJKMN\n",
            "\nabcdefghjkmn\n",
        ] {
            g.write(FILE, text);
            assert_ne!(word(&g, true), "abcdefghjkmn", "{text:?}");
        }
        g.write(BOOT, "");
        g.write(FILE, "\nabcdefghjkmn\n");
        assert_ne!(word(&g, false), "abcdefghjkmn");
    }

    #[test]
    fn only_the_whole_word() {
        assert!(is_same("abc", b"abc"));
        for wrong in [&b""[..], b"ab", b"abd", b"abcd"] {
            assert!(!is_same("abc", wrong));
        }
        assert!(!is_same("", b""), "without a word nobody comes in");
    }
}
