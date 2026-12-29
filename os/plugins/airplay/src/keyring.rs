//! Who the goggles are for a phone, and which phones may come back without a code. Kept over a restart.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use tg_sys::spare;

use crate::random::random;

const FILE: &str = "pairings.json";
/// The one that came first makes room.
const PHONES_MAX: usize = 32;
const ID_MAX: usize = 64;

#[derive(Clone, Serialize, Deserialize)]
struct Kept {
    seed: [u8; 32],
    /// Looks like a network address, but is made up: the real one stays private.
    device: String,
    id: String,
    phones: Vec<Phone>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Phone {
    id: Vec<u8>,
    key: [u8; 32],
    /// What the network called it then. Only of those that we show our picture on.
    #[serde(default)]
    called: Vec<String>,
}

/// Who the one is whose keys lie there, as it tells the network: its device and its id.
#[cfg(feature = "tv")]
pub fn identity(folder: &Path) -> Option<Vec<String>> {
    let all = fs::read(folder.join(FILE)).ok()?;
    let kept: Kept = serde_json::from_slice(&all).ok()?;
    Some(vec![kept.device, kept.id])
}

pub struct Keyring {
    file: PathBuf,
    signs: SigningKey,
    pub device: String,
    pub id: String,
    kept: Mutex<Kept>,
}

impl Keyring {
    /// A damaged file is replaced: then each phone asks for a code again.
    pub fn open(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let file = folder.join(FILE);
        let kept = match fs::read(&file) {
            Ok(all) => serde_json::from_slice(&all).ok().filter(Kept::is_whole),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        let is_new = kept.is_none();
        let kept = match kept {
            Some(kept) => kept,
            None => Kept::new()?,
        };
        let ring = Keyring {
            file,
            signs: SigningKey::from_bytes(&kept.seed),
            device: kept.device.clone(),
            id: kept.id.clone(),
            kept: Mutex::new(kept),
        };
        if is_new {
            ring.store(&ring.kept())?;
        }
        Ok(ring)
    }

    pub fn public(&self) -> [u8; 32] {
        self.signs.verifying_key().to_bytes()
    }

    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.signs.sign(message).to_bytes()
    }

    pub fn remember(&self, id: &[u8], key: [u8; 32]) -> io::Result<()> {
        self.remember_as(id, key, &[])
    }

    pub fn remember_as(&self, id: &[u8], key: [u8; 32], called: &[&str]) -> io::Result<()> {
        if id.len() > ID_MAX {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let mut kept = self.kept();
        let mut phones: Vec<Phone> = kept.phones.iter().filter(|p| p.id != id).cloned().collect();
        if phones.len() >= PHONES_MAX {
            phones.remove(0);
        }
        phones.push(Phone {
            id: id.into(),
            key,
            called: called.iter().map(|c| c.to_string()).collect(),
        });
        self.replace(&mut kept, phones)
    }

    pub fn forget_all(&self) -> io::Result<()> {
        self.replace(&mut self.kept(), vec![])
    }

    pub fn knows(&self, id: &[u8]) -> Option<[u8; 32]> {
        self.kept()
            .phones
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.key)
    }

    /// Whether one is known by any of these names. They prove nothing.
    pub fn has_called(&self, names: &[&str]) -> bool {
        let kept = self.kept();
        let mut all = kept.phones.iter().flat_map(|p| &p.called);
        all.any(|c| names.contains(&c.as_str()))
    }

    pub fn count(&self) -> usize {
        self.kept().phones.len()
    }

    fn replace(&self, kept: &mut Kept, phones: Vec<Phone>) -> io::Result<()> {
        let new = Kept {
            phones,
            ..kept.clone()
        };
        self.store(&new)?;
        *kept = new;
        Ok(())
    }

    /// Whole or not at all, and for nobody else to read.
    fn store(&self, kept: &Kept) -> io::Result<()> {
        let half = self.file.with_extension("new");
        let text = serde_json::to_vec(kept)?;
        spare::save(&self.file, text.len(), || {
            let mut to = OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&half)?;
            to.write_all(&text)?;
            to.sync_all()?;
            fs::rename(&half, &self.file)
        })
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Kept {
    /// Its names are as `new` makes them: they go to every device in the network.
    fn is_whole(&self) -> bool {
        let fine = |text: &str, len: usize, between: u8| {
            text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit() || b == between)
        };
        fine(&self.id, 36, b'-') && fine(&self.device, 17, b':')
    }

    fn new() -> io::Result<Self> {
        let mut mac: [u8; 6] = random()?;
        // made up, and for one device
        mac[0] = mac[0] & 0xfc | 2;
        let mut id: [u8; 16] = random()?;
        id[6] = id[6] & 0x0f | 0x40;
        id[8] = id[8] & 0x3f | 0x80;
        let hex = hex(&id);
        Ok(Kept {
            seed: random()?,
            device: mac.map(|b| format!("{b:02X}")).join(":"),
            id: [
                &hex[..8],
                &hex[8..12],
                &hex[12..16],
                &hex[16..20],
                &hex[20..],
            ]
            .join("-"),
            phones: vec![],
        })
    }
}

pub fn signed_by(key: &[u8; 32], message: &[u8], signature: &[u8]) -> bool {
    let Ok(signature) = Signature::from_slice(signature) else {
        return false;
    };
    VerifyingKey::from_bytes(key).is_ok_and(|key| key.verify_strict(message, &signature).is_ok())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::testing::Folder;

    #[test]
    fn it_is_the_same_after_a_restart() {
        let folder = Folder::new("ring-same");
        let first = Keyring::open(&folder.0).unwrap();
        first.remember(b"phone", [3; 32]).unwrap();
        let second = Keyring::open(&folder.0).unwrap();
        assert_eq!(
            (first.public(), &first.id, &first.device),
            (second.public(), &second.id, &second.device)
        );
        assert_eq!(second.knows(b"phone"), Some([3; 32]));
        second.forget_all().unwrap();
        assert_eq!(Keyring::open(&folder.0).unwrap().knows(b"phone"), None);
        let mode = fs::metadata(folder.0.join(FILE))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    #[test]
    fn a_damaged_file_starts_anew() {
        let folder = Folder::new("ring-damaged");
        fs::write(folder.0.join(FILE), "{").unwrap();
        assert_eq!(Keyring::open(&folder.0).unwrap().count(), 0);
        assert!(Keyring::open(&folder.0).is_ok());
        // whole, but not as it is written: the server needs the first 8 of the id
        let kept = Kept {
            id: "ab".into(),
            ..Kept::new().unwrap()
        };
        fs::write(folder.0.join(FILE), serde_json::to_vec(&kept).unwrap()).unwrap();
        assert_eq!(Keyring::open(&folder.0).unwrap().id.len(), 36);
    }

    #[test]
    fn it_does_not_grow_for_ever() {
        let folder = Folder::new("ring-many");
        let ring = Keyring::open(&folder.0).unwrap();
        for n in 0..40u8 {
            ring.remember(&[n], [n; 32]).unwrap();
        }
        assert_eq!(
            (ring.count(), ring.knows(&[0]), ring.knows(&[39])),
            (PHONES_MAX, None, Some([39; 32]))
        );
        assert!(ring.remember(&[0; 65], [0; 32]).is_err());
    }
}
