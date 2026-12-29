//! A flock of starlings, live. A bird knows only its seven nearest neighbours, as starlings do (Ballerini and others, PNAS 2008):
//! it keeps its distance to them, flies as they fly and stays with them. All are drawn to one place, the air they ride on moves in
//! long waves, and a falcon passes now and then. A turn goes through the flock from one to the next; nothing repeats.
//!
//! Made for a slow processor: a bird looks for its neighbours only in every fourth step, a quarter of the flock at a time, and
//! holds on to the same seven until then.

pub type V = [f32; 3];

const NEAR: usize = 7;
const NOBODY: u16 = u16::MAX;
/// A quarter of the flock looks around in a step
const TURNS: usize = 4;
/// Metres: the side of a cell, and how close is too close
const CELL: f32 = 2.0;
const APART: f32 = 1.35;
/// Metres a second, and how hard a bird can turn
const SPEED: f32 = 9.0;
const HARD: f32 = 26.0;
/// So many cells each way, then they begin anew: who is far away in the same cell is told by the distance
const CELLS: [i32; 3] = [32, 16, 16];
const ALL_CELLS: usize = (CELLS[0] * CELLS[1] * CELLS[2]) as usize;
/// How far the falcon frightens
const FEAR: f32 = 15.0;
/// A longer step would throw them about
const LONGEST: f32 = 0.05;
pub const MOST: usize = 6000;

/// How they fly
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Habits {
    /// 1: as starlings do
    pub tight: f32,
    pub falcon: bool,
}

impl Default for Habits {
    fn default() -> Self {
        Self { tight: 1.0, falcon: true }
    }
}

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn square(a: V) -> f32 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}
fn at_most(a: V, limit: f32) -> V {
    let s = square(a);
    if s > limit * limit {
        mul(a, limit / s.sqrt())
    } else {
        a
    }
}

/// A sine that is good enough for wind
pub fn sine(x: f32) -> f32 {
    let turns = x * std::f32::consts::FRAC_1_PI * 0.5;
    let t = turns - (turns + 0.5).floor(); // -0.5 .. 0.5
    let y = 8.0 * t - 16.0 * t * t.abs();
    y * (0.775 + 0.225 * y.abs())
}
fn cosine(x: f32) -> f32 {
    sine(x + std::f32::consts::FRAC_PI_2)
}

/// xorshift
#[derive(Clone, Debug)]
struct Dice(u32);
impl Dice {
    /// -1 .. 1
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
    fn vector(&mut self) -> V {
        [self.next(), self.next(), self.next()]
    }
}

pub struct Flock {
    pub at: Vec<V>,
    pub speed: Vec<V>,
    near: Vec<[u16; NEAR]>,
    /// The birds cell by cell, where each cell begins, and where they are, in that order
    order: Vec<u16>,
    begin: Vec<u16>,
    sorted: Vec<V>,
    push: Vec<V>,
    time: f32,
    turn: usize,
    /// What they see in the next step, and how far the thinking about it has come: `WORK` a bird that looks around, 1 a bird that
    /// decides
    all: All,
    thought: usize,
    dice: Dice,
}

/// Looking around takes about so many times as long as deciding
const WORK: usize = 4;

/// What every bird sees
#[derive(Clone, Copy, Default)]
struct All {
    roost: V,
    falcon: V,
    middle: V,
    /// How far from the middle one is still with the flock
    wide: f32,
}

fn slot(p: V) -> [i32; 3] {
    [(p[0] / CELL).floor() as i32, (p[1] / CELL).floor() as i32, (p[2] / CELL).floor() as i32]
}
fn cell(c: [i32; 3]) -> usize {
    (((c[2] & (CELLS[2] - 1)) * CELLS[1] + (c[1] & (CELLS[1] - 1))) * CELLS[0] + (c[0] & (CELLS[0] - 1))) as usize
}

impl Flock {
    /// In the air already
    pub fn new(birds: usize, seed: u32) -> Self {
        let birds = birds.clamp(1, MOST);
        let mut dice = Dice(seed.wrapping_mul(0x9e37_79b9) | 1);
        for _ in 0..8 {
            let _ = dice.next();
        }
        let wide = (birds as f32).cbrt();
        let mut at = Vec::with_capacity(birds);
        let mut speed = Vec::with_capacity(birds);
        for _ in 0..birds {
            let v = dice.vector();
            at.push([v[0] * wide * 1.5, v[1] * wide * 0.45, v[2] * wide * 0.8]);
            speed.push(add([SPEED, 0.0, 0.0], dice.vector()));
        }
        Self {
            at,
            speed,
            near: vec![[NOBODY; NEAR]; birds],
            order: vec![0; birds],
            begin: vec![0; ALL_CELLS + 1],
            sorted: vec![[0.0; 3]; birds],
            push: vec![[0.0; 3]; birds],
            time: seed as f32 % 97.0,
            turn: 0,
            all: All::default(),
            thought: 0,
            dice,
        }
    }

