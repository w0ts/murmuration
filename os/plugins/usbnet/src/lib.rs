//! The goggles on the USB cable, as any computer knows it: a network adapter with one device in it, `http://goggles.local`. No program, no
//! driver and no setting on the computer.
//!
//! | Computer | Adapter |
//! |---|---|
//! | macOS, iPadOS, Linux | CDC-ECM: ours. DJI's kernel has none, `kernel/` has the module for it |
//! | Windows | RNDIS: DJI's own, there from the start |
//!
//! Everything is in memory: off and on, and USB is as DJI made it.

mod adb;
mod away;
mod back;
mod dhcp;
mod door;
mod gadget;
mod keeper;
mod lenders;
mod mark;
mod name;
mod proof;
mod script;
mod settings;
mod tries;
mod used;
mod wall;
mod work;

use std::io;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub use back::Back;
use gadget::Gadget;
use mark::Mark;
use settings::Settings;
use tries::Tries;
use wall::Wall;
use work::Work;

/// Of ours among the services' lasting ones.
const KEPT: &str = "data/tinkerglass/data/usbnet";
/// What the kernel puts off for a moment may still bring the goggles down after a change.
const CALM: Duration = Duration::from_secs(1);
/// So many networks of ours are tried, when the goggles are in one with the same addresses already.
const TURNS: u8 = 8;

/// Why there is no adapter of ours, for the user.
pub const REFUSED: &str = "Not available on this system";
/// Whoever is in another network of the goggles could get to the computer. As soon as that ends the adapter comes.
pub const FORWARDS: &str = "Off: IP forwarding on";
/// See [`allow`].
pub const SPENT: &str = "Off: unclean shutdown. Retry: USB network off, on";
/// A computer is on the cable and does not set USB up any more.
pub const LOST: &str = "USB not connected. Retry: cable out, in";
/// Until USB is let go the next time.
pub const STAYS: &str = "Adapter still in USB";

pub enum Told {
    Log(String),
    /// `Err`: why a computer other than one with Windows will not find the goggles.
    Ready(Result<(), &'static str>),
    /// Whether the computer on the cable set USB up again after a change. `false` is said first: [`LOST`].
    Computer(bool),
    /// Whether our adapter is in another mode than ours: [`STAYS`]. `true` is said first.
    Stays(bool),
}

/// It works until this is dropped. Then the adapter is taken out of USB: `adb` is away for a moment, as when it came.
pub struct UsbNet {
    over: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    root: PathBuf,
}

pub struct Config {
    /// `/` on the goggles.
    pub root: PathBuf,
    /// For what is needed while it runs.
    pub folder: PathBuf,
    /// The goggles' name in the computer's lists.
    pub shown: String,
}

impl UsbNet {
    /// `enters`: a browser on the cable.
    pub fn start(
        config: Config,
        enters: impl Fn(TcpStream) + Send + 'static,
        tell: impl Fn(Told) + Send + 'static,
    ) -> io::Result<Self> {
        let over = Arc::new(AtomicBool::new(false));
        let root = config.root.clone();
        let mut work = Work::new(config, over.clone(), tell);
        let thread = thread::Builder::new()
            .name("usbnet".into())
            .spawn(move || work.run(&enters))?;
        Ok(UsbNet {
            over,
            thread: Some(thread),
            root,
        })
    }

    /// Ends it. `Some`: a computer was there and USB was changed, so look whether it comes back.
    pub fn stop(self) -> Option<Back> {
        let gadget = Gadget::new(&self.root);
        let was_in = gadget.is_added() && gadget.seen().is_awake();
        let root = self.root.clone();
        drop(self);
        (was_in && !gadget.is_added()).then(|| Back::new(&root))
    }
}

impl Drop for UsbNet {
    fn drop(&mut self) {
        self.over.store(true, Ordering::Release);
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the thread for the cable's network crashed");
        }
    }
}

/// After the program ended by force, maybe in the middle of the change: USB is as before, and never let go. Not while somebody needs USB, or
/// the goggles: then the adapter stays, with nobody behind it.
pub fn clear(root: &Path) -> io::Result<()> {
    let gadget = Gadget::new(root);
    if !gadget.is_known() {
        // we did nothing to USB since the goggles were switched on, and init may still be at it
        Settings::new(root, &root.join(KEPT)).give_back();
        return Ok(());
    }
    let kept = root.join(KEPT);
    let tries = Tries::new(root, &kept);
    // the program went down, the goggles did not. How often it may come again is counted apart
    tries.survived();
    if gadget.is_bound() {
        if !gadget.is_added() {
            tries.is_out();
            forget(root, &kept);
            return Ok(());
        }
        if let Some(why) = used::why(root, &gadget) {
            eprintln!("the network adapter stays in USB: {why}");
            // it takes it out as soon as USB gets another mode
            if let Some(Err(e)) = away::Watch::default().look(root, &gadget) {
                eprintln!("nobody takes it out at the next change of mode: {e}");
            }
            return Ok(());
        }
    }
    // it waits before it looks. There is not much time here, and whoever ends us in the middle leaves USB let go
    let has_computer = !gadget.is_bound() || gadget.seen().is_awake();
    if let Err(e) = keeper::start(root, &gadget, has_computer) {
        if gadget.is_bound() {
            return Err(e);
        }
        eprintln!("nobody goes on after this: {e}");
    }
    if let Err(e) = tries.begin() {
        eprintln!("taking the network adapter out: {e}");
    }
    let done = gadget.remove(false);
    thread::sleep(CALM);
    tries.survived();
    if !gadget.is_added() {
        tries.is_out();
        forget(root, &kept);
    }
    done
}

/// Whether our adapter is in USB, also with nobody behind it.
pub fn is_in(root: &Path) -> bool {
    Gadget::new(root).is_added()
}

/// The user switched it on: what went wrong before does not count any more.
pub fn allow(root: &Path) -> io::Result<()> {
    Tries::new(root, &root.join(KEPT)).forget()
}

/// The kernel's rules for our networks, and what was changed at DJI's interface.
fn forget(root: &Path, kept: &Path) {
    Settings::new(root, kept).give_back();
    if let Some(mark) = Mark::known(kept) {
        Wall::<plugin_firewall::xfrm::Kernel>::default()
            .forget((0..TURNS).map(|turn| mark.place("", turn)));
    }
}
