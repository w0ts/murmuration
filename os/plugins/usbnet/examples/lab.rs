//! For the test machine (`lab/`) and the trial on the bench, never in a package: the network on the cable alone, a stand-in for `adb`, and what a computer asks.

use std::env::args;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, TcpStream, UdpSocket};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use tg_nearby::mdns::{header, name, write, A, INTERNET};
use tg_usbnet::{clear, Config, Told, UsbNet};

/// What FunctionFS says.
const UNBOUND: u8 = 1;
const ENABLED: u8 = 2;
const DISABLED: u8 = 3;
const GROUP: SocketAddrV4 = SocketAddrV4::new(Ipv4Addr::new(224, 0, 0, 251), 5353);

fn main() -> io::Result<()> {
    let args: Vec<String> = args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["serve", seconds, folder] => {
            serve(seconds.parse().map_err(io::Error::other)?, Path::new(folder))
        }
        ["clear"] => clear(Path::new("/")),
        ["adb", folder, pairs, talks] => adb(
            Path::new(folder),
            pairs.parse().map_err(io::Error::other)?,
            talks.parse().map_err(io::Error::other)?,
        ),
        ["get", from, host] => get(from.parse().map_err(io::Error::other)?, host),
        ["rules"] => rules(),
        ["waits"] => waits(),
        ["listen", port] => listen(port.parse().map_err(io::Error::other)?),
        ["knock", from, to] => knock(from.parse().map_err(io::Error::other)?, to),
        ["stream", path, seconds] => {
            stream(Path::new(path), seconds.parse().map_err(io::Error::other)?)
        }
        ["flood", from, to, seconds] => flood(
            from.parse().map_err(io::Error::other)?,
            to,
            seconds.parse().map_err(io::Error::other)?,
        ),
        ["say", socket, ref words @ ..] => say(Path::new(socket), words),
        ["ask", from] => ask(from.parse().map_err(io::Error::other)?),
        _ => Err(io::Error::other(
            "serve <seconds> <folder> | clear | adb <folder> <pairs> <how often it is connected> | ask <own address> | get <address> <host> | rules | listen <port> | knock <own address> <address:port> | stream <socket> <seconds> | say <the core's socket> <request> | flood <own address> <address:port> <seconds>",
        )),
    }
}

fn serve(seconds: u64, folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let config = Config {
        root: "/".into(),
        folder: folder.into(),
        shown: "Lab".into(),
    };
    let enters = |mut stream: TcpStream| {
        let mut asked = [0; 1000];
        let got = stream.read(&mut asked).unwrap_or(0);
        let asked = String::from_utf8_lossy(&asked[..got]).into_owned();
        let is_right = asked.contains("Host: goggles.local\r\n");
        let code = if is_right { "200 OK" } else { "403 No" };
        let text = format!("HTTP/1.1 {code}\r\nConnection: close\r\n\r\nthe page\n");
        if let Err(e) = stream.write_all(text.as_bytes()) {
            println!("page: {e}");
        }
    };
    let begun = Instant::now();
    let net = UsbNet::start(config, enters, move |told| {
        let at = begun.elapsed().as_millis();
        match told {
            Told::Log(text) => println!("  {at} ms: {text}"),
            Told::Ready(is) => println!("  {at} ms: ready {is:?}"),
            Told::Computer(is) => println!("  {at} ms: computer back {is}"),
            Told::Stays(is) => println!("  {at} ms: stays {is}"),
        }
    })?;
    sleep(Duration::from_secs(seconds));
    let status = fs::read_to_string("/proc/self/status")?;
    let memory = status.lines().filter(|l| l.starts_with("VmRSS"));
    memory.for_each(|l| println!("  {l}"));
    drop(net);
    println!("  ended");
    Ok(())
}

