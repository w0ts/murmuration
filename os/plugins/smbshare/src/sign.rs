//! The signature of a message (MS-SMB2 3.1.4.1), and the keys for it (3.1.4.2). We sign everything and take nothing
//! without, so nobody else in the network can put a request into a session.

use aes::Aes128;
use cmac::Cmac;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256, Sha512};

use crate::bytes::part;

/// Where it is in the head of a message.
const AT: usize = 48;
pub const LONG: usize = 16;

/// Of everything both sides said before the login ended: whoever changed a part of it, the keys differ (SMB 3.1.1).
#[derive(Clone)]
pub struct Said(pub [u8; 64]);

impl Said {
    pub fn add(&mut self, message: &[u8]) {
        let both = Sha512::new().chain_update(self.0).chain_update(message);
        self.0 = both.finalize().into();
    }
}

/// The versions of SMB that we speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
pub enum Dialect {
    V21 = 0x0210,
    V30 = 0x0300,
    V302 = 0x0302,
    V311 = 0x0311,
}

impl Dialect {
    pub const ALL: [Dialect; 4] = [Self::V21, Self::V30, Self::V302, Self::V311];

    pub fn best(offered: &[u16]) -> Option<Self> {
        let is_offered = |d: &&Dialect| offered.contains(&d.number());
        Self::ALL.iter().rfind(is_offered).copied()
    }
    pub fn number(self) -> u16 {
        self as u16
    }
}

#[derive(Clone)]
pub enum Key {
    Sha([u8; 16]),
    Cmac([u8; 16]),
}

impl Key {
    /// `login`: the key that the login gave both sides.
    pub fn new(dialect: Dialect, login: &[u8; 16], said: &Said) -> Self {
        match dialect {
            Dialect::V21 => Key::Sha(*login),
            Dialect::V30 | Dialect::V302 => {
                Key::Cmac(derived(login, b"SMB2AESCMAC\0", b"SmbSign\0"))
            }
            Dialect::V311 => Key::Cmac(derived(login, b"SMBSigningKey\0", &said.0)),
        }
    }

    fn signature(&self, message: &[u8]) -> [u8; LONG] {
        let (head, rest) = message.split_at(AT.min(message.len()));
        let parts = [head, &[0; LONG], rest.get(LONG..).unwrap_or_default()];
        match self {
            Key::Sha(key) => {
                let mut mac = hmac_sha(key);
                parts.iter().for_each(|p| mac.update(p));
                first_half(mac.finalize().into_bytes().into())
            }
            Key::Cmac(key) => {
                let mut mac = Cmac::<Aes128>::new(key.into());
                parts.iter().for_each(|p| mac.update(p));
                mac.finalize().into_bytes().into()
            }
        }
    }

    /// `message`: with its whole head.
    pub fn sign(&self, message: &mut [u8]) {
        let signature = self.signature(message);
        if let Some(place) = message.get_mut(AT..AT + LONG) {
            place.copy_from_slice(&signature);
        }
    }

    pub fn is_right(&self, message: &[u8]) -> bool {
        part(message, AT, LONG).is_some_and(|sent| same(sent, &self.signature(message)))
    }
}

/// The time it takes does not tell where the first difference is.
pub fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |wrong, (a, b)| wrong | (a ^ b)) == 0
}

fn hmac_sha(key: &[u8]) -> Hmac<Sha256> {
    Hmac::new_from_slice(key).expect("it takes a key of any length")
}

fn first_half(all: [u8; 32]) -> [u8; 16] {
    std::array::from_fn(|i| all[i])
}

/// SP800-108, counter mode with HMAC-SHA256, one round.
fn derived(key: &[u8; 16], label: &[u8], context: &[u8]) -> [u8; 16] {
    let mut mac = hmac_sha(key);
    for part in [
        &1_u32.to_be_bytes(),
        label,
        &[0],
        context,
        &128_u32.to_be_bytes(),
    ] {
        mac.update(part);
    }
    first_half(mac.finalize().into_bytes().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(text: &str) -> Vec<u8> {
        let byte = |i| u8::from_str_radix(&text[i..i + 2], 16).unwrap();
        (0..text.len()).step_by(2).map(byte).collect()
    }

    /// From Microsoft's "SMB 2 and SMB 3 security in Windows 10: the anatomy of signing and cryptographic keys".
    #[test]
    fn the_keys_are_microsofts() {
        let login = hex("7CD451825D0450D235424E44BA6E78CC").try_into().unwrap();
        let key = derived(&login, b"SMB2AESCMAC\0", b"SmbSign\0");
        assert_eq!(key.to_vec(), hex("0B7E9C5CAC36C0F6EA9AB275298CEDCE"));
    }

    #[test]
    fn a_changed_message_is_seen() {
        let login = [7; 16];
        for dialect in Dialect::ALL {
            let key = Key::new(dialect, &login, &Said([1; 64]));
            let mut message = vec![3; 100];
            key.sign(&mut message);
            assert!(key.is_right(&message));
            for at in [0, 47, 48, 63, 64, 99] {
                let mut bad = message.clone();
                bad[at] ^= 1;
                assert!(!key.is_right(&bad), "{dialect:?} {at}");
            }
            assert!(!key.is_right(&message[..99]) && !key.is_right(&message[..50]));
        }
    }

    #[test]
    fn the_newest_common_version_is_taken() {
        assert_eq!(Dialect::best(&[0x0202, 0x0210, 0x0300]), Some(Dialect::V30));
        assert_eq!(Dialect::best(&[0x0311, 0x0210]), Some(Dialect::V311));
        assert_eq!(Dialect::best(&[0x0202, 0x02ff]), None);
    }
}
