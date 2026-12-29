//! The login: NTLMv2, the one that macOS, Windows and iOS use with a name and a password (MS-NLMP). Older ones and guests
//! are refused.

use hmac::{Hmac, KeyInit, Mac};
use md4::{Digest, Md4};
use md5::Md5;
use rc4::{Rc4, StreamCipher};

use crate::bytes::{int, len16, long, part, short, sixteen, text, utf16, Out};
use crate::sign::same;

const MARK: &[u8] = b"NTLMSSP\0";
const NEGOTIATE: u32 = 1;
const CHALLENGE: u32 = 2;
const AUTHENTICATE: u32 = 3;

// MS-NLMP 2.2.2.5
const UNICODE: u32 = 1;
const REQUEST_TARGET: u32 = 4;
const SIGN: u32 = 0x10;
const SEAL: u32 = 0x20;
const USES_NTLM: u32 = 0x200;
const ALWAYS_SIGN: u32 = 0x8000;
const TARGET_IS_SERVER: u32 = 0x2_0000;
const EXTENDED: u32 = 0x8_0000;
const TARGET_INFO: u32 = 0x80_0000;
const VERSION: u32 = 0x200_0000;
const BITS_128: u32 = 0x2000_0000;
const KEY_EXCHANGE: u32 = 0x4000_0000;
const BITS_56: u32 = 0x8000_0000;
const OURS: u32 = UNICODE
    | REQUEST_TARGET
    | SIGN
    | SEAL
    | USES_NTLM
    | ALWAYS_SIGN
    | EXTENDED
    | VERSION
    | BITS_128
    | KEY_EXCHANGE
    | BITS_56;
const ALWAYS: u32 = UNICODE | TARGET_IS_SERVER | TARGET_INFO;

// what the target info has, MS-NLMP 2.2.2.1
const END: u16 = 0;
const COMPUTER: u16 = 1;
const DOMAIN: u16 = 2;
const DNS_COMPUTER: u16 = 3;
const DNS_DOMAIN: u16 = 4;
const FLAGS: u16 = 6;
const TIME: u16 = 7;
/// In [`FLAGS`]: the last message has a proof over all three.
const HAS_PROOF: u32 = 2;
const PROOF_AT: usize = 72;
/// The target info that the client sends back begins there, after its own proof, time and random number.
const INFO_AT: usize = 44;
const HEAD: u32 = 56;

type Key = [u8; 16];

fn hmac(key: &[u8], parts: &[&[u8]]) -> Key {
    let mut mac = Hmac::<Md5>::new_from_slice(key).expect("it takes a key of any length");
    parts.iter().for_each(|p| mac.update(p));
    mac.finalize().into_bytes().into()
}

/// A password as the login uses it.
#[derive(Clone, PartialEq)]
pub struct Password(Key);

impl Password {
    pub fn new(password: &str) -> Self {
        Password(Md4::digest(utf16(password)).into())
    }
}

/// Who may come in: one name, with a password that may be typed in more than one way.
#[derive(Clone)]
pub struct Users {
    pub name: String,
    pub passwords: Vec<Password>,
}

/// One login, from its first message to its last.
pub struct Login {
    random: [u8; 8],
    negotiate: Vec<u8>,
    challenge: Vec<u8>,
}

/// It is one of ours.
pub struct Welcome {
    /// Both sides know it, and nobody who only listened.
    pub key: Key,
    flags: u32,
}

impl Login {
    /// `host`: our name. `time`: as Windows counts it. `None`: the message is broken.
    pub fn begin(message: &[u8], host: &str, random: [u8; 8], time: u64) -> Option<Self> {
        if !message.starts_with(MARK) || int(message, 8)? != NEGOTIATE {
            return None;
        }
        let flags = int(message, 12)? & OURS | ALWAYS;
        let name = utf16(&host.to_uppercase());
        let info =
            |kind: u16, value: &[u8]| Out::default().short(kind).short(len16(value)).put(value).0;
        let all = [
            info(DOMAIN, &name),
            info(COMPUTER, &name),
            info(DNS_DOMAIN, &[]),
            info(DNS_COMPUTER, &[]),
            info(TIME, &time.to_le_bytes()),
            info(END, &[]),
        ]
        .concat();
        let (short, long) = (len16(&name), len16(&all));
        let challenge = Out::default().put(MARK).int(CHALLENGE);
        let challenge = challenge.short(short).short(short).int(HEAD);
        let challenge = challenge.int(flags).put(&random).zeros(8);
        let challenge = challenge
            .short(long)
            .short(long)
            .int(HEAD + u32::from(short));
        // Windows 7's version: it only says how the rest is written
        let challenge = challenge.put(&[6, 1, 0, 0x1d, 0, 0, 0, 15]);
        Some(Login {
            random,
            negotiate: message.into(),
            challenge: challenge.put(&name).put(&all).0,
        })
    }

