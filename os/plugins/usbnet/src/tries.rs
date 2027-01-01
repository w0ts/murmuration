//! A module of the kernel can bring the whole goggles down, or make them hang, and they would do it again at each start. So the start of the
//! goggles is written down before the module goes in, and only an end in good order takes it back: the adapter was taken out. Whatever else ends
//! that start, a crash with a record, a hang without one, a pulled battery or a power-off that nobody told us of: it is not tried any more until
//! the user wants it again. Nobody can tell a hang from a power-off afterwards.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The start of the goggles in which USB is just being changed: a program that ended in the middle, and the goggles did not.
const FILE: &str = "tries";
/// The start of the goggles in which the adapter is in USB, or on its way there.
const IN: &str = "in";
const BOOT: &str = "proc/sys/kernel/random/boot_id";
/// Each time the computer loses `adb` for a moment: something is wrong that adding it does not mend.
const ADDS: &str = "adds";
const MOST_ADDS: usize = 5;

pub struct Tries {
    folder: PathBuf,
    boot: String,
}

impl Tries {
    pub fn new(root: &Path, folder: &Path) -> Self {
        let boot = fs::read_to_string(root.join(BOOT)).unwrap_or_default();
        Tries {
            folder: folder.into(),
            boot: boot.trim().into(),
        }
    }

    /// The starts of the goggles in this file, each a line. One that is there and cannot be read counts as another start.
    fn starts(&self, file: &str) -> Vec<String> {
        match fs::read(self.folder.join(file)) {
            Ok(all) => {
                let all = String::from_utf8_lossy(&all);
                if file == IN && all.trim().is_empty() {
                    // it is never written like that
                    return vec!["empty".into()];
                }
                all.lines().map(|l| l.trim().to_string()).collect()
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => vec![],
            Err(e) => vec![format!("not to be read: {e}")],
        }
    }

    /// Before the module goes in: from now on only [`Self::is_out`] is an end in good order. `Err`: it must not go in.
    pub fn enters(&self) -> Result<(), String> {
        let done = self.put(IN, &self.boot);
        done.map_err(|e| format!("cannot be written down: {e}"))
    }

    /// The adapter is out of USB. Not what an earlier start left.
    pub fn is_out(&self) {
        if self.starts(IN) != [self.boot.as_str()] {
            return;
        }
        if let Err(e) = gone(&self.folder.join(IN)) {
            eprintln!("that it is out of USB is not written down: {e}");
        }
    }

    /// An earlier start of the goggles did not end in good order. Only the user changes that.
    pub fn is_spent(&self) -> bool {
        let all = [self.starts(FILE), self.starts(IN)].concat();
        all.iter().any(|start| *start != self.boot)
    }

    /// The user wants it again. What is written down of this start of the goggles stays.
    pub fn forget(&self) -> io::Result<()> {
        for file in [FILE, IN] {
            if self.starts(file).contains(&self.boot) {
                self.put(file, &self.boot)?;
            } else {
                gone(&self.folder.join(file))?;
            }
        }
        if self.adds().is_err() {
            gone(&self.folder.join(ADDS))?;
        }
        Ok(())
    }

    fn is_held(&self) -> bool {
        self.starts(FILE).contains(&self.boot)
    }

    pub fn may(&self) -> Result<(), String> {
        if self.boot.is_empty() {
            return Err("this start of the goggles has no number".into());
        }
        if self.is_held() {
            // the program ended in the middle, and the goggles did not
            return Err("already tried since power-on".into());
        }
        if self.is_spent() {
            return Err("goggles went off with the adapter in USB".into());
        }
        Ok(())
    }

    /// On the storage before anything happens. A start of the goggles counts once, however often it is tried in it.
    pub fn begin(&self) -> Result<(), String> {
        if self.is_held() {
            return Ok(());
        }
        let text = [self.starts(FILE), vec![self.boot.clone()]].concat();
        let done = self.put(FILE, &text.join("\n"));
        done.map_err(|e| format!("cannot be written down: {e}"))
    }

    /// The goggles are still there after the change. What an earlier start left stays.
    pub fn survived(&self) {
        if !self.is_held() {
            return;
        }
        let mut others = self.starts(FILE);
        others.retain(|start| *start != self.boot);
        if let Err(e) = self.put(FILE, &others.join("\n")) {
            eprintln!("the try stays written down: {e}");
        }
    }

    fn adds(&self) -> io::Result<String> {
        match fs::read_to_string(self.folder.join(ADDS)) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
            all => all,
        }
    }

    /// Counts one more since the goggles were switched on.
    pub fn count(&self) -> Result<(), String> {
        let all = self.adds();
        let all = all.map_err(|e| format!("number of tries unknown: {e}"))?;
        let ours = all.lines().filter(|l| *l == self.boot).count();
        if ours >= MOST_ADDS {
            return Err(format!("added {MOST_ADDS} times since power-on"));
        }
        let text = vec![self.boot.as_str(); ours + 1].join("\n");
        let kept = self.put(ADDS, &text);
        kept.map_err(|e| format!("cannot be counted: {e}"))
    }

