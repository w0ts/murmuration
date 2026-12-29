//! For the tests with a real kernel: made-up programs of DJI's and ours, and the internet in the other container.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, UdpSocket};
use std::os::unix::fs::{symlink, PermissionsExt};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

use super::bench::{self, Bench};

pub const SHORT: Duration = Duration::from_millis(700);
pub const FAR: [&str; 2] = ["203.0.113.10", "2001:db8::10"];

pub fn output(program: &str, args: &[&str]) -> String {
    let done = Command::new(program).args(args).output().unwrap();
    assert!(
        done.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
    String::from_utf8(done.stdout).unwrap()
}

/// What a made-up program does: `tcp`, `udp` or `name`, where to, and what it says. Success: there was an answer.
fn call(args: &[String]) -> Option<()> {
    let udp = |to: SocketAddr, data: &[u8]| {
        let any = if to.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
        let socket = UdpSocket::bind(any).ok()?;
        socket.set_read_timeout(Some(SHORT)).ok()?;
        socket.connect(to).ok()?;
        socket.send(data).ok()?;
        let mut answer = [0; 512];
        socket.recv(&mut answer).ok().map(drop)
    };
    let to = args[1].parse().ok()?;
    match args[0].as_str() {
        "udp" => udp(to, b"hello"),
        "name" => {
            let mut question = vec![0, 7, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            for part in args[2].split('.') {
                question.push(part.len() as u8);
                question.extend(part.as_bytes());
            }
            let kind = if args[3] == "6" { 28 } else { 1 };
            question.extend([0, 0, kind, 0, 1]);
            udp(to, &question)
        }
        _ => {
            let mut stream = TcpStream::connect_timeout(&to, SHORT).ok()?;
            stream.set_read_timeout(Some(SHORT)).ok()?;
            let text = args.get(2).map_or("hello", String::as_str);
            stream.write_all(text.as_bytes()).ok()?;
            stream.read_exact(&mut vec![0; text.len()]).ok()
        }
    }
}

pub struct Net {
    pub b: Bench,
    pub router: String,
    pub has_ipv6: bool,
}

impl Net {
    pub fn new(name: &str, tools: &[(&str, &str)]) -> Self {
        let b = Bench::new(name, |dir| {
            for folder in ["system/bin", "ours", "theirs"] {
                fs::create_dir_all(dir.join(folder)).unwrap();
            }
            for (name, program) in tools {
                let real = output("which", &[program]);
                symlink(real.trim(), dir.join("system/bin").join(name)).unwrap();
            }
            for program in ["theirs/dji_a", "theirs/dji_b", "ours/service"] {
                fs::copy(env::current_exe().unwrap(), dir.join(program)).unwrap();
                fs::set_permissions(dir.join(program), fs::Permissions::from_mode(0o755)).unwrap();
            }
            bench::on_the_ground(dir);
        });
        let router = env::var("OUTSIDE").unwrap();
        let has_ipv6 = env::var_os("NO_IPV6").is_none();
        Net {
            b,
            router,
            has_ipv6,
        }
    }
    pub fn run(&self, program: &str, args: &[&str]) -> bool {
        let mut command = Command::new(self.b.dir.join(program));
        command
            .env("CALLER", "1")
            .args(args)
            .status()
            .unwrap()
            .success()
    }
    pub fn dji(&self, args: &[&str]) -> bool {
        self.run("theirs/dji_a", args)
    }
    pub fn far(&self, i: usize, port: u16) -> String {
        SocketAddr::new(FAR[i].parse::<IpAddr>().unwrap(), port).to_string()
    }
    /// Some time for the core, which runs in this program.
    pub fn turn(&mut self) {
        let end = Instant::now() + Duration::from_millis(1300);
        self.b.until("later", |_| Instant::now() > end);
    }
    pub fn inner_works(&self) {
        let router = |port: u16| format!("{}:{port}", self.router);
        for port in [80, 443] {
            assert!(self.dji(&["tcp", &router(port)]), "inner tcp {port}");
        }
        assert!(self.dji(&["udp", &router(9000)]), "inner udp");
        if self.has_ipv6 {
            assert!(self.dji(&["udp", "[fd00:7::3]:9000"]), "inner udp, IPv6");
        }
        // its own loopback
        let here = UdpSocket::bind("127.0.0.1:0").unwrap();
        here.set_read_timeout(Some(SHORT)).unwrap();
        let caller = UdpSocket::bind("127.0.0.1:0").unwrap();
        caller.send_to(b"x", here.local_addr().unwrap()).unwrap();
        here.recv(&mut [0; 4]).expect("loopback");
    }
}

/// One after the other; and what the made-up programs are.
pub fn run(tests: &[(&str, fn())]) {
    let args: Vec<String> = env::args().skip(1).collect();
    if env::var_os("CALLER").is_some() {
        std::process::exit(i32::from(call(&args).is_none()));
    }
    assert!(
        Path::new("/.dockerenv").exists(),
        "only in a container: tests/kernel.sh"
    );
    for (name, test) in tests {
        println!("{name}");
        test();
        println!("  ok");
    }
}