    pub fn challenge(&self) -> &[u8] {
        &self.challenge
    }

    /// `None`: another name or password, an older kind of login, a guest, or a broken message.
    pub fn end(&self, message: &[u8], users: &Users) -> Option<Welcome> {
        if !message.starts_with(MARK) || int(message, 8)? != AUTHENTICATE {
            return None;
        }
        let field = |at: usize| {
            part(
                message,
                int(message, at + 4)? as usize,
                short(message, at)?.into(),
            )
        };
        let answer = field(20)?;
        let (domain, name) = (field(28)?, text(field(36)?)?);
        let flags = int(message, 60)?;
        // the first 16 bytes prove that the password is known, for the rest. The older kind has 24 in all
        let (proof, rest) = answer.split_at_checked(16)?;
        if rest.len() < INFO_AT - 16 {
            return None;
        }
        let who = [utf16(&name.to_uppercase()), domain.to_vec()].concat();
        let right_name = name.eq_ignore_ascii_case(&users.name);
        let mut found = None;
        for password in &users.passwords {
            let key = hmac(&password.0, &[&who]);
            if same(proof, &hmac(&key, &[&self.random, rest])) {
                found = Some(key);
            }
        }
        let own = hmac(&found.filter(|_| right_name)?, &[proof]);
        let sent = if flags & KEY_EXCHANGE != 0 {
            Some(field(52)?.try_into().ok()?)
        } else {
            None
        };
        let sent = sent.map(|sent| crypt(&own, sent));
        // the specification uses the sent key only with these. macOS uses it always: the proof tells
        let by_rule = sent.filter(|_| flags & (SIGN | SEAL) != 0).unwrap_or(own);
        let key = if wants_proof(answer)? {
            [Some(by_rule), sent]
                .into_iter()
                .flatten()
                .find(|k| self.is_whole(message, k))?
        } else {
            by_rule
        };
        Some(Welcome { key, flags })
    }

    /// Whether nobody changed one of the three messages.
    fn is_whole(&self, message: &[u8], key: &Key) -> bool {
        let Some(proof) = sixteen(message, PROOF_AT) else {
            return false;
        };
        let (before, after) = message.split_at(PROOF_AT);
        let after = after.get(16..).unwrap_or_default();
        let parts = [&self.negotiate, &self.challenge, before, &[0; 16], after];
        same(&proof, &hmac(key, &parts))
    }
}

/// `None`: the list in the client's answer is broken.
fn wants_proof(answer: &[u8]) -> Option<bool> {
    let mut at = INFO_AT;
    loop {
        let (kind, size) = (short(answer, at)?, usize::from(short(answer, at + 2)?));
        let value = part(answer, at + 4, size)?;
        match kind {
            END => return Some(false),
            FLAGS => return Some(int(value, 0)? & HAS_PROOF != 0),
            _ => at += 4 + size,
        }
    }
}

fn crypt(key: &Key, mut bytes: Key) -> Key {
    rc4(key).apply_keystream(&mut bytes);
    bytes
}

fn rc4(key: &Key) -> Rc4 {
    Rc4::new_from_slice(key).expect("it takes a key of 16 bytes")
}

/// Which side signs.
#[derive(Clone, Copy)]
pub enum Side {
    Client,
    Server,
}

