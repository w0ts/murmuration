//! Home's part for fpvOS (src/fpvos) without the rest of Home, for the receivers' rig (not in this source).
//! A test program for the rig, added after the package was built: it is in no package, and SOURCE.txt's sum of rust is without it.
//! It does what Home does in each round:
//! run/radio/want becomes fpvOS's own requests, and fpvOS's own files become those of run/radio. Nobody flies here, and DJI has no drone.
//!
//!   fpvos_side <root> <boot id file>
//!
//! SPDX-License-Identifier: AGPL-3.0-or-later

use std::path::PathBuf;
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use home_pages::fpvos::{begin, Asks};
use home_pages::home::Ground;
use home_ui::tg;

const ROUND: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [root, boot] = &args[..] else {
        eprintln!("usage: fpvos_side <root> <boot id file>");
        return ExitCode::from(2);
    };
    let Ok(id) = std::fs::read_to_string(boot) else {
        eprintln!("fpvos_side: no boot id");
        return ExitCode::FAILURE;
    };
    begin(root, boot);
    let mut asks = Asks::new(root.clone());
    loop {
        asks.step(id.trim(), || Ground::Free, tg::now());
        asks.settles(id.trim());
        thread::sleep(ROUND);
    }
}
