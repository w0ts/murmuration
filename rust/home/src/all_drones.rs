//! Looking for all drones at once while nothing is connected (mods/listener, not in this source): when to listen, and what of it "My drones" shows.
//! Off as delivered, until it was tried with drones: the setting "find_drones".
//!
//! A receiver tells what kind of signal it hears and where, not whose it is. So it is called a signal, never "on", and nothing is
//! connected by it. A free fpvOS signal is not shown unless such a drone is in the list: other makers' units have the same chip.

use crate::channels::Source;
use crate::fleet::{Craft, Fleet};
use crate::home::{Ground, Place};
use crate::notes::{field, of_boot};
use crate::receive::{Receive, Turn};
use crate::search::{idle, Busy, SETTLED_MS};

pub const SETTING: &str = "find_drones";

/// After a round DJI's radio gets so long to find its own drone
const PAUSE_MS: i64 = 30_000;
/// So many rounds after the last press, then the goggles rest: each one starts the radio anew, and that is heat
const ROUNDS_MOST: u32 = 3;
const FAILS_MOST: u32 = 2;
/// What was heard is not true for longer
const FRESH_MS: i64 = 90_000;
/// A signal belongs to a channel that is this near, MHz. Analog's is measured up to 5 beside (rust/ear)
const NEAR: i32 = 6;
/// Among channels that are almost as near, pilots use Raceband
const RACEBAND: i32 = 3;
const TILES_MOST: usize = 4;
/// The whole of Raceband, and where HDZero's low channels begin
const USUAL: (i32, i32) = (5645, 5945);
const LOW: i32 = 5470;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signal {
    pub source: Source,
    pub mhz: i32,
}

fn signal(text: &str) -> Option<Signal> {
    let mut words = text.split(' ');
    let source = Source::from_id(words.next()?).filter(|s| *s != Source::Dji)?;
    let mhz = words.next()?.strip_prefix("mhz=")?.parse().ok()?;
    Some(Signal { source, mhz })
}

/// run/radio/heard (rust/ear/src/hear.rs). None: of another start of the goggles, of another round, or not whole
pub fn parse(text: &str, boot: &str, run: u32) -> Option<Vec<Signal>> {
    let text = of_boot(text, boot)?;
    let whole = text.lines().last()?.starts_with("end=ok ");
    let ours = field(text, "run")?.parse() == Ok(run);
    (whole && ours).then(|| text.lines().filter_map(|l| signal(l.strip_prefix("heard=")?)).collect())
}

/// What the first page has of it
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// These of the list have a signal on their channel
    pub own: Vec<usize>,
    /// And these are not in the list
    pub tiles: Vec<Craft>,
    pub listening: bool,
}

fn off(craft: &Craft, s: &Signal) -> Option<i32> {
    let mhz = craft.source.mhz(&craft.channel).filter(|_| craft.source == s.source)?;
    Some((mhz - s.mhz).abs()).filter(|off| *off <= NEAR)
}

/// The channel it is most likely on, for one that nobody has in the list
fn unlisted(s: &Signal) -> Option<Craft> {
    let all = || s.source.about().channels.iter().copied().flatten();
    let away = |mhz: i32| (mhz - s.mhz).abs();
    let near = all().min_by_key(|c| away(c.mhz)).filter(|c| away(c.mhz) <= NEAR)?;
    let race = all().filter(|c| c.label.starts_with('R')).min_by_key(|c| away(c.mhz)).filter(|c| away(c.mhz) <= away(near.mhz) + RACEBAND);
    Some(Craft { source: s.source, channel: race.unwrap_or(near).label.into(), ..Craft::default() })
}

impl Found {
    /// `has`: there is a program that receives it
    pub fn of(signals: &[Signal], fleet: &Fleet, has: &dyn Fn(Source) -> bool, listening: bool) -> Self {
        let mut found = Self { listening, ..Self::default() };
        for s in signals.iter().filter(|s| has(s.source)) {
            let offs: Vec<_> = fleet.crafts.iter().map(|c| off(c, s)).collect();
            let least = offs.iter().flatten().min();
            let own: Vec<usize> = (0..offs.len()).filter(|i| least.is_some() && offs[*i].as_ref() == least).collect();
            let tile = if own.is_empty() && s.source != Source::Fpvos { unlisted(s) } else { None };
            let is_new = |c: &Craft| found.tiles.len() < TILES_MOST && !found.tiles.iter().any(|t| t.is_same(c));
            let tile = tile.filter(is_new);
            found.tiles.extend(tile);
            found.own.extend(own);
        }
        found
    }
}

