//! The host name a program says in clear when it connects: in TLS' first message, or in a plain web request.

use crate::dns::clean;
use crate::packet::number;

const LONGEST: usize = 253;

/// From the first bytes of a connection. A first message in several packets is only read as far as the first one goes.
pub fn host(body: &[u8]) -> Option<String> {
    let name = if body.first() == Some(&22) {
        tls(body)?
    } else {
        web(body)?
    };
    let fine = !name.is_empty() && name.len() <= LONGEST;
    fine.then(|| clean(name)).filter(|n| n.contains('.'))
}

fn tls(body: &[u8]) -> Option<&[u8]> {
    // the record's head has 5 bytes, the message's 4, then version and random
    if body.get(1) != Some(&3) || body.get(5) != Some(&1) {
        return None;
    }
    let mut at = 5 + 4 + 2 + 32;
    at += usize::from(*body.get(at)?) + 1;
    at += usize::from(number(body, at)?) + 2;
    at += usize::from(*body.get(at)?) + 1;
    at += 2;
    loop {
        let (kind, length) = (number(body, at)?, usize::from(number(body, at + 2)?));
        at += 4;
        if kind == 0 {
            // a list with one name: its length, the kind 0, the name's length
            if *body.get(at + 2)? != 0 {
                return None;
            }
            let name = usize::from(number(body, at + 3)?);
            return body.get(at + 5..at + 5 + name);
        }
        at += length;
    }
}

fn web(body: &[u8]) -> Option<&[u8]> {
    const WAYS: [&[u8]; 5] = [b"GET ", b"POST ", b"HEAD ", b"PUT ", b"CONNECT "];
    if !WAYS.iter().any(|w| body.starts_with(w)) {
        return None;
    }
    let mut lines = body.split(|b| *b == b'\n');
    let line = lines.find(|l| l.len() > 5 && l[..5].eq_ignore_ascii_case(b"host:"))?;
    let name = line[5..].trim_ascii();
    name.split(|b| *b == b':').next()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn made(name: &str) -> Vec<u8> {
        let n = name.len() as u16;
        let mut extensions = vec![0, 10, 0, 2, 0, 0, 0, 0];
        for length in [n + 5, n + 3] {
            extensions.extend(length.to_be_bytes());
        }
        extensions.push(0);
        extensions.extend(n.to_be_bytes());
        extensions.extend(name.as_bytes());
        let mut hello = vec![3, 3];
        hello.extend([9; 32]);
        hello.extend([1, 5, 0, 2, 19, 1, 1, 0]);
        hello.extend((extensions.len() as u16).to_be_bytes());
        hello.extend(extensions);
        let mut all = vec![22, 3, 1];
        all.extend((hello.len() as u16 + 4).to_be_bytes());
        all.extend([1, 0]);
        all.extend((hello.len() as u16).to_be_bytes());
        all.extend(hello);
        all
    }

    #[test]
    fn names_in_clear() {
        assert_eq!(host(&made("Api.example.com")).unwrap(), "api.example.com");
        let web = b"GET /secret HTTP/1.1\r\nhost: www.example.com:80\r\n\r\n";
        assert_eq!(host(web).unwrap(), "www.example.com");
        assert_eq!(host(b"\x16\x03"), None);
        assert_eq!(host(b"anything else"), None);
    }

    #[test]
    fn hostile_hellos_do_no_harm() {
        let good = made("api.example.com");
        for n in 0..good.len() {
            assert_eq!(host(&good[..n]), None);
        }
        let mut random = crate::testing::Random::new(3);
        for _ in 0..200_000 {
            let mut bad = good.clone();
            for _ in 0..3 {
                let at = random.below(bad.len());
                bad[at] = random.next() as u8;
            }
            assert!(host(&bad).is_none_or(|n| n.len() <= LONGEST && !n.contains('\n')));
        }
    }
}