/// Whether `adb` would count as connected here, as the plugin sees it: only its numbers.
fn waits() -> io::Result<()> {
    for process in fs::read_dir("/proc")?.flatten() {
        let has = |at: &Path, name: &str| {
            fs::read_to_string(at.join("comm")).is_ok_and(|c| c.trim_end() == name)
        };
        if !has(&process.path(), "adbd") {
            continue;
        }
        for thread in fs::read_dir(process.path().join("task"))?.flatten() {
            if has(&thread.path(), "->transport") {
                let status = fs::read_to_string(thread.path().join("status"))?;
                let line = status.lines().find(|l| l.starts_with("voluntary"));
                println!("adbd ->transport {}", line.unwrap_or("not known"));
            }
        }
    }
    Ok(())
}

/// One function with so many pairs of endpoints, held until this ends. A computer connects so many times, each time when USB comes, and
/// then there is the thread of `adbd` that sends (this program has to have that name).
fn adb(folder: &Path, pairs: u8, mut talks: u32) -> io::Result<()> {
    let mut descriptors = vec![9, 4, 0, 0, pairs * 2, 0xff, 0x42, 1, 1];
    for end in 1..=pairs {
        descriptors.extend([7, 5, end, 2, 0, 2, 0]);
        descriptors.extend([7, 5, 0x80 | end, 2, 0, 2, 0]);
    }
    let count = u32::from(pairs) * 2 + 1;
    // for high speed only
    let long = 16 + descriptors.len() as u32;
    let head = [3, long, 2, count].map(u32::to_le_bytes).concat();
    let mut control = OpenOptions::new()
        .read(true)
        .write(true)
        .open(folder.join("ep0"))?;
    control.write_all(&[head, descriptors].concat())?;
    let words = b"\x09\x04adb\0";
    let long = 16 + words.len() as u32;
    let head = [2, long, 1, 1].map(u32::to_le_bytes).concat();
    control.write_all(&[&head[..], words].concat())?;
    let _ends: Vec<File> = (1..=pairs * 2)
        .filter_map(|end| File::open(folder.join(format!("ep{end}"))).ok())
        .collect();
    println!("  adb is there");
    let mut event = [0; 12];
    let mut connection = None;
    while control.read(&mut event)? > 0 {
        match event[8] {
            ENABLED if talks > 0 => {
                talks -= 1;
                let (keeps, ended) = std::sync::mpsc::channel::<()>();
                let sends = std::thread::Builder::new().name("->transport".into());
                sends.spawn(move || {
                    (0..5).for_each(|_| sleep(Duration::from_millis(50)));
                    // it never gets one
                    let _ = ended.recv();
                })?;
                connection = Some(keeps);
            }
            DISABLED | UNBOUND => connection = None,
            _ => {}
        }
    }
    drop(connection);
    Ok(())
}

