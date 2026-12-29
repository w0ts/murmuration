//! Apple's pairing (HomeKit's), the goggles' side: once with a code, then each time with the keys from then. One of these for
//! each connection.

use std::io;
use std::net::IpAddr;
use std::sync::Arc;

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use hkdf::Hkdf;
use sha2::Sha512;
use x25519_dalek::{PublicKey, StaticSecret};

use crate::codes::{Codes, Try};
use crate::keyring::{signed_by, Keyring};
use crate::random::random;
use crate::srp::Srp;
use crate::tlv::{self, Tlv};
use crate::turns::Turn;

pub const TRANSIENT: u8 = 0x10;
pub const WRONG: u8 = 2;
pub const WAIT: u8 = 3;
const NOT_POSSIBLE: u8 = 6;
const BUSY: u8 = 7;

pub struct Pairing {
    ring: Arc<Keyring>,
    codes: Arc<Codes>,
    from: IpAddr,
    /// While `setup` waits for the next message.
    turn: Option<Turn>,
    setup: Setup,
    verify: Option<Verify>,
}

enum Setup {
    None,
    Asked {
        srp: Box<Srp>,
        tried: Try,
        transient: bool,
    },
    Proven([u8; 64]),
}

struct Verify {
    key: [u8; 32],
    shared: [u8; 32],
    ours: [u8; 32],
    theirs: [u8; 32],
}

/// The answer, and what both sides share from now on.
pub struct Reply {
    pub body: Vec<u8>,
    pub shared: Option<Vec<u8>>,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Not a message that belongs here.
    Nonsense,
    /// It wants the certificate of Apple's programme. The goggles have none.
    Certificate,
    Failed(String),
}

impl From<io::Error> for Refused {
    fn from(e: io::Error) -> Self {
        Refused::Failed(e.to_string())
    }
}

type Answer = Result<Reply, Refused>;

fn says(all: &[(u8, &[u8])]) -> Answer {
    Ok(Reply {
        body: tlv::write(all),
        shared: None,
    })
}

fn no(state: u8, why: u8) -> Answer {
    says(&[(tlv::STATE, &[state]), (tlv::ERROR, &[why])])
}

impl Pairing {
    /// `from`: the device's address.
    pub fn new(ring: Arc<Keyring>, codes: Arc<Codes>, from: IpAddr) -> Self {
        Pairing {
            ring,
            codes,
            from,
            turn: None,
            setup: Setup::None,
            verify: None,
        }
    }

    /// `/pair-setup`
    pub fn setup(&mut self, body: &[u8]) -> Answer {
        let answer = self.step(body);
        if matches!(self.setup, Setup::None) {
            self.turn = None;
        }
        answer
    }

    /// It waits for the device's next message.
    pub fn is_going_on(&self) -> bool {
        self.turn.is_some()
    }

    fn step(&mut self, body: &[u8]) -> Answer {
        let message = Tlv::read(body).ok_or(Refused::Nonsense)?;
        match (
            message.byte(tlv::STATE),
            std::mem::replace(&mut self.setup, Setup::None),
        ) {
            (Some(1), _) => self.ask(&message),
            (
                Some(3),
                Setup::Asked {
                    srp,
                    tried,
                    transient,
                },
            ) => self.prove(&message, srp, &tried, transient),
            (Some(5), Setup::Proven(key)) => self.exchange(&message, &key),
            (Some(state @ (3 | 5)), _) => no(state + 1, WRONG),
            _ => Err(Refused::Nonsense),
        }
    }

    fn ask(&mut self, message: &Tlv) -> Answer {
        match message.byte(tlv::METHOD) {
            Some(0) => {}
            Some(1) => return Err(Refused::Certificate),
            _ => return no(2, WRONG),
        }
        let transient = message
            .get(tlv::FLAGS)
            .is_some_and(|f| f.first().is_some_and(|f| f & TRANSIENT != 0));
        if transient && self.codes.asks() {
            return no(2, NOT_POSSIBLE);
        }
        self.turn = None;
        let Some(turn) = self.codes.turns.take(self.from) else {
            return no(2, BUSY);
        };
        let Some(tried) = self.codes.begin()? else {
            return no(2, WAIT);
        };
        self.turn = Some(turn);
        let srp = Box::new(Srp::new(&tried.code)?);
        let answer = says(&[
            (tlv::STATE, &[2]),
            (tlv::SALT, &srp.salt),
            (tlv::PUBLIC_KEY, &srp.public),
        ]);
        self.setup = Setup::Asked {
            srp,
            tried,
            transient,
        };
        answer
    }