impl Welcome {
    /// Over the list of logins, that nobody changed it (MS-NLMP 3.4.4): the first message of this side. `None`: this login
    /// has no such signature.
    pub fn signature(&self, side: Side, list: &[u8]) -> Option<Key> {
        if self.flags & EXTENDED == 0 || self.flags & (SIGN | SEAL) == 0 {
            return None;
        }
        let way = match side {
            Side::Client => "client-to-server",
            Side::Server => "server-to-client",
        };
        let key = |of: &[u8], what: &str| -> Key {
            let words = format!("session key to {way} {what} key magic constant\0");
            Md5::new()
                .chain_update(of)
                .chain_update(words)
                .finalize()
                .into()
        };
        let number = [0; 4];
        let whole = hmac(&key(&self.key, "signing"), &[&number, list]);
        let mut half = long(&whole, 0)?.to_le_bytes();
        if self.flags & KEY_EXCHANGE != 0 {
            let strength = match self.flags {
                f if f & BITS_128 != 0 => 16,
                f if f & BITS_56 != 0 => 7,
                _ => 5,
            };
            rc4(&key(&self.key[..strength], "sealing")).apply_keystream(&mut half);
        }
        sixteen(&Out::default().int(1).put(&half).put(&number).0, 0)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::damaged;

    pub fn users() -> Users {
        let passwords = ["ABCD-EFGH", "abcdefgh"].map(Password::new).into();
        Users {
            name: "goggles".into(),
            passwords,
        }
    }

    pub fn negotiate() -> Vec<u8> {
        Out::default()
            .put(MARK)
            .int(NEGOTIATE)
            .int(OURS)
            .zeros(16)
            .0
    }

    /// What a client answers, with a sent key and a proof, and the key it has then.
    pub fn answer(first: &[u8], challenge: &[u8], name: &str, password: &str) -> (Vec<u8>, Key) {
        let who = utf16(&name.to_uppercase());
        let key = hmac(&Password::new(password).0, &[&who, &utf16("HOME")]);
        let info = Out::default().short(FLAGS).short(4).int(HAS_PROOF).int(0).0;
        let rest = [&[1, 1, 0, 0, 0, 0, 0, 0][..], &[5; 16], &[0; 4], &info].concat();
        let proof = hmac(&key, &[&challenge[24..32], &rest]);
        let session = [0x55; 16];
        let sent = crypt(&hmac(&key, &[&proof]), session);
        let mut head = Out::default().put(MARK).int(AUTHENTICATE);
        let mut body = vec![];
        for field in [
            vec![],
            [&proof[..], &rest].concat(),
            utf16("HOME"),
            utf16(name),
            vec![],
            sent.into(),
        ] {
            head = head
                .short(len16(&field))
                .short(len16(&field))
                .int(88 + body.len() as u32);
            body.extend(field);
        }
        let mut message = head.int(OURS).zeros(24).put(&body).0;
        let whole = hmac(&session, &[first, challenge, &message]);
        message[PROOF_AT..PROOF_AT + 16].copy_from_slice(&whole);
        (message, session)
    }

    fn login() -> Login {
        Login::begin(&negotiate(), "goggles", [1, 2, 3, 4, 5, 6, 7, 8], 9).unwrap()
    }

    /// MS-NLMP 4.2.2.1.2 and 4.2.4.1.1.
    #[test]
    fn a_password_becomes_microsofts_key() {
        let password = Password::new("Password");
        assert_eq!(password.0[..4], [0xa4, 0xf4, 0x9c, 0x40]);
        let key = hmac(&password.0, &[&utf16("USER"), &utf16("Domain")]);
        assert_eq!(key[..4], [0x0c, 0x86, 0x8a, 0x40]);
    }

    #[test]
    fn only_the_right_name_and_password_come_in() {
        let login = login();
        let comes_in = |name: &str, password: &str| {
            let (message, key) = answer(&login.negotiate, login.challenge(), name, password);
            let welcome = login.end(&message, &users());
            welcome.map(|w| assert_eq!(w.key, key)).is_some()
        };
        assert!(comes_in("goggles", "ABCD-EFGH") && comes_in("Goggles", "abcdefgh"));
        for (name, password) in [
            ("goggles", ""),
            ("goggles", "ABCD-EFGX"),
            ("guest", ""),
            ("", ""),
            ("root", "abcdefgh"),
        ] {
            assert!(!comes_in(name, password), "{name} {password}");
        }
    }

    #[test]
    fn a_changed_message_does_not_come_in() {
        let login = login();
        let (message, _) = answer(&login.negotiate, login.challenge(), "goggles", "abcdefgh");
        for bad in damaged(&message, 20_000).filter(|bad| *bad != message) {
            assert!(login.end(&bad, &users()).is_none());
        }
        for bad in damaged(&negotiate(), 5_000) {
            let _ = Login::begin(&bad, "goggles", [0; 8], 0);
        }
        let other = Login::begin(&negotiate(), "goggles", [0; 8], 9).unwrap();
        assert!(
            other.end(&message, &users()).is_none(),
            "another login's answer"
        );
    }

    #[test]
    fn the_two_sides_sign_differently() {
        let welcome = Welcome {
            key: [3; 16],
            flags: OURS,
        };
        let [client, server] =
            [Side::Client, Side::Server].map(|s| welcome.signature(s, b"list").unwrap());
        assert_ne!(client, server);
        assert_eq!(client[..4], [1, 0, 0, 0]);
        let plain = Welcome {
            key: [3; 16],
            flags: UNICODE,
        };
        assert!(plain.signature(Side::Client, b"list").is_none());
    }
}
