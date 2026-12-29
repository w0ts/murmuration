//! The thread that holds packets, in one of two ways: with the kernel's queue and our chains, or, where the kernel has no
//! queue, with the gate. When it ends, however it ends, everything passes.

use std::cell::Cell;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::chain::Chains;
use crate::gate::{self, Gate, Tools, Way};
use crate::judge::Judge;
use crate::packet;
use crate::queue::Queue;
use crate::tap::Changes;
use crate::{safety, Places};

pub const GO_ON: u8 = 0;
/// An aircraft may be flying: the chains stay, and without a listener they let everything pass. The gate's routes do not
/// pass anything alone, so they always go.
const LEAVE: u8 = 1;
const TAKE_AWAY: u8 = 2;
const PATIENCE: Duration = Duration::from_secs(3);
/// Between two looks whether all is as we made it.
const LOOK: Duration = Duration::from_secs(60);
const LOOK_GATE: Duration = Duration::from_secs(1);
const WAIT: Duration = Duration::from_millis(100);

pub type Shared = Arc<Mutex<Judge>>;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Starting,
    /// Every packet to the outside and from there is held until the judge has decided.
    On,
    /// The goggles have no way to the internet. When there is one, its packets are held.
    NoWay,
    /// There is a way, but its packets are not held now: why.
    NotYet(String),
    /// It never was on, or is not any more: why.
    Off(String),
}

pub struct Filter {
    pub events: Receiver<Event>,
    end: Arc<AtomicU8>,
    thread: Option<JoinHandle<()>>,
}

/// A thread that crashed leaves lists that are still good.
pub fn lock(judge: &Shared) -> MutexGuard<'_, Judge> {
    judge.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Seconds since 1970.
pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

impl Filter {
    pub fn start(places: &Places, judge: Shared) -> io::Result<Self> {
        let (tell, events) = mpsc::channel();
        let end = Arc::new(AtomicU8::new(GO_ON));
        let work = Work {
            root: places.root.clone(),
            proc: places.proc.clone(),
            home: places.home.clone(),
            judge,
            end: end.clone(),
            tell: tell.clone(),
        };
        let thread = thread::Builder::new().spawn(move || {
            let done = work.run();
            let why = done.err().unwrap_or_default();
            // nobody listens any more when the service has ended
            tell.send(Event::Off(why)).unwrap_or_default();
        })?;
        Ok(Filter {
            events,
            end,
            thread: Some(thread),
        })
    }

    /// It begins to end. The next is [`Filter::end`]; what else has to stop can do so meanwhile.
    pub fn stop(&self, is_safe: bool) {
        let how = if is_safe { TAKE_AWAY } else { LEAVE };
        self.end.store(how, Ordering::Relaxed);
    }

    pub fn end(mut self) {
        if self.thread.take().is_some_and(|t| t.join().is_err()) {
            eprintln!("the filter's thread crashed");
        }
    }
}

impl Drop for Filter {
    fn drop(&mut self) {
        self.end.fetch_max(LEAVE, Ordering::Relaxed);
    }
}

/// One that has just ended by force may have the queue for a moment longer: "not permitted".
fn listen(is_over: impl Fn() -> bool) -> io::Result<Queue> {
    let end = Instant::now() + PATIENCE;
    loop {
        match Queue::open() {
            Err(e)
                if e.kind() == io::ErrorKind::PermissionDenied
                    && Instant::now() < end
                    && !is_over() =>
            {
                thread::sleep(WAIT);
            }
            done => return done,
        }
    }
}

struct Work {
    root: PathBuf,
    proc: PathBuf,
    home: PathBuf,
    judge: Shared,
    end: Arc<AtomicU8>,
    tell: Sender<Event>,
}

impl Work {
    fn run(&self) -> Result<(), String> {
        match self.chains() {
            Ok((chains, queue)) => {
                let next = |q: &Queue| self.next(q);
                self.with_queue(&chains, queue, next)
            }
            Err(first) => {
                let tools = Tools::find(&self.root, &self.proc, self.end.clone());
                let done = tools.and_then(|t| self.with_gate(&t));
                done.map_err(|e| format!("{first}; {e}"))
            }
        }
    }

    fn tell(&self, event: Event) -> Result<(), String> {
        self.tell.send(event).map_err(|e| e.to_string())
    }

    fn is_safe(&self) -> Result<(), String> {
        safety::is_safe(&self.home, &self.proc).map_err(String::from)
    }

    fn chains(&self) -> Result<(Chains, Queue), String> {
        let chains = Chains::find(&self.root, &self.proc)?;
        // of an earlier run
        chains.clear_while(|| self.is_safe())?;
        // first the listener, then the rules that need it
        let is_over = || self.end.load(Ordering::Relaxed) != GO_ON;
        let queue = listen(is_over).map_err(|e| format!("the kernel cannot hold packets: {e}"))?;
        self.add(&chains)?;
        Ok((chains, queue))
    }

