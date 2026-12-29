//! The goggles' side of SRP-6a (RFC 5054, 3072 bits, SHA-512): both sides prove that they know the code, and nobody who
//! listens learns it. A wrong guess costs one try.

use std::io;

use crypto_bigint::modular::runtime_mod::{DynResidue, DynResidueParams};
use crypto_bigint::{Encoding, NonZero, U3072};
use sha2::{Digest, Sha512};

use crate::random::random;

type Number = DynResidue<{ U3072::LIMBS }>;

pub const LONG: usize = 384;
const USER: &[u8] = b"Pair-Setup";
const G: u8 = 5;
/// RFC 3526, group 15.
const N: &str = concat!(
    "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74020BBEA63B139B22514A08798E3404DD",
    "EF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7ED",
    "EE386BFB5A899FA5AE9F24117C4B1FE649286651ECE45B3DC2007CB8A163BF0598DA48361C55D39A69163FA8FD24CF5F",
    "83655D23DCA3AD961C62F356208552BB9ED529077096966D670C354E4ABC9804F1746C08CA18217C32905E462E36CE3B",
    "E39E772C180E86039B2783A2EC07A28FB5C55DF06F4C52C9DE2BCBF6955817183995497CEA956AE515D2261898FA0510",
    "15728E5A8AAAC42DAD33170D04507A33A85521ABDF1CBA64ECFB850458DBEF0A8AEA71575D060C7DB3970F85A6E1E4C7",
    "ABF5AE8CDB0933D71E8C94E04A25619DCEE3D2261AD2EE6BF12FFA06D98A0864D87602733EC86A64521F2B18177B200C",
    "BBE117577A615D6C770988C0BAD946E208E24FA074E5AB3143DB5BFCE0FD108E4B82D120A93AD2CAFFFFFFFFFFFFFFFF",
);
const HASH_BITS: usize = 512;
const SECRET_BITS: usize = 256;

pub struct Srp {
    pub salt: [u8; 16],
    /// Never with a zero in front: some leave such zeros out before they hash it.
    pub public: [u8; LONG],
    secret: U3072,
    verifier: Number,
}

/// What both sides know afterwards.
pub struct Proven {
    pub key: [u8; 64],
    /// For the other side: we know the code too.
    pub proof: [u8; 64],
}

impl Srp {
    pub fn new(code: &str) -> io::Result<Self> {
        loop {
            let srp = Self::with(code, random()?, random()?);
            if srp.public[0] != 0 {
                return Ok(srp);
            }
        }
    }

    fn with(code: &str, salt: [u8; 16], secret: [u8; 32]) -> Self {
        let inner = hash(&[USER, b":", code.as_bytes()]);
        let verifier = g().pow_bounded_exp(&small(&hash(&[&salt, &inner])), HASH_BITS);
        let multiplier = residue(&small(&hash(&[&prime().to_be_bytes(), &padded_g()])));
        let secret = small(&secret);
        let public = multiplier * verifier + g().pow_bounded_exp(&secret, SECRET_BITS);
        Srp {
            salt,
            public: public.retrieve().to_be_bytes(),
            secret,
            verifier,
        }
    }

    /// `None`: a wrong code, or not a sensible number. Only one try for each [`Srp`].
    pub fn prove(self, theirs: &[u8], proof: &[u8]) -> Option<Proven> {
        let theirs: [u8; LONG] = theirs.try_into().ok()?;
        let a = U3072::from_be_bytes(theirs);
        // a multiple of N would make the result known to everyone
        if a == U3072::ZERO || a >= prime() {
            return None;
        }
        let mix = small(&hash(&[&theirs, &self.public]));
        let base = residue(&a) * self.verifier.pow_bounded_exp(&mix, HASH_BITS);
        let shared = base
            .pow_bounded_exp(&self.secret, SECRET_BITS)
            .retrieve()
            .to_be_bytes();
        let key = hash(&[without_zeros(&shared)]);
        let names: Vec<u8> = hash(&[&prime().to_be_bytes()])
            .iter()
            .zip(hash(&[&[G]]))
            .map(|(n, g)| n ^ g)
            .collect();
        let a = without_zeros(&theirs);
        let expected = hash(&[&names, &hash(&[USER]), &self.salt, a, &self.public, &key]);
        same(&expected, proof).then(|| Proven {
            key,
            proof: hash(&[a, &expected, &key]),
        })
    }
}

/// In the same time wherever they differ.
fn same(a: &[u8; 64], b: &[u8]) -> bool {
    b.len() == a.len() && a.iter().zip(b).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}

fn hash(parts: &[&[u8]]) -> [u8; 64] {
    let mut hash = Sha512::new();
    parts.iter().for_each(|p| hash.update(p));
    hash.finalize().into()
}

