use std::thread::{sleep, spawn};

use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};

use super::*;
use crate::msp::command::STATUS_EX;
use crate::msp::other_side::reply;

/// The other end, and the line.
fn pair() -> (File, Line) {
    let other = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
    grantpt(&other).unwrap();
    unlockpt(&other).unwrap();
    let path = ptsname(&other, vec![]).unwrap().into_string().unwrap();
    let line = Line::open(Path::new(&path)).unwrap();
    (File::from(other), line)
}

#[test]
fn a_late_answer_is_not_the_next_one() {
    let (mut other, mut line) = pair();
    assert_eq!(line.ask(STATUS_EX, &[]), Err(Fault::Silent));
    let device = spawn(move || {
        // to the question before; and then to the new one
        sleep(QUIET / 2);
        other.write_all(&reply(STATUS_EX, true, &[1])).unwrap();
        sleep(QUIET + QUIET / 3);
        other.write_all(&reply(STATUS_EX, true, &[2])).unwrap();
        sleep(PATIENCE);
        other
    });
    assert_eq!(line.ask(STATUS_EX, &[]), Ok(vec![2]));
    drop(device.join());
}

#[test]
fn one_that_talks_without_a_pause_does_not_hold_it_up() {
    let (mut other, mut line) = pair();
    let device = spawn(move || while other.write_all(&reply(99, true, &[0; 60])).is_ok() {});
    sleep(Duration::from_millis(50));
    let start = Instant::now();
    assert_eq!(line.ask(STATUS_EX, &[]), Err(Fault::Silent));
    assert!(start.elapsed() < 3 * PATIENCE);
    drop(line);
    drop(device);
}
