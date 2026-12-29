use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Instant;

use super::net::{Net, SHORT};

/// How long a new connection takes, and how much goes through one. What comes back has to be what was sent.
pub fn speed(label: &str, n: &Net) {
    let to: SocketAddr = n.far(0, 443).parse().unwrap();
    let start = Instant::now();
    for _ in 0..50 {
        drop(TcpStream::connect_timeout(&to, SHORT).unwrap());
    }
    let connect = start.elapsed() / 50;
    let mut stream = TcpStream::connect(to).unwrap();
    let start = Instant::now();
    let block: Vec<u8> = (0..65536_u32).map(|i| (i * i >> 7) as u8).collect();
    let mut back = vec![0; block.len()];
    for _ in 0..800 {
        stream.write_all(&block).unwrap();
        stream.read_exact(&mut back).unwrap();
        assert!(back == block, "something else came back");
    }
    let rate = 800.0 * 65536.0 * 2.0 / 1e6 / start.elapsed().as_secs_f64();
    println!("    {label}: connect {connect:?}, {rate:.0} MB/s");
}
