//! The server alone, for a folder of this computer: `smb-here <folder> <port> <passphrase> [changes]`, until its input ends. Only on
//! this computer's own address, and nobody is told about it.

use std::io::Read;
use std::net::Ipv4Addr;
use std::time::Duration;

use plugin_airdrop::may::Sources;
use plugin_smbshare::server::{Config, Server};
use plugin_smbshare::{Password, Users};
use tg_plugin::login;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ([folder, port, password], more) = args
        .split_first_chunk()
        .ok_or("smb-here <folder> <port> <passphrase> [changes]")?;
    let changes = more == ["changes"];
    if !changes && !more.is_empty() {
        return Err("only \"changes\" can follow".into());
    };
    if !login::is_password(password) {
        return Err("8 to 63 characters".into());
    }
    // no process of this computer writes there: an empty list
    let processes = std::path::Path::new(folder).join("../processes");
    std::fs::create_dir_all(&processes)?;
    let server = Server::start(Config {
        name: "Test".into(),
        host: "test".into(),
        address: Ipv4Addr::LOCALHOST,
        port: port.parse()?,
        card: Sources {
            folder: folder.into(),
            processes,
            root: None,
        },
        users: Users {
            name: login::NOBODY.into(),
            passwords: vec![Password::new(password)],
        },
        changes,
        look: Duration::from_secs(1),
        group: None,
    })?;
    println!("serving {}", server.address);
    std::thread::spawn(move || {
        for event in &server.events {
            println!("{event:?}");
        }
    });
    std::io::stdin().read_to_end(&mut vec![])?;
    Ok(())
}