    fn add(&self, chains: &Chains) -> Result<(), String> {
        let links = lock(&self.judge).inner.links.clone();
        chains.add(&links, || self.is_safe())
    }

    fn next(&self, queue: &Queue) -> io::Result<()> {
        queue.next(|data, incoming| {
            // what is no packet is nothing anybody can use
            packet::parse(data).is_none_or(|p| lock(&self.judge).packet(&p, incoming, now()))
        })
    }

    /// `next`: what the queue holds is judged.
    fn with_queue<Q>(
        &self,
        chains: &Chains,
        queue: Q,
        next: impl Fn(&Q) -> io::Result<()>,
    ) -> Result<(), String> {
        self.tell(Event::On)?;
        let mut looked = Instant::now();
        loop {
            match self.end.load(Ordering::Relaxed) {
                GO_ON => {}
                LEAVE => return Ok(()),
                _ => break,
            }
            if let Err(e) = next(&queue) {
                // without a listener the chains let everything pass; with one that does not listen nothing passes
                drop(queue);
                return self.give_up(chains, format!("the kernel's queue: {e}"));
            }
            if looked.elapsed() >= LOOK {
                looked = Instant::now();
                if !chains.are_there() && self.is_safe().is_ok() {
                    eprintln!("our chains are gone: added again");
                    self.add(chains)?;
                }
            }
        }
        let cleared = chains.clear_while(|| self.is_safe());
        if let Err(e) = &cleared {
            eprintln!("our chains stay and let everything pass: {e}");
        }
        // what the kernel still holds would be lost with the queue
        next(&queue).map_err(|e| e.to_string())?;
        cleared
    }

    /// Nothing is held any more. The chains go as soon as no aircraft can be flying.
    fn give_up(&self, chains: &Chains, why: String) -> Result<(), String> {
        let mut told = None;
        while self.end.load(Ordering::Relaxed) != LEAVE {
            match self.is_safe() {
                Ok(()) => {
                    // an aircraft may be armed in the middle of it: then it is tried again
                    let refused = Cell::new(false);
                    let may = || self.is_safe().inspect_err(|_| refused.set(true));
                    let cleared = chains.clear_while(may);
                    if !refused.get() {
                        return Err(cleared.err().map_or(why.clone(), |c| format!("{why}; {c}")));
                    }
                }
                Err(not) if self.end.load(Ordering::Relaxed) != GO_ON => return Err(not),
                Err(not) if told.as_ref() != Some(&not) => {
                    self.tell(Event::NotYet(format!("{why}. {not}")))?;
                    told = Some(not);
                }
                Err(_) => thread::sleep(WAIT),
            }
        }
        Ok(())
    }

    fn with_gate(&self, tools: &Tools) -> Result<(), String> {
        let changes = Changes::open(LOOK_GATE).map_err(|e| format!("the kernel's routes: {e}"))?;
        let mut told = Event::Starting;
        while self.end.load(Ordering::Relaxed) == GO_ON {
            let (gate, event) = match self.gate(tools) {
                Ok(Some(gate)) => (Some(gate), Event::On),
                Ok(None) => (None, Event::NoWay),
                Err(why) => (None, Event::NotYet(why)),
            };
            if told != event {
                told = event.clone();
                self.tell(event)?;
            }
            match gate {
                Some(gate) => self.guard(gate)?,
                None => changes.wait().map_err(|e| e.to_string())?,
            }
        }
        Ok(())
    }

    fn gate(&self, tools: &Tools) -> Result<Option<Gate>, String> {
        tools.clear()?;
        let Some(way) = Way::find(&self.proc) else {
            return Ok(None);
        };
        self.is_safe()?;
        if gate::has_ipv6(&self.proc) {
            return Err("IPv6 cannot be held".into());
        }
        Gate::open(tools, way).map(Some)
    }

