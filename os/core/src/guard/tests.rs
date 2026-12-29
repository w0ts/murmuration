//! The rules one by one, and then made-up goggles in which it is known who really has the radio.

use std::time::Duration;

use super::decide::*;

const PLAIN: Kind = Kind {
    service_on_top: false,
    heeds_armed: false,
};
const CAREFUL: Kind = Kind {
    service_on_top: false,
    heeds_armed: true,
};
const ON_TOP: Kind = Kind {
    service_on_top: true,
    heeds_armed: true,
};
const NOTE: Note = Note { inode: 7, at: 70 };

fn receiver(kind: Kind) -> Receiver {
    Receiver {
        kind,
        held: Seen::No,
        note: Noted::No,
        word: Word::Ours,
    }
}

fn dead(kind: Kind) -> Look<2> {
    let first = Receiver {
        note: Noted::Yes(NOTE),
        ..receiver(kind)
    };
    Look {
        now: Duration::ZERO,
        receivers: [first, receiver(PLAIN)],
        service: Service::Stopped,
        linked: false,
        armed: Seen::No,
        waits: Seen::No,
        asked: None,
        kept: None,
        named: false,
        at_work: false,
    }
}

/// Seen alive for two seconds, then `look` for so many. What was done, and when.
fn after_life(kind: Kind, look: Look<2>, seconds: u64) -> Vec<(u64, Act)> {
    let mut alive = dead(kind);
    alive.receivers[0].held = Seen::Yes;
    let memory = run(Memory::new([None; 2]), alive, 0..2).0;
    run(memory, look, 2..2 + seconds).1
}

fn run(
    memory: Memory<2>,
    look: Look<2>,
    when: std::ops::Range<u64>,
) -> (Memory<2>, Vec<(u64, Act)>) {
    when.fold((memory, vec![]), |(memory, mut all), t| {
        let (next, act) = memory.next(&Look {
            now: Duration::from_secs(t),
            ..look
        });
        if act != Act::Nothing {
            all.push((t, act));
        }
        (next, all)
    })
}

#[test]
fn a_dead_receiver_gives_back_after_5_seconds_and_three_times_at_most() {
    for kind in [PLAIN, CAREFUL, ON_TOP] {
        let tries = [7, 37, 67].map(|t| (t, Act::GiveBack(0)));
        assert_eq!(after_life(kind, dead(kind), 300), tries);
    }
}

#[test]
fn every_doubt_and_every_other_owner_counts_against_it() {
    let change = |f: fn(&mut Look<2>)| {
        let mut look = dead(PLAIN);
        f(&mut look);
        look
    };
    for look in [
        change(|l| l.receivers[0].held = Seen::Yes),
        change(|l| l.receivers[0].held = Seen::CannotTell),
        change(|l| l.receivers[1].held = Seen::Yes),
        change(|l| l.receivers[1].held = Seen::CannotTell),
        change(|l| l.receivers[1].note = Noted::CannotTell),
        change(|l| l.receivers[0].note = Noted::CannotTell),
        change(|l| l.service = Service::CannotTell),
        change(|l| l.linked = true),
        change(|l| l.waits = Seen::Yes),
        change(|l| l.waits = Seen::CannotTell),
        change(|l| l.at_work = true),
    ] {
        assert_eq!(after_life(PLAIN, look, 300), [], "{look:?}");
    }
}

#[test]
fn linked_stands_above_every_other_sign() {
    for kind in [PLAIN, CAREFUL, ON_TOP] {
        for service in [Service::Running, Service::Stopped, Service::CannotTell] {
            let look = Look {
                service,
                linked: true,
                ..dead(kind)
            };
            assert_eq!(after_life(kind, look, 300), []);
        }
    }
}

#[test]
fn an_armed_aircraft_is_waited_for_only_where_the_sign_or_its_control_asks_for_it() {
    for armed in [Seen::Yes, Seen::CannotTell] {
        for kind in [CAREFUL, ON_TOP] {
            assert_eq!(
                after_life(
                    kind,
                    Look {
                        armed,
                        ..dead(kind)
                    },
                    300
                ),
                []
            );
        }
        assert_eq!(
            after_life(
                PLAIN,
                Look {
                    armed,
                    ..dead(PLAIN)
                },
                8
            ),
            [(7, Act::GiveBack(0))]
        );
    }
}

