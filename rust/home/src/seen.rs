//! A paired aircraft of the user's was switched on. Who found it writes, whole each time:
//!
//! ```text
//! boot=<boot id> seq=<of the request> source=fpvos
//! seen id=<stable id> channel=<label> mhz=<n> dbm=<n or -> age_ms=<n> state=<free|busy> name=<to the end of the line>
//! end=<ok|nothing|failed|stopped> listened_ms=<n>
//! ```
//!
//! run/radio/seen is the answer to a look. run/radio/seen.dji has the aircraft on DJI's own link, without a request (seq=0);
//! its id is a hash of the serial number. "nothing" means not heard, never not there.

use crate::channels::Source;
use crate::fleet::{Craft, Fleet};
use crate::scan::cut;

const MOST: usize = 4;
const ID: usize = 23;

/// Only what is whole: another start of the goggles, or a look that was cut short, says nothing about now
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub source: Source,
    pub seq: u32,
    pub ids: Vec<String>,
}

fn word<'t>(words: &mut impl Iterator<Item = &'t str>, key: &str) -> Option<&'t str> {
    words.next()?.strip_prefix(key)?.strip_prefix('=').filter(|w| !w.is_empty())
}

pub fn parse(text: &str, boot: &str) -> Option<Seen> {
    let mut words = text.split_ascii_whitespace();
    let (by, seq, source) = (word(&mut words, "boot")?, word(&mut words, "seq")?, word(&mut words, "source")?);
    let (seq, source) = (seq.parse().ok()?, Source::from_id(source)?);
    let end = text.split('\n').find_map(|l| l.strip_prefix("end=")?.split_ascii_whitespace().next())?;
    if by != boot || !matches!(end, "ok" | "nothing") {
        return None;
    }
    let lines = text.split('\n').take_while(|l| !l.starts_with("end="));
    let ids = lines.filter_map(|l| l.strip_prefix("seen id=")?.split_ascii_whitespace().next()).map(|id| cut(id, ID));
    Some(Seen { source, seq, ids: ids.filter(|id| !id.contains('|')).take(MOST).map(Into::into).collect() })
}

impl Seen {
    pub fn has(&self, craft: &Craft) -> bool {
        !craft.id.is_empty() && craft.source == self.source && self.ids.contains(&craft.id)
    }

    /// The only one, from this source
    pub(crate) fn one(&self, source: Source) -> Option<&str> {
        let [id] = &*self.ids else { return None };
        (self.source == source).then_some(id)
    }

    /// An id that no aircraft of the list has yet goes to the only fpvOS aircraft, as the goggles remember one. Otherwise
    /// nobody gets it: whose a DJI id is, only the user can say
    pub fn bind(&self, fleet: &Fleet) -> Option<Fleet> {
        let id = self.one(Source::Fpvos)?;
        let mut of = fleet.crafts.iter().enumerate().filter(|(_, c)| c.source == Source::Fpvos);
        let (Some((i, c)), None) = (of.next(), of.next()) else { return None };
        (c.id != id).then(|| tie(fleet, i, id, true))
    }

    /// A DJI aircraft that none of the list is known to be: which one the user is to be asked about. `now`, the one they are
    /// connected to, comes first. None: nobody, or all have been asked about
    pub fn who(&self, fleet: &Fleet, now: Option<usize>) -> Option<usize> {
        let id = self.one(Source::Dji)?;
        let dji = |c: &Craft| c.source == Source::Dji;
        if fleet.crafts.iter().any(|c| dji(c) && c.id == id) {
            return None;
        }
        let may_be = |i: &usize| fleet.crafts.get(*i).is_some_and(|c| dji(c) && c.id.is_empty() && c.not_id != id);
        now.filter(may_be).or_else(|| (0..fleet.crafts.len()).find(may_be))
    }
}