fn prime() -> U3072 {
    U3072::from_be_hex(N)
}

fn residue(n: &U3072) -> Number {
    let reduced = n.rem(&NonZero::new(prime()).unwrap_or(NonZero::ONE));
    DynResidue::new(&reduced, DynResidueParams::new(&prime()))
}

fn g() -> Number {
    residue(&U3072::from_u8(G))
}

fn padded_g() -> [u8; LONG] {
    U3072::from_u8(G).to_be_bytes()
}

/// At most [`LONG`] bytes.
fn small(bytes: &[u8]) -> U3072 {
    let mut all = [0; LONG];
    all[LONG - bytes.len()..].copy_from_slice(bytes);
    U3072::from_be_bytes(all)
}

fn without_zeros(bytes: &[u8]) -> &[u8] {
    &bytes[bytes.iter().take_while(|b| **b == 0).count()..]
}

/// The other side: a phone's, or ours towards a TV.
#[cfg(any(test, feature = "tv"))]
pub mod phone {
    use super::*;

    pub struct Phone {
        secret: U3072,
        pub public: [u8; LONG],
    }

    impl Phone {
        pub fn new() -> io::Result<Self> {
            let secret = small(&random::<32>()?);
            let public = g()
                .pow_bounded_exp(&secret, SECRET_BITS)
                .retrieve()
                .to_be_bytes();
            Ok(Phone { secret, public })
        }
        /// The key and the proof. `None`: not a sensible number.
        pub fn answer(&self, code: &str, salt: &[u8], theirs: &[u8]) -> Option<Proven> {
            let number = (theirs.len() <= LONG).then(|| residue(&small(theirs)))?;
            // the result would be known to everyone
            if number.retrieve() == U3072::ZERO {
                return None;
            }
            let x = small(&hash(&[salt, &hash(&[USER, b":", code.as_bytes()])]));
            let k = residue(&small(&hash(&[&prime().to_be_bytes(), &padded_g()])));
            let u = small(&hash(&[&self.public, theirs]));
            let base = number - k * g().pow_bounded_exp(&x, HASH_BITS);
            let exponent = self.secret.wrapping_add(&u.wrapping_mul(&x));
            let shared = base.pow(&exponent).retrieve().to_be_bytes();
            let key = hash(&[without_zeros(&shared)]);
            let names: Vec<u8> = hash(&[&prime().to_be_bytes()])
                .iter()
                .zip(hash(&[&[G]]))
                .map(|(n, g)| n ^ g)
                .collect();
            let a = without_zeros(&self.public);
            let proof = hash(&[&names, &hash(&[USER]), salt, a, without_zeros(theirs), &key]);
            Some(Proven { key, proof })
        }

        /// Whether the other side knows the code too.
        pub fn is_proven(&self, ours: &Proven, theirs: &[u8]) -> bool {
            let a = without_zeros(&self.public);
            same(&hash(&[a, &ours.proof, &ours.key]), theirs)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::phone::Phone;
    use super::*;

    #[test]
    fn the_right_code_gives_both_the_same_key() {
        let (srp, phone) = (Srp::new("0427").unwrap(), Phone::new().unwrap());
        let ours = phone.answer("0427", &srp.salt, &srp.public).unwrap();
        let proven = srp.prove(&phone.public, &ours.proof).unwrap();
        assert_eq!(proven.key, ours.key);
        assert!(phone.is_proven(&ours, &proven.proof));
        assert!(!phone.is_proven(&ours, &[0; 64]));
        assert!(phone.answer("0427", &[], &[0; LONG]).is_none());
        assert!(phone.answer("0427", &[], &prime().to_be_bytes()).is_none());
        assert!(phone.answer("0427", &[], &[1; LONG + 1]).is_none());
    }

    #[test]
    fn a_wrong_code_does_not() {
        let (srp, phone) = (Srp::new("0427").unwrap(), Phone::new().unwrap());
        let ours = phone.answer("0428", &srp.salt, &srp.public).unwrap();
        assert!(srp.prove(&phone.public, &ours.proof).is_none());
    }

    #[test]
    fn numbers_that_give_a_known_key_are_refused() {
        for bad in [[0; LONG], prime().to_be_bytes(), [0xff; LONG]] {
            // with these the shared number would be 0
            let srp = Srp::new("0427").unwrap();
            assert!(srp.prove(&bad, &[0; 64]).is_none());
        }
        assert!(Srp::new("1").unwrap().prove(&[1; 5], &[0; 64]).is_none());
        assert!(Srp::new("1").unwrap().prove(&[1; LONG], &[]).is_none());
    }
}