    fn prove(&mut self, message: &Tlv, srp: Box<Srp>, tried: &Try, transient: bool) -> Answer {
        let get = |kind| message.get(kind).unwrap_or_default();
        let proven = srp.prove(get(tlv::PUBLIC_KEY), get(tlv::PROOF));
        let good = self.codes.end(tried, proven.is_some());
        let Some(proven) = proven.filter(|_| good) else {
            return no(4, WRONG);
        };
        let body = tlv::write(&[(tlv::STATE, &[4]), (tlv::PROOF, &proven.proof)]);
        if transient {
            return Ok(Reply {
                body,
                shared: Some(proven.key.to_vec()),
            });
        }
        self.setup = Setup::Proven(proven.key);
        Ok(Reply { body, shared: None })
    }

    /// Each side gives the other its name and key, for the next times.
    fn exchange(&mut self, message: &Tlv, shared: &[u8; 64]) -> Answer {
        let key = derive(
            shared,
            b"Pair-Setup-Encrypt-Salt",
            b"Pair-Setup-Encrypt-Info",
        );
        let Some(inner) = open(&key, b"PS-Msg05", message) else {
            return no(6, WRONG);
        };
        let get = |kind| inner.get(kind).unwrap_or_default();
        let (id, signature) = (get(tlv::IDENTIFIER), get(tlv::SIGNATURE));
        let Ok(public) = <[u8; 32]>::try_from(get(tlv::PUBLIC_KEY)) else {
            return no(6, WRONG);
        };
        let theirs = derive(
            shared,
            b"Pair-Setup-Controller-Sign-Salt",
            b"Pair-Setup-Controller-Sign-Info",
        );
        if id.is_empty() || !signed_by(&public, &[&theirs, id, &public].concat(), signature) {
            return no(6, WRONG);
        }
        self.ring.remember(id, public)?;
        let ours = derive(
            shared,
            b"Pair-Setup-Accessory-Sign-Salt",
            b"Pair-Setup-Accessory-Sign-Info",
        );
        let (id, public) = (self.ring.id.as_bytes(), self.ring.public());
        let signature = self.ring.sign(&[&ours, id, &public].concat());
        let inner = tlv::write(&[
            (tlv::IDENTIFIER, id),
            (tlv::PUBLIC_KEY, &public),
            (tlv::SIGNATURE, &signature),
        ]);
        says(&[
            (tlv::STATE, &[6]),
            (tlv::ENCRYPTED, &seal(&key, b"PS-Msg06", &inner)?),
        ])
    }

    /// `/pair-verify`
    pub fn verify(&mut self, body: &[u8]) -> Answer {
        let message = Tlv::read(body).ok_or(Refused::Nonsense)?;
        match (message.byte(tlv::STATE), self.verify.take()) {
            (Some(1), _) => self.meet(&message),
            (Some(3), Some(verify)) => self.finish(&message, &verify),
            (Some(3), None) => no(4, WRONG),
            _ => Err(Refused::Nonsense),
        }
    }

    fn meet(&mut self, message: &Tlv) -> Answer {
        let theirs = message
            .get(tlv::PUBLIC_KEY)
            .and_then(|k| <[u8; 32]>::try_from(k).ok());
        let secret = StaticSecret::from(random::<32>()?);
        let Some((theirs, shared)) =
            theirs.map(|t| (t, secret.diffie_hellman(&PublicKey::from(t))))
        else {
            return no(2, WRONG);
        };
        // a key that makes the result known to everyone
        if !shared.was_contributory() {
            return no(2, WRONG);
        }
        let ours = PublicKey::from(&secret).to_bytes();
        let key = derive(
            shared.as_bytes(),
            b"Pair-Verify-Encrypt-Salt",
            b"Pair-Verify-Encrypt-Info",
        );
        let id = self.ring.id.as_bytes();
        let signature = self.ring.sign(&[&ours, id, &theirs].concat());
        let inner = tlv::write(&[(tlv::IDENTIFIER, id), (tlv::SIGNATURE, &signature)]);
        let sealed = seal(&key, b"PV-Msg02", &inner)?;
        self.verify = Some(Verify {
            key,
            shared: shared.to_bytes(),
            ours,
            theirs,
        });
        says(&[
            (tlv::STATE, &[2]),
            (tlv::PUBLIC_KEY, &ours),
            (tlv::ENCRYPTED, &sealed),
        ])
    }