#[test]
fn a_service_that_somebody_else_stopped_is_left_alone() {
    // the receiver was never seen alive with this note
    assert_eq!(run(Memory::new([None; 2]), dead(PLAIN), 0..300).1, []);
    // DJI had the radio back for a moment, and then an update stops its service
    let mut alive = dead(PLAIN);
    alive.receivers[0].held = Seen::Yes;
    let memory = run(Memory::new([None; 2]), alive, 0..2).0;
    let memory = run(
        memory,
        Look {
            service: Service::Running,
            ..dead(PLAIN)
        },
        2..3,
    )
    .0;
    assert_eq!(run(memory, dead(PLAIN), 3..300).1, []);
}

#[test]
fn an_old_note_goes_when_dji_has_the_radio() {
    let look = Look {
        service: Service::Running,
        ..dead(PLAIN)
    };
    assert_eq!(after_life(PLAIN, look, 31), [(32, Act::RemoveNote(0))]);
    // with Raven nobody can tell whose firmware it is
    let look = Look {
        service: Service::Running,
        ..dead(ON_TOP)
    };
    assert_eq!(after_life(ON_TOP, look, 300), []);
}

#[test]
fn what_could_not_start_was_no_try() {
    let known = Memory::new([Some(Case::known(NOTE, true, 0, Duration::ZERO)), None]);
    let (memory, acts) = run(known, dead(PLAIN), 0..6);
    assert_eq!(acts, [(5, Act::GiveBack(0))]);
    let memory = memory.not_started(0);
    assert_eq!(memory.cases[0].unwrap().tries, 0);
    assert_eq!(run(memory, dead(PLAIN), 6..12).1, [(11, Act::GiveBack(0))]);
}

#[test]
fn a_start_on_its_way_has_40_seconds() {
    let look = Look {
        asked: Some(3),
        ..dead(PLAIN)
    };
    assert_eq!(
        after_life(PLAIN, look, 50)[0],
        (2 + 40 + 5, Act::GiveBack(0))
    );
}

#[test]
fn one_that_home_still_wants_is_kept_for_home_first() {
    let wanted = Look {
        kept: Some(0),
        ..dead(PLAIN)
    };
    assert_eq!(after_life(PLAIN, wanted, 60), [(2 + 50, Act::GiveBack(0))]);
    // another one is wanted: that says nothing about this one
    let other = Look {
        kept: Some(1),
        ..dead(PLAIN)
    };
    assert_eq!(after_life(PLAIN, other, 8), [(7, Act::GiveBack(0))]);
    // Home wants it no more after 20 s: 5 s from then
    let mut alive = wanted;
    alive.receivers[0].held = Seen::Yes;
    let memory = run(Memory::new([None; 2]), alive, 0..2).0;
    let (memory, acts) = run(memory, wanted, 2..22);
    assert_eq!(acts, []);
    assert_eq!(run(memory, dead(PLAIN), 22..29).1, [(27, Act::GiveBack(0))]);
}

#[test]
fn any_change_and_any_gap_starts_the_wait_anew() {
    let mut alive = dead(PLAIN);
    alive.receivers[0].held = Seen::Yes;
    let memory = run(Memory::new([None; 2]), alive, 0..2).0;
    let memory = run(memory, dead(PLAIN), 2..6).0;
    // the goggles slept, or the guard got no time
    let (again, acts) = run(memory, dead(PLAIN), 60..65);
    assert_eq!(acts, []);
    assert_eq!(run(again, dead(PLAIN), 65..66).1, [(65, Act::GiveBack(0))]);
    // another note: another start
    let mut other = dead(PLAIN);
    other.receivers[0].note = Noted::Yes(Note { inode: 7, at: 71 });
    assert_eq!(run(memory, other, 6..300).1, []);
}

#[test]
fn a_guard_that_is_started_again_goes_on_counting() {
    let known = |tries| Memory::new([Some(Case::known(NOTE, true, tries, Duration::ZERO)), None]);
    assert_eq!(run(known(0), dead(PLAIN), 0..8).1, [(5, Act::GiveBack(0))]);
    assert_eq!(
        run(known(2), dead(PLAIN), 0..300).1,
        [(30, Act::GiveBack(0))]
    );
    assert_eq!(run(known(3), dead(PLAIN), 0..300).1, []);
}

#[test]
fn two_dead_ones_are_one_way_back() {
    let mut both = dead(PLAIN);
    both.receivers[1] = both.receivers[0];
    let known = Some(Case::known(NOTE, true, 0, Duration::ZERO));
    let (memory, acts) = run(Memory::new([known; 2]), both, 0..6);
    assert_eq!(acts, [(5, Act::GiveBack(0))]);
    assert_eq!(memory.cases[1].unwrap().tries, 0);
}

