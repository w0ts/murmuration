//! The wrapping around the login (RFC 4178), of which only NTLM is offered. Only the few forms that SMB clients send.

const SEQUENCE: u8 = 0x30;
const OBJECT: u8 = 0x06;
const OCTETS: u8 = 0x04;
const NUMBER: u8 = 0x0a;
const APPLICATION: u8 = 0x60;
const FIRST: u8 = 0xa0;
const SECOND: u8 = 0xa1;
const THIRD: u8 = 0xa2;
const FOURTH: u8 = 0xa3;

const SPNEGO: &[u8] = &[0x2b, 6, 1, 5, 5, 2];
const NTLM: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 2, 2, 10];
const RAW: &[u8] = b"NTLMSSP\0";

#[derive(Debug, PartialEq)]
pub enum Token<'a> {
    /// NTLM without a wrapping.
    Raw(&'a [u8]),
    /// `kinds`: the list of logins that the client knows, as it was sent. `ntlm`: when its first choice is ours.
    First {
        kinds: &'a [u8],
        ntlm: Option<&'a [u8]>,
    },
    /// `proof`: that nobody changed the list.
    Next {
        ntlm: &'a [u8],
        proof: Option<&'a [u8]>,
    },
}

/// Takes the first element from `rest`: what kind it is, and what is in it.
fn take<'a>(rest: &mut &'a [u8]) -> Option<(u8, &'a [u8])> {
    let (&kind, tail) = rest.split_first()?;
    let (&first, mut tail) = tail.split_first()?;
    let mut long = usize::from(first);
    if first >= 0x80 {
        let count = usize::from(first & 0x7f);
        if !(1..=3).contains(&count) {
            return None;
        }
        let (number, after) = tail.split_at_checked(count)?;
        long = number.iter().fold(0, |n, b| n << 8 | usize::from(*b));
        tail = after;
    }
    let (inside, after) = tail.split_at_checked(long)?;
    *rest = after;
    Some((kind, inside))
}

fn only(kind: u8, mut from: &[u8]) -> Option<&[u8]> {
    take(&mut from)
        .filter(|(k, _)| *k == kind)
        .map(|(_, inside)| inside)
}

/// `None`: broken, or without NTLM.
pub fn read(token: &[u8]) -> Option<Token<'_>> {
    if token.starts_with(RAW) {
        return Some(Token::Raw(token));
    }
    let mut rest = token;
    match take(&mut rest)? {
        (APPLICATION, mut inside) => {
            if take(&mut inside)? != (OBJECT, SPNEGO) {
                return None;
            }
            first(only(SEQUENCE, only(FIRST, inside)?)?)
        }
        (SECOND, inside) => next(only(SEQUENCE, inside)?),
        _ => None,
    }
}

fn first(mut fields: &[u8]) -> Option<Token<'_>> {
    let (mut kinds, mut ntlm) = (None, None);
    while !fields.is_empty() {
        match take(&mut fields)? {
            (FIRST, list) => kinds = Some(list),
            (THIRD, token) => ntlm = Some(only(OCTETS, token)?),
            _ => {}
        }
    }
    let kinds = kinds?;
    let mut list = only(SEQUENCE, kinds)?;
    let (mut has_ours, mut ours_first) = (false, true);
    while !list.is_empty() {
        let ours = take(&mut list)? == (OBJECT, NTLM);
        ours_first &= has_ours || ours;
        has_ours |= ours;
    }
    has_ours.then_some(Token::First {
        kinds,
        ntlm: ntlm.filter(|_| ours_first),
    })
}

fn next(mut fields: &[u8]) -> Option<Token<'_>> {
    let (mut ntlm, mut proof) = (None, None);
    while !fields.is_empty() {
        match take(&mut fields)? {
            (THIRD, token) => ntlm = Some(only(OCTETS, token)?),
            (FOURTH, token) => proof = Some(only(OCTETS, token)?),
            _ => {}
        }
    }
    Some(Token::Next { ntlm: ntlm?, proof })
}