/// How a round ended, by what tg-listen says (not in this source)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Heard(Vec<Signal>),
    /// Something else came first, or it did not begin: no fault
    Nothing,
    Failed,
    /// DJI's radio did not answer afterwards
    NotBack,
}

impl End {
    /// `code`: None when it was killed. `heard`: what the file says of this round
    pub fn of(code: Option<i32>, heard: Option<Vec<Signal>>) -> Self {
        match (code, heard) {
            (Some(0), Some(heard)) => Self::Heard(heard),
            (Some(2 | 5), _) => Self::Nothing,
            (Some(4), _) => Self::NotBack,
            _ => Self::Failed,
        }
    }

    /// The radio was ours and is DJI's again: so its silence for some seconds more means nothing
    pub fn is_back(code: Option<i32>) -> bool {
        matches!(code, Some(0 | 1 | 3 | 5))
    }
}

#[derive(Debug, Default)]
pub struct AllDrones {
    rounds: u32,
    fails: u32,
    not_before: i64,
    signals: Vec<Signal>,
    heard_at: i64,
}

impl AllDrones {
    pub fn signals(&self) -> &[Signal] {
        &self.signals
    }

    /// The user is there
    pub fn pressed(&mut self) {
        self.rounds = 0;
    }

    pub fn is_due(&self, now: i64) -> bool {
        self.rounds < ROUNDS_MOST && self.fails < FAILS_MOST && now >= self.not_before
    }

    pub fn begins(&mut self) {
        self.rounds += 1;
    }

    /// What the user is told
    pub fn ended(&mut self, now: i64, end: End) -> Option<&'static str> {
        self.not_before = now + PAUSE_MS;
        match end {
            End::Heard(signals) => {
                (self.signals, self.heard_at, self.fails) = (signals, now, 0);
                None
            }
            End::Nothing => None,
            End::Failed => {
                self.fails += 1;
                (self.fails == FAILS_MOST).then_some("Drone search failed")
            }
            End::NotBack => {
                self.fails = FAILS_MOST;
                Some("DJI radio not responding. Restart the goggles")
            }
        }
    }

    /// `free`: nothing has the radio, nobody is linked
    pub fn tick(&mut self, now: i64, free: bool) {
        if !free || now - self.heard_at >= FRESH_MS {
            self.signals.clear();
        }
    }
}

/// Nothing stands against a round that runs. tg-listen looks at DJI's link by itself, and more often
pub fn may_go_on(r: &Receive, t: &Turn, busy: Busy) -> bool {
    let away = matches!(t.a.place, Place::Live | Place::Play | Place::PlayAsk | Place::Name | Place::Dji | Place::DjiPair);
    idle(r, t, busy) && !away && r.ground(t) == Ground::Free
}

/// Nor against a new one: DJI's radio itself has said that nobody is linked, and since the power-on nobody was lost
pub fn may_begin(r: &Receive, t: &Turn, busy: Busy) -> bool {
    may_go_on(r, t, busy) && t.a.now >= SETTLED_MS && r.surely_nobody(t) && r.stands(t).losses.unwrap_or(0) == 0
}

/// What was heard is still of use: nothing of ours has the radio, and no DJI aircraft is linked
pub fn is_free(r: &Receive, t: &Turn) -> bool {
    t.is_djis() && r.ground(t) != Ground::Linked
}