    /// As long as the way is the same.
    fn guard(&self, mut gate: Gate) -> Result<(), String> {
        let mut looked = Instant::now();
        while self.end.load(Ordering::Relaxed) == GO_ON {
            if let Err(e) = gate.next(&self.judge) {
                // the device is gone or down, so there may be another way soon
                eprintln!("{e}");
                return Ok(());
            }
            if looked.elapsed() >= LOOK_GATE {
                looked = Instant::now();
                if !gate.is_whole() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::judge::Choice;
    use crate::nets::Inner;
    use crate::seen::Seen;
    use crate::slow::{folder, on_the_ground, program};
    use crate::who::Processes;
    use std::fs;
    use std::path::Path;

    const SHOWN: &str = "-N tg_filter_out\n-A OUTPUT -j tg_filter_out";

    /// The kernel's queue, as far as the test goes.
    struct Fake(Sender<()>);
    impl Drop for Fake {
        fn drop(&mut self) {
            self.0.send(()).unwrap();
        }
    }

    fn work(dir: &Path) -> (Work, Receiver<Event>) {
        let (tell, events) = mpsc::channel();
        let proc = dir.join("proc");
        let who = Box::new(Processes::new(proc.clone(), vec![]));
        let judge = Judge::new(
            who,
            Inner::now(&proc),
            Choice::default(),
            Seen::open(vec![]),
        );
        let work = Work {
            root: dir.into(),
            proc,
            home: dir.into(),
            judge: Arc::new(Mutex::new(judge)),
            end: Arc::new(AtomicU8::new(GO_ON)),
            tell,
        };
        (work, events)
    }

    fn goggles(name: &str) -> PathBuf {
        let dir = folder(name);
        on_the_ground(&dir);
        let log = dir.join("log");
        let text = format!(
            "case \"$*\" in *-S) echo '{SHOWN}';; *) echo \"$*\" >> '{}';; esac",
            log.display()
        );
        program(&dir, "iptables", &text);
        dir
    }

    /// The queue fails at once. `then`: while the filter's thread runs.
    fn failed(dir: &Path, then: impl FnOnce(&Receiver<Event>, &AtomicU8)) -> Result<(), String> {
        let (work, events) = work(dir);
        let chains = Chains::find(&work.root, &work.proc).unwrap();
        let end = work.end.clone();
        let (gone, is_gone) = mpsc::channel();
        let thread = thread::spawn(move || {
            work.with_queue(&chains, Fake(gone), |_| {
                Err(io::ErrorKind::BrokenPipe.into())
            })
        });
        is_gone
            .recv_timeout(PATIENCE)
            .expect("a queue nobody reads holds every packet");
        assert_eq!(events.recv_timeout(PATIENCE), Ok(Event::On));
        then(&events, &end);
        thread.join().unwrap()
    }

    #[test]
    fn a_queue_that_fails_on_the_ground_takes_the_chains_along() {
        let dir = goggles("queue-ground");
        let why = failed(&dir, |_, _| {}).unwrap_err();
        assert!(why.starts_with("the kernel's queue: "), "{why}");
        let log = fs::read_to_string(dir.join("log")).unwrap();
        assert!(log.contains("-D OUTPUT -j tg_filter_out"), "{log}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_queue_that_fails_in_the_air_leaves_the_chains_until_it_is_safe() {
        let dir = goggles("queue-air");
        let flying = dir.join("run/radio/flying");
        fs::write(&flying, "").unwrap();
        let log = || fs::read_to_string(dir.join("log")).unwrap_or_default();
        let done = failed(&dir, |events, _| {
            let Ok(Event::NotYet(why)) = events.recv_timeout(PATIENCE) else {
                panic!("nobody is told");
            };
            assert!(why.ends_with("Drone armed"), "{why}");
            thread::sleep(3 * WAIT);
            assert_eq!(log(), "", "changed while an aircraft is armed");
            fs::remove_file(&flying).unwrap();
        });
        assert!(done.is_err());
        assert!(log().contains("-D OUTPUT -j tg_filter_out"));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_aircraft_armed_in_the_middle_is_waited_for() {
        let dir = goggles("queue-middle");
        let flying = dir.join("run/radio/flying");
        // the first look at the rules takes as long as the pilot needs to arm
        let text = format!(
            "cd '{}'; case \"$*\" in *-S) [ -e seen ] || : > run/radio/flying; : > seen; echo '{SHOWN}';; *) echo \"$*\" >> log;; esac",
            dir.display()
        );
        program(&dir, "iptables", &text);
        let done = failed(&dir, |events, _| {
            assert!(matches!(
                events.recv_timeout(PATIENCE),
                Ok(Event::NotYet(_))
            ));
            assert!(!dir.join("log").exists());
            fs::remove_file(&flying).unwrap();
        });
        assert!(done.is_err());
        let log = fs::read_to_string(dir.join("log")).unwrap();
        assert!(log.contains("-D OUTPUT -j tg_filter_out"), "{log}");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_stop_after_that_waits_for_nobody() {
        for how in [LEAVE, TAKE_AWAY] {
            let dir = goggles(&format!("queue-stop-{how}"));
            fs::write(dir.join("run/radio/flying"), "").unwrap();
            let mut start = Instant::now();
            let _why = failed(&dir, |events, end| {
                events.recv_timeout(PATIENCE).unwrap();
                start = Instant::now();
                end.store(how, Ordering::Relaxed);
            });
            assert!(start.elapsed() < 5 * WAIT);
            assert!(!dir.join("log").exists());
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
