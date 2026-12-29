//! A phone's connection. After the pairing everything on it is encrypted, in blocks of at most 1 KB.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce, Tag};

use crate::pairing::derive;
use crate::rtsp::{self, Request};

const BLOCK: usize = 1024;
const TAG: usize = 16;

/// One direction: counts what it seals or opens.
pub struct Sealer {
    cipher: ChaCha20Poly1305,
    count: u64,
}

impl Sealer {
    pub fn new(key: &[u8; 32]) -> Self {
        Sealer {
            cipher: ChaCha20Poly1305::new(Key::from_slice(key)),
            count: 0,
        }
    }

    fn nonce(&mut self) -> Nonce {
        let mut nonce = Nonce::default();
        nonce[4..].copy_from_slice(&self.count.to_le_bytes());
        self.count += 1;
        nonce
    }

    /// In place; gives the tag that goes behind it. `with`: what is sealed together with it.
    pub fn seal(&mut self, with: &[u8], plain: &mut [u8]) -> io::Result<[u8; TAG]> {
        let nonce = self.nonce();
        self.cipher
            .encrypt_in_place_detached(&nonce, with, plain)
            .map(Into::into)
            .map_err(|_| broken("cannot encrypt"))
    }

    /// In place, and without the tag. The counter also moves on for a wrong one: that ends the connection anyway.
    pub fn open<'a>(&mut self, with: &[u8], sealed: &'a mut [u8]) -> Option<&'a mut [u8]> {
        let nonce = self.nonce();
        let (inner, tag) = sealed.split_at_mut(sealed.len().checked_sub(TAG)?);
        let tag = Tag::from_slice(tag);
        self.cipher
            .decrypt_in_place_detached(&nonce, with, inner, tag)
            .ok()?;
        Some(inner)
    }
}

struct Keys {
    from: Sealer,
    to: Sealer,
}

pub struct Line {
    stream: TcpStream,
    keys: Option<Keys>,
    /// Came, but its block is not whole yet.
    sealed: Vec<u8>,
    plain: Vec<u8>,
}

fn broken(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

impl Line {
    pub fn new(stream: TcpStream) -> Self {
        Line {
            stream,
            keys: None,
            sealed: vec![],
            plain: vec![],
        }
    }

    /// From the next byte on.
    pub fn encrypt(&mut self, shared: &[u8]) -> io::Result<()> {
        self.encrypt_with(
            shared,
            b"Control-Salt",
            b"Control-Write-Encryption-Key",
            b"Control-Read-Encryption-Key",
        )
    }

    /// `from`, `to`: the names of the keys for what comes and what goes.
    pub fn encrypt_with(
        &mut self,
        shared: &[u8],
        salt: &[u8],
        from: &[u8],
        to: &[u8],
    ) -> io::Result<()> {
        if !self.plain.is_empty() {
            return Err(broken(
                "something came between the pairing and the encryption",
            ));
        }
        let key = |name: &[u8]| Sealer::new(&derive(shared, salt, name));
        self.keys = Some(Keys {
            from: key(from),
            to: key(to),
        });
        Ok(())
    }

    /// `None`: the phone closed it.
    pub fn next(&mut self) -> io::Result<Option<Request>> {
        loop {
            if let Some(request) = self.whole(rtsp::parse)? {
                return Ok(Some(request));
            }
            if !self.more()? {
                return Ok(None);
            }
        }
    }

    /// `parse`: gives what is whole, and its length. `None`: more has to come.
    pub fn whole<T>(
        &mut self,
        parse: impl Fn(&[u8]) -> Result<Option<(T, usize)>, rtsp::Bad>,
    ) -> io::Result<Option<T>> {
        let parsed = parse(&self.plain).map_err(|_| broken("not a message of this protocol"))?;
        Ok(parsed.map(|(message, used)| {
            self.plain.drain(..used);
            message
        }))
    }

    pub fn send(&mut self, all: &[u8]) -> io::Result<()> {
        match &mut self.keys {
            Some(keys) => self.stream.write_all(&seal_blocks(&mut keys.to, all)?),
            None => self.stream.write_all(all),
        }
    }

    /// Reads once: it waits only while nothing at all is there. False: the other side closed it.
    pub fn more(&mut self) -> io::Result<bool> {
        let mut buffer = [0; 2 + BLOCK + TAG];
        let got = self.stream.read(&mut buffer)?;
        let Some(keys) = &mut self.keys else {
            self.plain.extend_from_slice(&buffer[..got]);
            return Ok(got > 0);
        };
        self.sealed.extend_from_slice(&buffer[..got]);
        let mut used = 0;
        while let Some(&[low, high]) = self.sealed.get(used..used + 2) {
            let long = usize::from(u16::from_le_bytes([low, high]));
            if long > BLOCK {
                return Err(broken("a block is too long"));
            }
            let end = used + 2 + long + TAG;
            let Some(sealed) = self.sealed.get_mut(used + 2..end) else {
                break;
            };
            let inner = keys
                .from
                .open(&[low, high], sealed)
                .ok_or_else(|| broken("a block is not from this phone"))?;
            self.plain.extend_from_slice(inner);
            used = end;
        }
        self.sealed.drain(..used);
        Ok(got > 0)
    }
}

fn seal_blocks(to: &mut Sealer, all: &[u8]) -> io::Result<Vec<u8>> {
    let mut out = Vec::with_capacity(all.len() + (all.len() / BLOCK + 1) * (2 + TAG));
    for block in all.chunks(BLOCK) {
        let long = (block.len() as u16).to_le_bytes();
        out.extend_from_slice(&long);
        let start = out.len();
        out.extend_from_slice(block);
        let tag = to.seal(&long, &mut out[start..])?;
        out.extend_from_slice(&tag);
    }
    Ok(out)
}

/// The phone's side of the same line.
#[cfg(test)]
impl Line {
    pub fn encrypt_as_phone(&mut self, shared: &[u8]) {
        self.encrypt(shared).unwrap();
        self.keys = self.keys.take().map(|keys| Keys {
            from: keys.to,
            to: keys.from,
        });
    }

    /// The code and the body of an answer.
    pub fn answer(&mut self) -> io::Result<(u16, Vec<u8>)> {
        loop {
            if let Some(end) = self.plain.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8(self.plain[..end].to_vec()).unwrap();
                let long = head
                    .lines()
                    .find_map(|l| l.strip_prefix("Content-Length: "))
                    .map_or(0, |n| n.parse().unwrap());
                if self.plain.len() >= end + 4 + long {
                    let body = self.plain[end + 4..end + 4 + long].to_vec();
                    self.plain.drain(..end + 4 + long);
                    let code = head.split(' ').nth(1).unwrap().parse().unwrap();
                    return Ok((code, body));
                }
            }
            if !self.more()? {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
        }
    }
}