    fn finish(&self, message: &Tlv, verify: &Verify) -> Answer {
        let known = open(&verify.key, b"PV-Msg03", message).is_some_and(|inner| {
            let get = |kind| inner.get(kind).unwrap_or_default();
            let id = get(tlv::IDENTIFIER);
            let signed = [&verify.theirs, id, &verify.ours].concat();
            self.ring
                .knows(id)
                .is_some_and(|key| signed_by(&key, &signed, get(tlv::SIGNATURE)))
        });
        if !known {
            return no(4, WRONG);
        }
        Ok(Reply {
            body: tlv::write(&[(tlv::STATE, &[4])]),
            shared: Some(verify.shared.to_vec()),
        })
    }
}

pub fn derive(from: &[u8], salt: &[u8], info: &[u8]) -> [u8; 32] {
    let mut key = [0; 32];
    // fails only for keys of more than 16 KB
    let made = Hkdf::<Sha512>::new(Some(salt), from).expand(info, &mut key);
    debug_assert!(made.is_ok());
    key
}

fn nonce(name: &[u8; 8]) -> Nonce {
    let mut all = Nonce::default();
    all[4..].copy_from_slice(name);
    all
}

pub fn seal(key: &[u8; 32], name: &[u8; 8], inner: &[u8]) -> Result<Vec<u8>, Refused> {
    ChaCha20Poly1305::new(Key::from_slice(key))
        .encrypt(&nonce(name), inner)
        .map_err(|e| Refused::Failed(e.to_string()))
}

pub fn open(key: &[u8; 32], name: &[u8; 8], message: &Tlv) -> Option<Tlv> {
    let sealed = message.get(tlv::ENCRYPTED)?;
    let inner = ChaCha20Poly1305::new(Key::from_slice(key))
        .decrypt(&nonce(name), sealed)
        .ok()?;
    Tlv::read(&inner)
}

/// The phone's side.
#[cfg(test)]
pub mod phone {
    use ed25519_dalek::{Signer, SigningKey};

    use super::*;
    use crate::srp;

    pub struct Phone {
        pub id: Vec<u8>,
        pub key: SigningKey,
        pub goggles: Option<(Vec<u8>, [u8; 32])>,
    }

    /// Sends one message to a path and gives back the answer.
    pub type Send<'a> = dyn FnMut(&str, Vec<u8>) -> Vec<u8> + 'a;

    fn ask(send: &mut Send, path: &str, all: &[(u8, &[u8])]) -> Result<Tlv, u8> {
        let answer = Tlv::read(&send(path, tlv::write(all))).unwrap();
        match answer.byte(tlv::ERROR) {
            Some(error) => Err(error),
            None => Ok(answer),
        }
    }

    impl Phone {
        pub fn new() -> Self {
            Phone {
                id: b"5A1E-PHONE".to_vec(),
                key: SigningKey::from_bytes(&random().unwrap()),
                goggles: None,
            }
        }

        /// Asks first, then `code` tells what the goggles show.
        pub fn prove(
            &self,
            send: &mut Send,
            flags: &[u8],
            code: &dyn Fn() -> String,
        ) -> Result<[u8; 64], u8> {
            let first: &[(u8, &[u8])] =
                &[(tlv::STATE, &[1]), (tlv::METHOD, &[0]), (tlv::FLAGS, flags)];
            let asked = ask(
                send,
                "/pair-setup",
                if flags.is_empty() { &first[..2] } else { first },
            )?;
            let side = srp::phone::Phone::new().unwrap();
            let salt = asked.get(tlv::SALT).unwrap();
            let theirs = asked.get(tlv::PUBLIC_KEY).unwrap();
            let ours = side.answer(&code(), salt, theirs).unwrap();
            ask(
                send,
                "/pair-setup",
                &[
                    (tlv::STATE, &[3]),
                    (tlv::PUBLIC_KEY, &side.public),
                    (tlv::PROOF, &ours.proof),
                ],
            )?;
            Ok(ours.key)
        }