/// From and to, in MHz: HDZero's low channels only for who has a drone there
pub fn band(fleet: &Fleet) -> (i32, i32) {
    let low = |c: &Craft| c.source.mhz(&c.channel).is_some_and(|mhz| mhz < USUAL.0);
    (if fleet.crafts.iter().any(low) { LOW } else { USUAL.0 }, USUAL.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet::parse as fleet;

    const ALL: fn(Source) -> bool = |_| true;

    fn at(source: Source, mhz: i32) -> Signal {
        Signal { source, mhz }
    }

    fn said(found: &Found) -> (Vec<usize>, Vec<(Source, &str)>) {
        (found.own.clone(), found.tiles.iter().map(|c| (c.source, &*c.channel)).collect())
    }

    #[test]
    fn what_the_ear_wrote() {
        let text = "boot=b\nrun=71\nheard=analog mhz=5806 db=-61\nheard=open_ofdm mhz=5658 db=-70\nheard=fpvos mhz=5839 db=-50\nend=ok looks=17\n";
        let all = vec![at(Source::Analog, 5806), at(Source::Hdzero, 5658), at(Source::Fpvos, 5839)];
        assert_eq!(parse(text, "b", 71), Some(all));
        assert_eq!((parse(text, "c", 71), parse(text, "b", 72), parse("", "b", 71)), (None, None, None));
        assert_eq!(parse(&text.replace("end=ok", "end=stopped"), "b", 71), None);
        assert_eq!(parse("boot=b\nrun=71\nheard=none mhz=5806 db=1\nheard=x\nend=ok looks=17\n", "b", 71), Some(vec![]));
    }

    #[test]
    fn own_drones_and_others() {
        let f = fleet("craft=analog|R5|quad\ncraft=analog|A4|other\ncraft=fpvos|CH 15|Merlin\ncraft=dji||Avata\n");
        let of = |signals: &[Signal]| Found::of(signals, &f, &ALL, false);
        assert_eq!(said(&of(&[at(Source::Analog, 5808)])), (vec![0], vec![]), "R5 is 5806, A4 5805");
        assert_eq!(said(&of(&[at(Source::Analog, 5803)])), (vec![1], vec![]));
        assert_eq!(said(&of(&[at(Source::Hdzero, 5806)])), (vec![], vec![(Source::Hdzero, "R5")]), "another receiver's signal is not that drone's");
        assert_eq!(said(&of(&[at(Source::Fpvos, 5840)])), (vec![2], vec![]));
        assert_eq!(said(&of(&[at(Source::Fpvos, 5770)])), (vec![], vec![]), "it may be anybody's");
        assert_eq!(said(&of(&[at(Source::Analog, 5660), at(Source::Analog, 5657)])).1, [(Source::Analog, "R1")], "once");
        assert_eq!(Found::of(&[at(Source::Hdzero, 5658)], &f, &|s| s != Source::Hdzero, false), Found::default());
        let many: Vec<_> = [5658, 5695, 5732, 5769, 5843, 5880].map(|mhz| at(Source::Hdzero, mhz)).into();
        assert_eq!(of(&many).tiles.len(), TILES_MOST);
    }

    #[test]
    fn which_channel() {
        let on = |source, mhz| unlisted(&at(source, mhz)).map(|c| c.channel);
        // B5 is 5809 and R5 5806; E1 5705 is far from all of Raceband
        assert_eq!((on(Source::Analog, 5808).as_deref(), on(Source::Analog, 5705).as_deref()), (Some("R5"), Some("E1")));
        assert_eq!((on(Source::Analog, 5809).as_deref(), on(Source::Analog, 5952)), (Some("R5"), None));
        assert_eq!((on(Source::Hdzero, 5621).as_deref(), on(Source::Hdzero, 5630)), (Some("L8"), None));
    }

    #[test]
    fn when_it_rests() {
        let mut a = AllDrones::default();
        let mut now = 100_000;
        for _ in 0..ROUNDS_MOST {
            assert!(a.is_due(now));
            a.begins();
            assert_eq!(a.ended(now, End::Heard(vec![])), None);
            assert!(!a.is_due(now + PAUSE_MS - 1));
            now += PAUSE_MS;
        }
        assert!(!a.is_due(now + 1_000_000), "nobody is there");
        a.pressed();
        assert!(a.is_due(now));
        assert_eq!(
            (a.ended(now, End::of(Some(1), None)), a.ended(now, End::of(Some(5), None)), a.ended(now, End::of(None, None))),
            (None, None, Some("Drone search failed"))
        );
        a.pressed();
        assert!(!a.is_due(now + 1_000_000), "failed twice");
        let mut a = AllDrones::default();
        assert!(a.ended(now, End::of(Some(4), None)).is_some() && !a.is_due(now + 1_000_000));
        assert_eq!(End::of(Some(0), None), End::Failed, "it says that it heard, and there is no word of it");
    }

    #[test]
    fn it_is_forgotten() {
        let heard = || {
            let mut a = AllDrones::default();
            a.ended(1000, End::Heard(vec![at(Source::Analog, 5806)]));
            a
        };
        let left = |now, free| {
            let mut a = heard();
            a.tick(now, free);
            a.signals().len()
        };
        assert_eq!((left(2000, true), left(1000 + FRESH_MS, true), left(2000, false)), (1, 0, 0));
        // a round that was stopped takes nothing away
        let mut a = heard();
        a.ended(5000, End::Nothing);
        assert_eq!(a.signals().len(), 1);
    }

    #[test]
    fn how_far_it_listens() {
        assert_eq!((band(&fleet("craft=open_ofdm|R1|a\n")), band(&fleet("craft=open_ofdm|L4|a\n"))), ((5645, 5945), (5470, 5945)));
    }
}
