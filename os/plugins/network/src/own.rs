//! The hotspot's own password: random, another one on each pair of goggles, made at the first use and kept.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use crate::system::{make_secrets_folder, remove, secrets, write_own};

/// In the folder for secrets. Older versions had it in the plugin's folder, which goes into tinkerglass's report.
const FILE: &str = "hotspot-password";
/// Without those that look alike.
const LETTERS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
const LENGTH: usize = 12;

/// `folder`: the plugin's own.
pub fn password(folder: &Path) -> io::Result<String> {
    let (new, old) = (secrets(folder), folder.join(FILE));
    make_secrets_folder(&new)?;
    let file = new.join(FILE);
    let password = match read(&file)? {
        Some(kept) => kept,
        None => {
            let password = read(&old)?.map_or_else(random, Ok)?;
            write_own(&file, &password)?;
            password
        }
    };
    remove(&old);
    Ok(password)
}

/// A damaged file counts as none.
fn read(file: &Path) -> io::Result<Option<String>> {
    match fs::read(file) {
        Ok(kept) if kept.len() == LENGTH && kept.iter().all(|c| LETTERS.contains(c)) => {
            Ok(Some(kept.into_iter().map(char::from).collect()))
        }
        Ok(_) => Ok(None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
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
    use super::*;

    #[test]
    fn it_stays_and_a_damaged_one_is_replaced() {
        let home = std::env::temp_dir().join(format!("tg-own-{}", std::process::id()));
        let folder = home.join("run/network");
        fs::create_dir_all(&folder).unwrap();
        let file = secrets(&folder).join(FILE);
        let first = password(&folder).unwrap();
        assert_eq!(first.len(), LENGTH);
        assert_eq!(password(&folder).unwrap(), first);
        for damaged in ["", "tinkerglass", "abcdefghjkm\n", "\u{e9}bcdefghjkm"] {
            fs::write(&file, damaged).unwrap();
            let new = password(&folder).unwrap();
            assert!(new != damaged && new != first);
        }
        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(password(&folder).is_err(), "never without one");
        fs::remove_dir_all(home).unwrap();
    }
}