        pub fn pair(&mut self, send: &mut Send, code: &dyn Fn() -> String) -> Result<(), u8> {
            let shared = self.prove(send, &[], code)?;
            let key = derive(
                &shared,
                b"Pair-Setup-Encrypt-Salt",
                b"Pair-Setup-Encrypt-Info",
            );
            let ours = derive(
                &shared,
                b"Pair-Setup-Controller-Sign-Salt",
                b"Pair-Setup-Controller-Sign-Info",
            );
            let public = self.key.verifying_key().to_bytes();
            let signature = self
                .key
                .sign(&[&ours, &self.id[..], &public].concat())
                .to_bytes();
            let inner = tlv::write(&[
                (tlv::IDENTIFIER, &self.id),
                (tlv::PUBLIC_KEY, &public),
                (tlv::SIGNATURE, &signature),
            ]);
            let sealed = seal(&key, b"PS-Msg05", &inner).unwrap();
            let answer = ask(
                send,
                "/pair-setup",
                &[(tlv::STATE, &[5]), (tlv::ENCRYPTED, &sealed)],
            )?;
            let inner = open(&key, b"PS-Msg06", &answer).unwrap();
            let get = |kind| inner.get(kind).unwrap();
            let theirs = derive(
                &shared,
                b"Pair-Setup-Accessory-Sign-Salt",
                b"Pair-Setup-Accessory-Sign-Info",
            );
            let public: [u8; 32] = get(tlv::PUBLIC_KEY).try_into().unwrap();
            let signed = [&theirs, get(tlv::IDENTIFIER), &public].concat();
            assert!(signed_by(&public, &signed, get(tlv::SIGNATURE)));
            self.goggles = Some((get(tlv::IDENTIFIER).into(), public));
            Ok(())
        }

        pub fn verify(&self, send: &mut Send) -> Result<[u8; 32], u8> {
            let secret = StaticSecret::from(random::<32>().unwrap());
            let public = PublicKey::from(&secret).to_bytes();
            let answer = ask(
                send,
                "/pair-verify",
                &[(tlv::STATE, &[1]), (tlv::PUBLIC_KEY, &public)],
            )?;
            let theirs: [u8; 32] = answer.get(tlv::PUBLIC_KEY).unwrap().try_into().unwrap();
            let shared = secret.diffie_hellman(&PublicKey::from(theirs)).to_bytes();
            let key = derive(
                &shared,
                b"Pair-Verify-Encrypt-Salt",
                b"Pair-Verify-Encrypt-Info",
            );
            let inner = open(&key, b"PV-Msg02", &answer).unwrap();
            if let Some((id, known)) = &self.goggles {
                assert_eq!(inner.get(tlv::IDENTIFIER), Some(&id[..]));
                let signed = [&theirs, &id[..], &public].concat();
                assert!(signed_by(
                    known,
                    &signed,
                    inner.get(tlv::SIGNATURE).unwrap()
                ));
            }
            let signature = self
                .key
                .sign(&[&public, &self.id[..], &theirs].concat())
                .to_bytes();
            let inner = tlv::write(&[(tlv::IDENTIFIER, &self.id), (tlv::SIGNATURE, &signature)]);
            let sealed = seal(&key, b"PV-Msg03", &inner).unwrap();
            ask(
                send,
                "/pair-verify",
                &[(tlv::STATE, &[3]), (tlv::ENCRYPTED, &sealed)],
            )?;
            Ok(shared)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::phone::Phone;
    use super::*;
    use crate::testing::{damaged, Folder};

    const HOME: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    const OTHER: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1));

    struct Bench {
        ring: Arc<Keyring>,
        codes: Arc<Codes>,
        _folder: Folder,
    }

    fn bench(name: &str, ask: bool) -> Bench {
        let folder = Folder::new(name);
        Bench {
            ring: Arc::new(Keyring::open(&folder.0).unwrap()),
            codes: Arc::new(Codes::new(ask)),
            _folder: folder,
        }
    }

    impl Bench {
        fn connect(&self) -> impl FnMut(&str, Vec<u8>) -> Vec<u8> {
            let mut pairing = Pairing::new(self.ring.clone(), self.codes.clone(), HOME);
            move |path, body| match path {
                "/pair-setup" => pairing.setup(&body).unwrap().body,
                _ => pairing.verify(&body).unwrap().body,
            }
        }
        fn code(&self) -> String {
            self.codes.shown().unwrap()
        }
    }

    #[test]
    fn a_phone_pairs_once_and_comes_back() {
        let b = bench("pair-once", true);
        let mut phone = Phone::new();
        assert_eq!(phone.verify(&mut b.connect()), Err(WRONG), "not paired yet");
        phone.pair(&mut b.connect(), &|| b.code()).unwrap();
        assert!(phone.verify(&mut b.connect()).is_ok());
        let stranger = Phone {
            id: phone.id.clone(),
            key: Phone::new().key,
            goggles: phone.goggles.clone(),
        };
        assert_eq!(
            stranger.verify(&mut b.connect()),
            Err(WRONG),
            "the name alone is not enough"
        );
        b.ring.forget_all().unwrap();
        assert_eq!(phone.verify(&mut b.connect()), Err(WRONG));
    }

