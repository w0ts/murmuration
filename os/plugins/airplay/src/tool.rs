//! What somebody with the cable can ask for on the goggles. Never part of the running plugin.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use tg_plugin::Result;

use crate::trace::told;

const CORE: &str = "/data/tinkerglass/run/core/core.sock";
const PORT: u16 = 7000;
const WAITS: Duration = Duration::from_secs(4);
const SWITCHES_IN: Duration = Duration::from_secs(15);
const ANSWER_MAX: u64 = 64 << 10;

/// The first message of a pairing for this time only: method 0, step 1, flags 16.
const FIRST: &[u8] = &[0, 1, 0, 6, 1, 1, 19, 1, 16];

pub fn main(args: &[String]) -> Result<()> {
    match args {
        [what, address] if what == "ask" => ask((address.parse::<Ipv4Addr>()?, PORT).into()),
        [what, id] if what == "again" => {
            println!("{id}: {}", again(Path::new(CORE), id)?);
            Ok(())
        }
        _ => Err("ask <address>, or again <service>".into()),
    }
}

/// Whether a receiver takes us at all. Only what every phone asks for first: no picture, no code.
fn ask(to: SocketAddr) -> Result<()> {
    let SocketAddr::V4(home) = to else {
        return Err("an address of version 4".into());
    };
    if !(home.ip().is_private() || home.ip().is_link_local() || home.ip().is_loopback()) {
        return Err("only in the own network".into());
    }
    println!("GET /info\n{}", answer(to, "GET /info RTSP/1.0", &[])?);
    let first = "POST /pair-setup HTTP/1.1\r\nX-Apple-HKP: 4";
    println!("POST /pair-setup, step 1\n{}", answer(to, first, FIRST)?);
    Ok(())
}

/// Head and content, without names and numbers of the device.
fn answer(to: SocketAddr, first: &str, body: &[u8]) -> Result<String> {
    let mut stream = TcpStream::connect_timeout(&to, WAITS)?;
    stream.set_read_timeout(Some(WAITS))?;
    let long = body.len();
    let kind = "Content-Type: application/octet-stream";
    let head = format!(
        "{first}\r\nCSeq: 1\r\nUser-Agent: AirPlay/{}\r\n{kind}\r\nContent-Length: {long}\r\n\r\n",
        crate::info::VERSION
    );
    stream.write_all(&[head.as_bytes(), body].concat())?;
    let mut from = BufReader::new(stream.take(ANSWER_MAX));
    let (mut head, mut long) = (String::new(), 0);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line)? <= 2 {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                long = value.trim().parse()?;
            }
        }
        head += &format!("  {}\n", line.trim_end());
    }
    let mut body = vec![];
    from.take(long).read_to_end(&mut body)?;
    let told = if first.starts_with("GET") {
        told(&body)
    } else {
        crate::trace::step(&body)
    };
    Ok(format!("{head} {told}"))
}

/// Off and on. Gives what became of it. A plugin whose file was replaced runs from the new one afterwards.
fn again(core: &Path, id: &str) -> Result<String> {
    let mut stream = UnixStream::connect(core)?;
    stream.set_read_timeout(Some(WAITS))?;
    let mut from = BufReader::new(stream.try_clone()?);
    writeln!(stream, "1\toff\t{id}")?;
    until(&mut from, "1", id, &["off", "failed"])?;
    writeln!(stream, "2\ton\t{id}")?;
    until(&mut from, "2", id, &["on", "failed"])
}

/// Reads until the request with this number was accepted and the service is so.
fn until(from: &mut impl BufRead, number: &str, id: &str, wanted: &[&str]) -> Result<String> {
    let end = Instant::now() + SWITCHES_IN;
    let (mut accepted, mut ours) = (false, false);
    while Instant::now() < end {
        let mut line = String::new();
        if from.read_line(&mut line)? == 0 {
            return Err("the core closed the connection".into());
        }
        let fields: Vec<&str> = line.trim_end_matches('\n').split('\t').collect();
        match fields[..] {
            ["ok", n, ..] if n == number => accepted = true,
            ["no", n, why, ..] if n == number => return Err(why.into()),
            ["service", name, ..] => ours = name == id,
            ["phase", phase, ..] if accepted && ours && wanted.contains(&phase) => {
                return Ok(phase.into());
            }
            _ => {}
        }
    }
    Err("it took too long".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Folder;
    use std::net::TcpListener;
    use std::os::unix::net::UnixListener;
    use std::thread;

    #[test]
    fn it_tells_what_a_receiver_says_without_its_name() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let to = listener.local_addr().unwrap();
        thread::spawn(move || {
            let list = crate::plist::dict([("name", crate::plist::text("Zoe's Mac"))]);
            let list = crate::plist::write(&list);
            for (code, body) in [("200 OK", &list[..]), ("403 Forbidden", &[])] {
                let mut stream = listener.accept().unwrap().0;
                let _ = stream.read(&mut [0; 1024]).unwrap();
                let long = body.len();
                let head = format!("RTSP/1.0 {code}\r\nContent-Length: {long}\r\n\r\n");
                stream.write_all(&[head.as_bytes(), body].concat()).unwrap();
            }
        });
        let info = answer(to, "GET /info RTSP/1.0", &[]).unwrap();
        assert!(
            info.contains("200 OK") && info.contains("name: (text of 9)"),
            "{info}"
        );
        let first = answer(to, "POST /pair-setup HTTP/1.1", FIRST).unwrap();
        assert!(first.contains("403 Forbidden"));
        assert!(ask(([8, 8, 8, 8], PORT).into()).is_err());
    }

    #[test]
    fn it_switches_a_service_off_and_on() {
        let folder = Folder::new("tool");
        let core = folder.0.join("c");
        let listener = UnixListener::bind(&core).unwrap();
        let requests = thread::spawn(move || {
            let mut stream = listener.accept().unwrap().0;
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let mut heard = String::new();
            // what was before does not count, and neither does another service
            write!(
                stream,
                "tg-core\t1\nservice\tairplay\tAirPlay\nphase\toff\n"
            )
            .unwrap();
            for (number, last) in [("1", "off"), ("2", "on")] {
                from.read_line(&mut heard).unwrap();
                write!(stream, "ok\t{number}\nservice\tx\tX\nphase\t{last}\n").unwrap();
                write!(stream, "service\tairplay\tA\nphase\tstopping\nend\n").unwrap();
                write!(stream, "service\tairplay\tA\nphase\t{last}\nend\n").unwrap();
            }
            heard
        });
        assert_eq!(again(&core, "airplay").unwrap(), "on");
        assert_eq!(
            requests.join().unwrap(),
            "1\toff\tairplay\n2\ton\tairplay\n"
        );
    }
}