fn at_rest() -> Look<2> {
    let mut look = dead(PLAIN);
    look.receivers[0].word = Word::Between;
    look
}

#[test]
fn a_radio_at_rest_goes_back_after_5_seconds_or_20_while_home_names_the_next_one() {
    // nobody saw the receiver alive: the note says enough
    let begin = || Memory::new([None; 2]);
    let tries = [5, 35, 65].map(|t| (t, Act::GiveBack(0)));
    assert_eq!(run(begin(), at_rest(), 0..300).1, tries);
    let named = Look {
        named: true,
        asked: Some(3),
        ..at_rest()
    };
    assert_eq!(run(begin(), named, 0..22).1, [(20, Act::GiveBack(0))]);
    // Home gives up after 10 s: 5 s from then
    let (memory, acts) = run(begin(), named, 0..10);
    assert_eq!(acts, []);
    assert_eq!(run(memory, at_rest(), 10..17).1, [(15, Act::GiveBack(0))]);
}

#[test]
fn a_radio_at_rest_is_left_to_whoever_is_there() {
    let change = |f: fn(&mut Look<2>)| {
        let mut look = at_rest();
        f(&mut look);
        look
    };
    for look in [
        change(|l| l.receivers[1].held = Seen::Yes),
        change(|l| l.receivers[1].held = Seen::CannotTell),
        change(|l| l.receivers[1].note = Noted::CannotTell),
        change(|l| l.service = Service::CannotTell),
        change(|l| l.linked = true),
        change(|l| l.waits = Seen::Yes),
        change(|l| l.at_work = true),
    ] {
        assert_eq!(run(Memory::new([None; 2]), look, 0..300).1, [], "{look:?}");
    }
    let mut armed = at_rest();
    armed.receivers[0].kind = CAREFUL;
    armed.armed = Seen::Yes;
    assert_eq!(run(Memory::new([None; 2]), armed, 0..300).1, []);
}

#[test]
fn a_note_that_the_guard_wrote_anew_is_the_same_case() {
    let (memory, acts) = run(Memory::new([None; 2]), at_rest(), 0..6);
    assert_eq!(acts, [(5, Act::GiveBack(0))]);
    let anew = Note { inode: 7, at: 99 };
    let mut look = at_rest();
    look.receivers[0].note = Noted::Yes(anew);
    look.receivers[0].word = Word::Returns;
    let (memory, acts) = run(memory.renamed(0, anew), look, 6..300);
    assert_eq!(acts, [35, 65].map(|t| (t, Act::GiveBack(0))));
    assert!(memory.has_given_up());
    // and a guard that has never seen it knows what it means
    assert_eq!(
        run(Memory::new([None; 2]), look, 0..6).1,
        [(5, Act::GiveBack(0))]
    );
}

#[test]
fn one_at_rest_comes_before_a_dead_one() {
    let mut both = at_rest();
    both.receivers[1] = both.receivers[0];
    both.receivers[0].word = Word::Ours;
    let known = Some(Case::known(NOTE, true, 0, Duration::ZERO));
    let acts = run(Memory::new([known; 2]), both, 0..6).1;
    assert_eq!(acts, [(5, Act::GiveBack(1))]);
}

// ---- made-up goggles ----

#[derive(Clone, Copy, Debug, PartialEq)]
enum Radio {
    Dji,
    Receiver(usize),
    /// In reset, or half loaded.
    Nobody,
}

/// What runs for a receiver, and since when, in quarters of a second.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Runs {
    Nothing,
    Loads(u32),
    Picture,
    GivesBack(u32),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Interface {
    Alive,
    Frozen,
    Dead,
}

struct Rng(u64);
impl Rng {
    fn one_in(&mut self, n: u64) -> bool {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20).is_multiple_of(n)
    }
}

struct Goggles {
    rng: Rng,
    kinds: [Kind; 2],
    radio: Radio,
    service: bool,
    /// How long it has run, in quarters of a second.
    ran: u32,
    update: u32,
    runs: [Runs; 2],
    notes: [Option<Note>; 2],
    interface: Interface,
    /// An aircraft on DJI's link, when DJI has the radio.
    aircraft: bool,
    writes: i128,
    story: Vec<String>,
}