    #[test]
    fn a_wrong_code_makes_it_wait() {
        let b = bench("pair-wrong", true);
        let mut phone = Phone::new();
        assert_eq!(phone.pair(&mut b.connect(), &|| "no".into()), Err(WRONG));
        assert_eq!(phone.pair(&mut b.connect(), &|| b.code()), Err(WAIT));
        assert_eq!(b.ring.count(), 0);
    }

    #[test]
    fn a_second_device_waits_for_the_first() {
        let b = bench("pair-busy", true);
        let first = tlv::write(&[(tlv::STATE, &[1]), (tlv::METHOD, &[0])]);
        let begin = |from| {
            let mut pairing = Pairing::new(b.ring.clone(), b.codes.clone(), from);
            let answer = pairing.setup(&first).unwrap();
            let why = Tlv::read(&answer.body).unwrap().byte(tlv::ERROR);
            (pairing, why)
        };
        let (mut stranger, why) = begin(OTHER);
        assert!(why.is_none() && stranger.is_going_on());
        assert_eq!(begin(HOME).1, Some(BUSY));
        // a wrong proof ends it, as going away does
        stranger.setup(&tlv::write(&[(tlv::STATE, &[3])])).unwrap();
        assert!(!stranger.is_going_on());
        let mut later = Pairing::new(b.ring.clone(), b.codes.clone(), HOME);
        let answer = later.setup(&first).unwrap();
        let why = Tlv::read(&answer.body).unwrap().byte(tlv::ERROR);
        assert_eq!(why, Some(WAIT), "for the wrong code only");
        assert!(!later.is_going_on());
    }

    #[test]
    fn without_a_code_only_when_the_user_wants_that() {
        let strict = bench("pair-strict", true);
        let code = || crate::codes::NO_CODE.to_string();
        assert_eq!(
            Phone::new().prove(&mut strict.connect(), &[TRANSIENT], &code),
            Err(NOT_POSSIBLE)
        );
        let b = bench("pair-none", false);
        assert!(Phone::new()
            .prove(&mut b.connect(), &[TRANSIENT, 0, 0, 0], &code)
            .is_ok());
        assert!(Phone::new().pair(&mut b.connect(), &code).is_ok());
    }

    #[test]
    fn messages_out_of_order_and_nonsense_are_refused() {
        let b = bench("pair-order", true);
        let mut pairing = Pairing::new(b.ring.clone(), b.codes.clone(), HOME);
        for state in [3, 5] {
            let answer = pairing
                .setup(&tlv::write(&[(tlv::STATE, &[state])]))
                .unwrap();
            assert_eq!(
                Tlv::read(&answer.body).unwrap().byte(tlv::ERROR),
                Some(WRONG)
            );
        }
        let certificate = tlv::write(&[(tlv::STATE, &[1]), (tlv::METHOD, &[1])]);
        assert_eq!(
            pairing.setup(&certificate).err(),
            Some(Refused::Certificate)
        );
        assert_eq!(pairing.setup(b"\x06").err(), Some(Refused::Nonsense));
        assert_eq!(pairing.verify(b"").err(), Some(Refused::Nonsense));
        // all zeros: the shared number would be zero as well
        let answer = pairing
            .verify(&tlv::write(&[
                (tlv::STATE, &[1]),
                (tlv::PUBLIC_KEY, &[0; 32]),
            ]))
            .unwrap();
        assert_eq!(
            Tlv::read(&answer.body).unwrap().byte(tlv::ERROR),
            Some(WRONG)
        );
    }

    #[test]
    fn damaged_messages_never_pair() {
        let b = bench("pair-damaged", true);
        let first = tlv::write(&[
            (tlv::STATE, &[3]),
            (tlv::PUBLIC_KEY, &[7; 384]),
            (tlv::PROOF, &[1; 64]),
        ]);
        let verify = tlv::write(&[(tlv::STATE, &[1]), (tlv::PUBLIC_KEY, &[9; 32])]);
        for (a, v) in damaged(&first, 300).zip(damaged(&verify, 300)) {
            let mut pairing = Pairing::new(b.ring.clone(), b.codes.clone(), HOME);
            assert!(pairing.setup(&a).map_or(true, |r| r.shared.is_none()));
            assert!(pairing.verify(&v).map_or(true, |r| r.shared.is_none()));
        }
        assert_eq!(b.ring.count(), 0);
    }
}