fn put(kind: u8, inside: &[u8]) -> Vec<u8> {
    let [_, high, middle, low] = crate::bytes::len32(inside).to_be_bytes();
    let long: &[u8] = match inside.len() {
        0..0x80 => &[low],
        0x80..0x100 => &[0x81, low],
        0x100..0x1_0000 => &[0x82, middle, low],
        _ => &[0x83, high, middle, low],
    };
    [&[kind], long, inside].concat()
}

/// What we offer, before the client says anything.
pub fn offer() -> Vec<u8> {
    let kinds = put(FIRST, &put(SEQUENCE, &put(OBJECT, NTLM)));
    let init = put(FIRST, &put(SEQUENCE, &kinds));
    put(APPLICATION, &[put(OBJECT, SPNEGO), init].concat())
}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Done = 0,
    More = 1,
    /// It goes on with our choice instead of the client's, and wants the proof.
    Proof = 3,
}

pub fn answer(state: State, ntlm: Option<&[u8]>, proof: Option<&[u8]>) -> Vec<u8> {
    let mut fields = put(FIRST, &put(NUMBER, &[state as u8]));
    if state != State::Done {
        fields.extend(put(SECOND, &put(OBJECT, NTLM)));
    }
    for (kind, value) in [(THIRD, ntlm), (FOURTH, proof)] {
        if let Some(value) = value {
            fields.extend(put(kind, &put(OCTETS, value)));
        }
    }
    put(SECOND, &put(SEQUENCE, &fields))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::damaged;

    const KERBEROS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x12, 1, 2, 2];

    /// As a client begins. `kinds`: in its order.
    pub fn begin(kinds: &[&[u8]], ntlm: &[u8]) -> Vec<u8> {
        let all = kinds
            .iter()
            .flat_map(|k| put(OBJECT, k))
            .collect::<Vec<_>>();
        let list = put(FIRST, &put(SEQUENCE, &all));
        let fields = [list, put(THIRD, &put(OCTETS, ntlm))].concat();
        let init = put(FIRST, &put(SEQUENCE, &fields));
        put(APPLICATION, &[put(OBJECT, SPNEGO), init].concat())
    }

    #[test]
    fn a_login_begins() {
        let long = [9; 300];
        let read_back = |kinds: &[&[u8]]| match read(&begin(kinds, &long)) {
            Some(Token::First { ntlm, .. }) => Some(ntlm.map(<[u8]>::to_vec)),
            None => None,
            other => panic!("{other:?}"),
        };
        assert_eq!(read_back(&[NTLM, KERBEROS]), Some(Some(long.to_vec())));
        assert_eq!(
            read_back(&[KERBEROS, NTLM]),
            Some(None),
            "that is Kerberos'"
        );
        assert_eq!(read_back(&[KERBEROS]), None);
        assert!(matches!(
            read(&offer()),
            Some(Token::First { ntlm: None, .. })
        ));
    }

    #[test]
    fn it_goes_on() {
        let sent = answer(State::More, Some(b"abc"), Some(b"proof"));
        let next = Token::Next {
            ntlm: b"abc",
            proof: Some(b"proof"),
        };
        assert_eq!(read(&sent), Some(next));
        assert_eq!(read(b"NTLMSSP\0x"), Some(Token::Raw(b"NTLMSSP\0x")));
    }

    #[test]
    fn broken_ones_never_crash() {
        let good = begin(&[KERBEROS, NTLM], &[7; 200]);
        for bad in
            damaged(&good, 20_000).chain(damaged(&answer(State::More, Some(b"a"), None), 5_000))
        {
            let _ = read(&bad);
        }
        assert_eq!(read(&[0x60, 0x84, 0xff, 0xff, 0xff, 0xff]), None);
        assert_eq!(read(&[]), None);
    }
}