/// The answer to that
pub fn tie(fleet: &Fleet, i: usize, id: &str, yes: bool) -> Fleet {
    let Some(c) = fleet.crafts.get(i).cloned() else { return fleet.clone() };
    let id = cut(id, ID).to_owned();
    fleet.with(i, if yes { Craft { id, ..c } } else { Craft { not_id: id, ..c } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fleet;

    const HEAD: &str = "boot=b1 seq=7 source=fpvos\n";
    const ONE: &str = "seen id=a1b2 channel=CH 15 mhz=5839 dbm=-60 age_ms=80 state=free name=\n";

    #[test]
    fn only_what_is_whole() {
        let l = parse(&format!("{HEAD}{ONE}end=ok listened_ms=900\n"), "b1").unwrap();
        assert_eq!((l.source, l.seq, l.ids), (Source::Fpvos, 7, vec!["a1b2".into()]));
        assert_eq!(parse(&format!("{HEAD}end=nothing listened_ms=1\n"), "b1").unwrap().ids, [""; 0]);
        for (tail, boot) in [("", "b1"), ("end=failed listened_ms=0\n", "b1"), ("end=ok listened_ms=9\n", "b2")] {
            assert_eq!(parse(&format!("{HEAD}{ONE}{tail}"), boot), None);
        }
        assert_eq!((parse("", ""), parse("nonsense", "b1")), (None, None));
    }

    /// Word for word what dji_seen_say writes: mods/home/test/seen_test.c has the same lines
    #[test]
    fn as_dji_says_it() {
        let id = "0123456789abcdef";
        let text = format!("boot=b1 seq=0 source=none\nseen id={id} channel=- mhz=0 dbm=- age_ms=0 state=busy name=\nend=ok listened_ms=0\n");
        assert_eq!(parse(&text, "b1"), Some(Seen { source: Source::Dji, seq: 0, ids: vec![id.into()] }));
        let nobody = Seen { source: Source::Dji, seq: 0, ids: vec![] };
        assert_eq!(parse("boot=b1 seq=0 source=none\nend=nothing listened_ms=0\n", "b1"), Some(nobody));
    }

    #[test]
    fn who_is_there() {
        let of = |source, ids: &[&str]| Seen { source, seq: 0, ids: ids.iter().map(|s| (*s).into()).collect() };
        let f = of(Source::Fpvos, &["a1"]).bind(&fleet::parse("craft=none||mini\ncraft=fpvos|CH 15|c\n")).unwrap();
        let has = |seen: Seen| [seen.has(&f.crafts[0]), seen.has(&f.crafts[1])];
        assert_eq!((has(of(Source::Fpvos, &["a1"])), has(of(Source::Fpvos, &[])), has(of(Source::Dji, &["a1"]))), ([false, true], [false; 2], [false; 2]));
        assert_eq!(of(Source::Fpvos, &["a1"]).bind(&f), None, "known already");
        let first = tie(&f, 0, "S1", true);
        assert_eq!(of(Source::Dji, &["S2"]).who(&first, Some(0)), None, "a second one does not take the first one's place");
        assert_eq!(of(Source::Dji, &["S2"]).who(&tie(&f, 0, "S1", false), None), Some(0));
        assert_eq!(of(Source::Dji, &["S1", "S2"]).who(&f, None), None, "DJI has one");
    }

    #[test]
    fn whose_it_is() {
        let of = |source, ids: &[&str]| Seen { source, seq: 0, ids: ids.iter().map(|s| (*s).into()).collect() };
        let f = fleet::parse("craft=none||a\ncraft=none||b\ncraft=fpvos|CH 15|c\n");
        assert_eq!(of(Source::Fpvos, &["x"]).bind(&f).unwrap().crafts[2].id, "x");
        assert_eq!((of(Source::Dji, &["x"]).bind(&f), of(Source::Fpvos, &["x", "y"]).bind(&f)), (None, None));
        let dji = of(Source::Dji, &["d"]);
        assert_eq!((dji.who(&f, None), dji.who(&f, Some(1)), dji.who(&f, Some(2)), dji.who(&f, Some(9))), (Some(0), Some(1), Some(0), Some(0)));
        let no = tie(&f, 0, "d", false);
        assert_eq!((dji.who(&no, Some(0)), dji.who(&tie(&f, 1, "d", true), None)), (Some(1), None));
        assert_eq!(tie(&f, 9, "d", true), f);
    }
}