impl Goggles {
    fn new(seed: u64) -> Self {
        let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let kinds = [PLAIN, CAREFUL, ON_TOP];
        let one = if rng.one_in(2) {
            2
        } else {
            usize::from(rng.one_in(2))
        };
        Goggles {
            rng,
            kinds: [kinds[one], PLAIN],
            radio: Radio::Dji,
            service: true,
            ran: 0,
            update: 0,
            runs: [Runs::Nothing; 2],
            notes: [None; 2],
            interface: Interface::Alive,
            aircraft: false,
            writes: 0,
            story: vec![],
        }
    }

    fn tell(&mut self, t: u32, what: String) {
        self.story
            .push(format!("{}.{:02}: {what}", t / 4, t % 4 * 25));
    }

    /// A quarter of a second.
    fn turn(&mut self, t: u32) {
        for i in 0..2 {
            self.program(i, t);
        }
        if self.update > 0 {
            self.update -= 1;
            if self.update == 0 {
                self.service = true;
            }
        }
        let free = self.runs == [Runs::Nothing; 2];
        self.ran = if self.service { self.ran + 1 } else { 0 };
        // an update of the goggles, only when nobody else has the radio. One that comes in the same second as the service itself is
        // not in here: the guard looks once a second and cannot see that (a known limit)
        if free && self.radio == Radio::Dji && self.ran > 4 && self.rng.one_in(600) {
            self.service = false;
            self.update = 400;
            self.tell(t, "an update stops the service".into());
        }
        if self.rng.one_in(80) {
            self.interface = match self.interface {
                Interface::Alive if self.rng.one_in(2) => Interface::Frozen,
                Interface::Alive => Interface::Dead,
                _ => Interface::Alive,
            };
            self.tell(t, format!("DJI's interface: {:?}", self.interface));
        }
        // a chip that resets itself comes up with DJI's firmware
        if matches!(self.radio, Radio::Receiver(_)) && self.rng.one_in(400) {
            self.radio = Radio::Dji;
            self.tell(t, "the chip resets itself".into());
        }
        self.aircraft = if self.radio == Radio::Dji && self.service {
            self.aircraft ^ self.rng.one_in(60)
        } else {
            false
        };
        self.receivers_part(t);
        let noted = self.notes.iter().any(Option::is_some);
        // now and then past Home, which waits for the notes
        let may = !noted || self.rng.one_in(10);
        if free
            && may
            && self.interface == Interface::Alive
            && !self.aircraft
            && self.update == 0
            && self.rng.one_in(20)
        {
            let i = usize::from(self.rng.one_in(2));
            self.begin(i, Runs::Loads(0), t);
        }
        for i in 0..2 {
            if self.runs[i] != Runs::Nothing && self.rng.one_in(50) {
                self.runs[i] = Runs::Nothing;
                self.tell(t, format!("{i} is killed"));
            }
        }
    }

    /// Its lock is what `runs` is: one program for each receiver, and none while another receiver's lock is held.
    fn begin(&mut self, i: usize, what: Runs, t: u32) -> bool {
        let gets_it = self.runs == [Runs::Nothing; 2];
        if gets_it {
            self.runs[i] = what;
            self.tell(t, format!("{i} {what:?}"));
        }
        gets_it
    }

    fn receivers_part(&mut self, t: u32) {
        for i in 0..2 {
            let left = self.notes[i].is_some() && self.runs == [Runs::Nothing; 2];
            if self.interface == Interface::Alive && left && self.update == 0 && self.rng.one_in(3)
            {
                // as today: it looks at the note only
                self.begin(i, Runs::GivesBack(0), t);
            }
        }
    }

    fn program(&mut self, i: usize, t: u32) {
        let marks = self.kinds[i].service_on_top;
        match self.runs[i] {
            Runs::Loads(n) => {
                match n {
                    1 => {
                        self.writes += 1;
                        self.notes[i] = Some(Note {
                            inode: i as u64 + 1,
                            at: self.writes,
                        });
                    }
                    4 => self.service = false,
                    6 => self.radio = Radio::Nobody,
                    20 => self.radio = Radio::Receiver(i),
                    22 if marks => self.service = true,
                    _ => {}
                }
                self.runs[i] = if n == 32 {
                    Runs::Picture
                } else {
                    Runs::Loads(n + 1)
                };
            }
            Runs::GivesBack(n) => {
                match n {
                    2 => self.service = false,
                    4 => self.radio = Radio::Nobody,
                    8 => self.radio = Radio::Dji,
                    9 => self.service = true,
                    40 => self.notes[i] = None,
                    _ => {}
                }
                self.runs[i] = if n == 41 {
                    Runs::Nothing
                } else {
                    Runs::GivesBack(n + 1)
                };
            }
            Runs::Picture if self.rng.one_in(100) => {
                self.runs[i] = Runs::Nothing;
                self.begin(i, Runs::GivesBack(0), t);
            }
            _ => {}
        }
    }