    fn put(&self, name: &str, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.folder)?;
        let new = self.folder.join(format!("{name}.new"));
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        fs::rename(new, self.folder.join(name))?;
        File::open(&self.folder)?.sync_all()
    }
}

fn gone(file: &Path) -> io::Result<()> {
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Goggles(PathBuf);

    impl Goggles {
        fn new(name: &str) -> Self {
            let root =
                std::env::temp_dir().join(format!("tg-usbnet-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&root);
            Goggles(root)
        }
        /// They are switched on: the start with this number.
        fn start(&self, boot: &str) -> Tries {
            let file = self.0.join(BOOT);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, format!("{boot}\n")).unwrap();
            Tries::new(&self.0, &self.0.join("kept"))
        }
    }

    impl Drop for Goggles {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// As [`crate::work::Work`] brings it in.
    fn goes_in(tries: &Tries) {
        tries.may().unwrap();
        tries.begin().unwrap();
        tries.enters().unwrap();
    }

    #[test]
    fn goggles_that_went_off_in_a_try_are_left_alone() {
        let goggles = Goggles::new("try");
        let first = goggles.start("a");
        goes_in(&first);
        assert!(goggles.start("a").may().is_err(), "only once in a start");
        assert!(!goggles.start("a").is_spent(), "but no end of the goggles");
        for boot in ["b", "c"] {
            let why = goggles.start(boot).may().unwrap_err();
            assert!(why.contains("went off with the adapter"), "{why}");
            assert!(goggles.start(boot).is_spent());
        }
        // one that has nothing to take back takes nothing back, nor one that takes a rest of it out
        let other = goggles.start("d");
        other.survived();
        other.is_out();
        other.begin().unwrap();
        other.survived();
        assert!(goggles.start("d").is_spent());
        // the user switched it off and on
        goggles.start("d").forget().unwrap();
        goes_in(&goggles.start("d"));
    }

    /// Each try was well, and an hour later the goggles hang. Nothing in them has a record of that.
    #[test]
    fn a_hang_without_a_record_counts() {
        let goggles = Goggles::new("hang");
        let tries = goggles.start("a");
        goes_in(&tries);
        tries.survived();
        // the program alone started again
        assert!(goggles.start("a").may().is_ok() && !goggles.start("a").is_spent());
        assert!(goggles.start("b").is_spent() && goggles.start("b").may().is_err());
        goggles.start("b").forget().unwrap();
        goggles.start("b").may().unwrap();
    }

    #[test]
    fn only_an_end_in_good_order_does_not_count() {
        let goggles = Goggles::new("order");
        for boot in ["a", "b", "c"] {
            let tries = goggles.start(boot);
            goes_in(&tries);
            tries.survived();
            tries.is_out();
        }
        goggles.start("d").may().unwrap();
    }

    /// The user switches it off and on while it is still in USB, because somebody uses that: a hang after it counts.
    #[test]
    fn what_is_in_now_is_not_forgotten() {
        let goggles = Goggles::new("now");
        let tries = goggles.start("a");
        goes_in(&tries);
        tries.survived();
        tries.forget().unwrap();
        assert!(goggles.start("b").is_spent());
    }

    /// Rather no adapter than one that nobody knows of at the next start.
    #[test]
    fn what_cannot_be_written_or_read_counts() {
        let goggles = Goggles::new("broken");
        goggles.start("a").may().unwrap();
        assert!(goggles.start("").may().is_err(), "no number");
        let tries = goggles.start("a");
        fs::create_dir_all(goggles.0.join("kept").join(IN)).unwrap();
        assert!(tries.enters().is_err());
        assert!(tries.is_spent());
    }

    /// A full or damaged storage. The user's switch mends it.
    #[test]
    fn a_damaged_note_counts() {
        let goggles = Goggles::new("damaged");
        let tries = goggles.start("a");
        goes_in(&tries);
        tries.survived();
        let kept = goggles.0.join("kept");
        fs::write(kept.join(IN), "").unwrap();
        assert!(goggles.start("b").may().is_err(), "an empty one");
        fs::write(kept.join(ADDS), [0xff]).unwrap();
        let tries = goggles.start("b");
        assert!(tries.count().is_err(), "how often is not known");
        tries.forget().unwrap();
        tries.may().unwrap();
        tries.count().unwrap();
    }

    #[test]
    fn it_is_not_added_without_an_end() {
        let goggles = Goggles::new("adds");
        let counts = goggles.start("e");
        for _ in 0..MOST_ADDS {
            counts.count().unwrap();
        }
        assert!(counts.count().is_err());
        goggles.start("f").count().unwrap();
    }
}