/// The page at this address, asked for by that name.
fn get(from: Ipv4Addr, host: &str) -> io::Result<()> {
    let limit = Duration::from_secs(3);
    let mut stream = TcpStream::connect_timeout(&SocketAddrV4::new(from, 80).into(), limit)?;
    stream.set_read_timeout(Some(limit))?;
    stream.write_all(format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n").as_bytes())?;
    let mut said = String::new();
    stream.read_to_string(&mut said)?;
    println!("{}", said.lines().next().unwrap_or("nothing"));
    Ok(())
}

/// How many rules the kernel has for what comes in.
#[cfg(target_os = "linux")]
fn rules() -> io::Result<()> {
    use rustix::net::netlink::{SocketAddrNetlink, XFRM};
    use rustix::net::{recv, sendto, socket_with, RecvFlags, SendFlags};
    use rustix::net::{AddressFamily, SocketFlags, SocketType};
    const NEW: u16 = 0x13;
    const GET: u16 = 0x15;
    const DONE: u16 = 3;
    // a request for all of them
    const FLAGS: u16 = 0x301;
    let raw = SocketType::RAW;
    let socket = socket_with(
        AddressFamily::NETLINK,
        raw,
        SocketFlags::CLOEXEC,
        Some(XFRM),
    )?;
    let mut ask = vec![];
    ask.extend(16_u32.to_ne_bytes());
    ask.extend(GET.to_ne_bytes());
    ask.extend(FLAGS.to_ne_bytes());
    ask.extend([0; 8]);
    sendto(
        &socket,
        &ask,
        SendFlags::empty(),
        &SocketAddrNetlink::new(0, 0),
    )?;
    let (mut many, mut room) = (0, vec![0; 65536]);
    loop {
        let (long, _) = recv(&socket, &mut room[..], RecvFlags::empty())?;
        let mut rest = &room[..long];
        while let [a, b, c, d, e, f, ..] = *rest {
            match u16::from_ne_bytes([e, f]) {
                DONE => {
                    println!("{many}");
                    return Ok(());
                }
                kind => many += usize::from(kind == NEW),
            }
            let length = u32::from_ne_bytes([a, b, c, d]) as usize;
            rest = rest
                .get(length.next_multiple_of(4).max(16)..)
                .unwrap_or_default();
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn rules() -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// As one of DJI's services: on every address, with TCP and UDP.
fn listen(port: u16) -> io::Result<()> {
    let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    let tcp = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
    std::thread::spawn(move || {
        let mut room = [0; 100];
        while let Ok((_, from)) = udp.recv_from(&mut room) {
            // who asked may be gone
            let _ = udp.send_to(b"there", from);
        }
    });
    for stream in tcp.incoming() {
        stream?.write_all(b"there")?;
    }
    Ok(())
}

/// Whether one is there, by TCP and by UDP.
fn knock(from: Ipv4Addr, to: &str) -> io::Result<()> {
    let wait = Duration::from_secs(2);
    let mut said = [0; 5];
    let to: std::net::SocketAddr = to.parse().map_err(io::Error::other)?;
    let tcp = TcpStream::connect_timeout(&to, wait);
    let tcp = tcp.and_then(|mut s| s.read_exact(&mut said));
    let udp = UdpSocket::bind(SocketAddrV4::new(from, 0))?;
    udp.set_read_timeout(Some(wait))?;
    udp.send_to(b"?", to)?;
    let udp = udp.recv_from(&mut said);
    let word = |is: bool| if is { "open" } else { "closed" };
    println!("tcp {} udp {}", word(tcp.is_ok()), word(udp.is_ok()));
    Ok(())
}

/// Somebody uses this socket for so long.
fn stream(path: &Path, seconds: u64) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let listener = UnixListener::bind(path)?;
    let _there = UnixStream::connect(path)?;
    let _here = listener.accept()?;
    sleep(Duration::from_secs(seconds));
    fs::remove_file(path)
}

/// One request to the core (`os/core/CHANNEL.md`), and its answer.
fn say(socket: &Path, words: &[&str]) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(Duration::from_secs(3)))?;
    stream.write_all(format!("7\t{}\n", words.join("\t")).as_bytes())?;
    let answer = BufReader::new(stream).lines().find(|line| {
        let is_it = |l: &String| ["ok\t7", "no\t7"].iter().any(|a| l.starts_with(a));
        line.as_ref().map_or(true, is_it)
    });
    println!("  core: {}", answer.transpose()?.unwrap_or_default());
    Ok(())
}

/// Packets without a pause.
fn flood(from: Ipv4Addr, to: &str, seconds: u64) -> io::Result<()> {
    let socket = UdpSocket::bind(SocketAddrV4::new(from, 0))?;
    let (begun, mut sent) = (Instant::now(), 0_u64);
    while begun.elapsed() < Duration::from_secs(seconds) {
        // a full room is part of it
        sent += u64::from(socket.send_to(&[0; 300], to).is_ok());
    }
    println!("  {sent} packets");
    Ok(())
}

/// As a computer that looks for the name on this one of its networks.
fn ask(from: Ipv4Addr) -> io::Result<()> {
    let socket = UdpSocket::bind(SocketAddrV4::new(from, 0))?;
    rustix::net::sockopt::set_ip_multicast_if(&socket, &from)?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut question = header(7, 0, 1, 0);
    question.extend(write(&name("goggles.local")));
    question.extend([A, INTERNET].map(u16::to_be_bytes).concat());
    socket.send_to(&question, GROUP)?;
    let mut reply = [0; 1500];
    let (long, who) = socket.recv_from(&mut reply)?;
    let end = &reply[long.saturating_sub(4)..long];
    println!("  goggles.local is {end:?}, says {}", who.ip());
    Ok(())
}