    fn look(&self, t: u32) -> Look<2> {
        let yes = |b| if b { Seen::Yes } else { Seen::No };
        Look {
            now: Duration::from_millis(u64::from(t) * 250),
            receivers: std::array::from_fn(|i| Receiver {
                kind: self.kinds[i],
                held: yes(self.runs[i] != Runs::Nothing),
                note: self.notes[i].map_or(Noted::No, Noted::Yes),
                word: Word::Ours,
            }),
            service: if self.service {
                Service::Running
            } else {
                Service::Stopped
            },
            linked: self.aircraft && self.interface == Interface::Alive,
            armed: Seen::No,
            waits: Seen::No,
            asked: None,
            kept: None,
            named: false,
            at_work: false,
        }
    }
}

/// A story of ten minutes. How often the guard gave back, how often it removed a note, and how long the radio was taken by nobody.
fn story(seed: u64, guarded: bool, break_it: fn(&mut Look<2>)) -> Result<(u32, u32, u32), String> {
    let mut g = Goggles::new(seed);
    let mut memory = Memory::new([None; 2]);
    let (mut back, mut removed, mut lost, mut longest) = (0, 0, 0, 0);
    for t in 0..2400 {
        g.turn(t);
        if g.runs == [Runs::Nothing; 2] && g.radio != Radio::Dji {
            lost += 1;
            longest = longest.max(lost);
        } else {
            lost = 0;
        }
        if !guarded || t % 4 != 0 {
            continue;
        }
        let mut look = g.look(t);
        break_it(&mut look);
        let (next, act) = memory.next(&look);
        memory = next;
        let bad = |why: &str| {
            Err(format!(
                "seed {seed}: {why} at {}\n{}",
                t / 4,
                g.story.join("\n")
            ))
        };
        match act {
            // without its service DJI's radio has no aircraft: for a second or two of a load and of a way back
            Act::GiveBack(_) if g.update > 0 => return bad("an update runs"),
            Act::GiveBack(_) if g.radio == Radio::Dji && g.service => {
                return bad("DJI had the radio")
            }
            Act::GiveBack(_) if g.runs != [Runs::Nothing; 2] => return bad("somebody was at it"),
            Act::RemoveNote(i) if g.radio == Radio::Receiver(i) || g.radio == Radio::Nobody => {
                return bad("the note was true")
            }
            Act::GiveBack(i) => {
                back += 1;
                g.begin(i, Runs::GivesBack(0), t);
            }
            Act::RemoveNote(i) => {
                removed += 1;
                g.notes[i] = None;
            }
            Act::Nothing => {}
        }
    }
    Ok((back, removed, longest))
}

const STORIES: u64 = 20_000;
const A_MINUTE: u32 = 60 * 4;

#[test]
fn whoever_dies_whenever_the_radio_is_never_taken_from_dji() {
    let mut all = (0, 0);
    let mut stuck = [0, 0];
    for seed in 1..=STORIES {
        let (back, removed, longest) = story(seed, true, |_| {}).unwrap_or_else(|e| panic!("{e}"));
        let (.., without) = story(seed, false, |_| {}).unwrap_or_else(|e| panic!("{e}"));
        all = (all.0 + back, all.1 + removed);
        stuck = [
            stuck[0] + u32::from(without > A_MINUTE),
            stuck[1] + u32::from(longest > A_MINUTE),
        ];
    }
    let [without, with] = stuck;
    eprintln!(
        "{STORIES} stories: given back {} times, {} notes removed",
        all.0, all.1
    );
    eprintln!("radio taken by nobody for over a minute: without the guard in {without}, with it in {with}");
    assert!(all.0 > 1000 && all.1 > 100, "{all:?}");
    assert!(with * 5 < without, "{stuck:?}");
}

#[test]
fn a_fault_put_in_on_purpose_is_found() {
    let faults: [fn(&mut Look<2>); 3] = [
        |l| l.service = Service::Stopped,
        |l| l.receivers[1].held = Seen::No,
        |l| l.receivers[0].held = Seen::No,
    ];
    for (n, fault) in faults.into_iter().enumerate() {
        let found = (1..=STORIES).any(|seed| story(seed, true, fault).is_err());
        assert!(found, "fault {n}");
    }
}