    /// Some leave, or others join in where one already flies
    pub fn count(&mut self, birds: usize) {
        let (was, birds) = (self.at.len(), birds.clamp(1, MOST));
        for i in was..birds {
            let next_to = add(self.at[i % was], self.dice.vector());
            self.at.push(next_to);
            self.speed.push(self.speed[i % was]);
        }
        self.at.truncate(birds);
        self.speed.truncate(birds);
        self.near = vec![[NOBODY; NEAR]; birds];
        self.order = vec![0; birds];
        self.sorted = vec![[0.0; 3]; birds];
        self.push = vec![[0.0; 3]; birds];
        self.thought = 0;
    }

    /// Cell by cell: counted, then each to its place
    fn sort(&mut self) {
        self.begin.fill(0);
        for p in &self.at {
            self.begin[cell(slot(*p))] += 1;
        }
        let mut sum = 0;
        for b in &mut self.begin {
            sum += *b;
            *b = sum;
        }
        for (i, p) in self.at.iter().enumerate() {
            let b = &mut self.begin[cell(slot(*p))];
            *b -= 1;
            self.order[*b as usize] = i as u16;
            self.sorted[*b as usize] = *p;
        }
    }

    fn look_around(&self, i: usize) -> [u16; NEAR] {
        let p = self.at[i];
        let c = slot(p);
        let (mut far, mut who) = ([CELL * CELL * 2.0; NEAR], [NOBODY; NEAR]);
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let k = cell([c[0] + dx, c[1] + dy, c[2] + dz]);
                    let range = self.begin[k] as usize..self.begin[k + 1] as usize;
                    for (q, j) in self.sorted[range.clone()].iter().zip(&self.order[range]) {
                        let d = square(sub(*q, p));
                        if d < far[NEAR - 1] && *j as usize != i {
                            let mut n = NEAR - 1;
                            while n > 0 && far[n - 1] > d {
                                far[n] = far[n - 1];
                                who[n] = who[n - 1];
                                n -= 1;
                            }
                            (far[n], who[n]) = (d, *j);
                        }
                    }
                }
            }
        }
        who
    }

    /// The place they are drawn to wanders and never takes the same way again
    fn roost(&self) -> V {
        let t = self.time;
        [sine(t * 0.23) * 20.0, sine(t * 0.31) * 6.0, cosine(t * 0.17) * 14.0]
    }

    fn falcon(&self) -> V {
        let t = self.time;
        add(self.roost(), [cosine(t * 0.61) * 24.0, sine(t * 0.83) * 11.0, sine(t * 0.47) * 18.0])
    }

    fn wants(&self, i: usize, h: Habits, all: &All) -> V {
        let (p, v) = (self.at[i], self.speed[i]);
        let (mut away, mut as_they, mut to_them, mut n) = ([0.0; 3], [0.0; 3], [0.0; 3], 0.0f32);
        for j in &self.near[i] {
            let Some(q) = self.at.get(*j as usize) else { break };
            let d = sub(*q, p);
            let far = square(d).max(0.0025);
            if far < APART * APART {
                let r = far.sqrt();
                away = sub(away, mul(d, (APART - r) / (r * APART)));
            }
            as_they = add(as_they, sub(self.speed[*j as usize], v));
            to_them = add(to_them, d);
            n += 1.0;
        }
        let k = 1.0 / n.max(1.0);
        let home = sub(all.roost, p);
        let t = self.time;
        let wave = sine(p[0] * 0.085 + p[2] * 0.05 - t * 0.55) * 8.5 + sine(p[0] * 0.037 - p[2] * 0.09 + t * 0.31) * 6.0;
        // a flock is a sheet: up and down they are held closer than to the sides
        let home = [home[0] * 0.022 * h.tight, (home[1] + wave) * 0.62, home[2] * 0.12 * h.tight];
        // a few that were torn off see the flock, and hurry back
        let to_all = sub(all.middle, p);
        let astray = (square([to_all[0] * 0.55, to_all[1], to_all[2]]).sqrt() / all.wide - 1.0).clamp(0.0, 1.5);
        let home = add(home, mul(to_all, astray * 0.35 * h.tight));
        let mut a = add(mul(away, 17.0 / h.tight.max(0.2)), add(mul(as_they, 3.4 * k), add(mul(to_them, 2.0 * k * h.tight), home)));
        a = add(a, mul(v, (SPEED - square(v).sqrt()) * 0.25));
        if h.falcon {
            let flee = sub(p, all.falcon);
            let far = square(flee);
            if far < FEAR * FEAR {
                let far = far.sqrt().max(0.5);
                a = add(a, mul(flee, 30.0 * (1.0 - far / FEAR) / far));
            }
        }
        at_most(a, HARD)
    }

    /// A part of the next step in advance, up to so much of it, of 1: a step at once would make one picture late. Nobody moves yet
    pub fn think(&mut self, upto: f32, h: Habits) {
        let birds = self.at.len();
        let looking = (self.turn..birds).step_by(TURNS).len() * WORK;
        let upto = ((looking + birds) as f32 * upto.clamp(0.0, 1.0)).ceil() as usize;
        if self.thought == 0 && upto > 0 {
            self.sort();
            let wide = (birds as f32).cbrt() * 1.5 / h.tight.max(0.2).sqrt();
            self.all = All { roost: self.roost(), falcon: self.falcon(), middle: self.middle(), wide };
        }
        while self.thought < upto {
            if self.thought < looking {
                let i = self.turn + self.thought / WORK * TURNS;
                self.near[i] = self.look_around(i);
                self.thought += WORK;
            } else {
                let i = self.thought - looking;
                self.push[i] = self.wants(i, h, &self.all);
                self.thought += 1;
            }
        }
    }

    /// `dt`: seconds of their time
    pub fn step(&mut self, dt: f32, h: Habits) {
        let dt = dt.clamp(0.0, LONGEST);
        self.think(1.0, h);
        self.thought = 0;
        self.turn = (self.turn + 1) % TURNS;
        for ((p, v), a) in self.at.iter_mut().zip(&mut self.speed).zip(&self.push) {
            let shiver = mul(self.dice.vector(), 1.6);
            *v = at_most(add(*v, mul(add(*a, shiver), dt)), SPEED * 1.7);
            *p = add(*p, mul(*v, dt));
        }
        self.time += dt;
    }

    pub fn middle(&self) -> V {
        let sum = self.at.iter().fold([0.0; 3], |a, p| add(a, *p));
        mul(sum, 1.0 / self.at.len() as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flown(birds: usize, steps: usize) -> Flock {
        let mut f = Flock::new(birds, 3);
        (0..steps).for_each(|_| f.step(0.04, Habits::default()));
        f
    }

    /// The nearest one, by looking at all
    fn nearest(f: &Flock, i: usize) -> f32 {
        let all = f.at.iter().enumerate().filter(|(j, _)| *j != i);
        all.map(|(_, q)| square(sub(*q, f.at[i])).sqrt()).fold(f32::INFINITY, f32::min)
    }

    #[test]
    fn finds_the_nearest() {
        let mut f = flown(800, 100);
        f.sort();
        for i in (0..800).step_by(37) {
            let who = f.look_around(i)[0];
            let far = nearest(&f, i);
            if far * far < CELL * CELL {
                assert_eq!(square(sub(f.at[who as usize], f.at[i])).sqrt(), far);
            }
        }
    }

    #[test]
    fn stays_a_flock() {
        let mut f = flown(1500, 1500);
        f.sort();
        let mut near: Vec<f32> = (0..1500).step_by(7).map(|i| nearest(&f, i)).collect();
        near.sort_by(f32::total_cmp);
        let (middle, last) = (near[near.len() / 2], near[near.len() * 98 / 100]);
        assert!((0.7..1.8).contains(&middle), "{middle} m apart");
        assert!(last < 6.0, "somebody is lost: {last} m");
        // with its neighbours, not all alike
        let same: Vec<f32> = (0..1500)
            .step_by(7)
            .filter_map(|i| {
                let j = f.near[i][0] as usize;
                let (v, w) = (f.speed[i], *f.speed.get(j)?);
                Some((v[0] * w[0] + v[1] * w[1] + v[2] * w[2]) / (square(v) * square(w)).sqrt())
            })
            .collect();
        assert!(same.iter().sum::<f32>() / same.len() as f32 > 0.95);
    }

    #[test]
    fn some_leave_and_some_come() {
        let mut f = flown(500, 10);
        for n in [900, 1, 40, MOST + 5, 300] {
            f.count(n);
            f.step(0.04, Habits { tight: 2.0, falcon: false });
            assert_eq!(f.at.len(), n.min(MOST));
            assert!(f.at.iter().flatten().all(|x| x.is_finite()));
        }
    }

    #[test]
    fn a_step_in_parts_is_the_same_one() {
        let (mut whole, mut parts) = (flown(701, 20), flown(701, 20));
        for i in 0..30 {
            whole.step(0.04, Habits::default());
            (0..i % 7).for_each(|k| parts.think(k as f32 / 6.0, Habits::default()));
            parts.step(0.04, Habits::default());
            assert!(whole.at == parts.at && whole.speed == parts.speed && whole.near == parts.near, "{i}");
        }
    }

    #[test]
    fn a_sine() {
        for i in -100..100 {
            let x = i as f32 * 0.17;
            assert!((sine(x) - x.sin()).abs() < 0.002);
        }
    }
}
