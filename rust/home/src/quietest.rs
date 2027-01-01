//! Which channel is the quietest, with its neighbours: a picture is wider than the steps between channels, so a strong one beside it counts as well.
//! Only for finding a free channel. For finding a drone the strongest one counts.

/// What was heard on a frequency, dBm: the usual level, and the most of a while when the receiver has listened long enough to say it
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noise {
    pub mhz: i32,
    pub dbm: i32,
    pub most: Option<i32>,
}

/// Two pictures nearer than this disturb each other, MHz
pub const ANALOG: i32 = 20;

/// So much quieter another one has to be, dB: else the mark would jump about, and a difference like that says nothing
const CLEARLY: i32 = 3;

fn worst(heard: &[Noise], mhz: i32, near: i32) -> Option<i32> {
    heard.iter().filter(|n| (n.mhz - mhz).abs() < near).map(|n| n.most.unwrap_or(n.dbm)).max()
}

/// Of `shown`, the frequencies on the page: the one whose greatest level is the lowest, so that Wi-Fi's bursts count. `last`: what this said before.
/// None while one of them has no greatest level yet (the first quick round, or beside a picture), and when none is clearly quieter than most of the others
pub fn quietest(heard: &[Noise], shown: &[i32], near: i32, last: Option<i32>) -> Option<i32> {
    let is_heard = |mhz: i32| heard.iter().any(|n| n.most.is_some() && (n.mhz - mhz).abs() <= 2);
    if !shown.iter().all(|&mhz| is_heard(mhz)) {
        return None;
    }
    let mut all = shown.iter().map(|&mhz| Some((worst(heard, mhz, near)?, mhz))).collect::<Option<Vec<_>>>()?;
    all.sort_by_key(|&(dbm, _)| dbm);
    let &(least, best) = all.first()?;
    let (usual, _) = all[all.len() / 2];
    if usual - least < CLEARLY {
        return None;
    }
    let kept = last.and_then(|last| all.iter().find(|&&(dbm, mhz)| mhz == last && dbm - least < CLEARLY));
    Some(kept.map_or(best, |&(_, mhz)| mhz))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RACE: [i32; 8] = [5658, 5695, 5732, 5769, 5806, 5843, 5880, 5917];

    fn heard(levels: [i32; 8]) -> Vec<Noise> {
        RACE.iter().zip(levels).map(|(&mhz, dbm)| Noise { mhz, dbm, most: Some(dbm) }).collect()
    }

    #[test]
    fn the_quietest_is_far_from_the_loud_ones() {
        let l = heard([-60, -80, -86, -80, -50, -80, -95, -80]);
        assert_eq!(quietest(&l, &RACE, ANALOG, None), Some(5880));
        // a drone on 5865, between the channels of the page
        let more = [l, vec![Noise { mhz: 5865, dbm: -40, most: Some(-40) }]].concat();
        assert_eq!(quietest(&more, &RACE, ANALOG, None), Some(5732));
    }

    #[test]
    fn bursts_count() {
        let mut l = heard([-80, -80, -90, -80, -80, -80, -95, -80]);
        l[6].most = Some(-93);
        assert_eq!(quietest(&l, &RACE, ANALOG, None), Some(5880));
        l[6].most = Some(-82); // the usual level is still the lowest, but Wi-Fi comes and goes
        assert_eq!(quietest(&l, &RACE, ANALOG, None), Some(5732));
    }

    #[test]
    fn it_does_not_jump_about() {
        let l = heard([-80, -80, -93, -80, -80, -80, -95, -80]);
        assert_eq!(quietest(&l, &RACE, ANALOG, Some(5732)), Some(5732));
        assert_eq!(quietest(&l, &RACE, ANALOG, Some(5658)), Some(5880));
        assert_eq!(quietest(&heard([-80, -80, -92, -80, -80, -80, -95, -80]), &RACE, ANALOG, Some(5732)), Some(5880));
    }

    #[test]
    fn it_says_nothing_it_does_not_know() {
        let l = heard([-94, -95, -95, -94, -95, -96, -94, -95]);
        assert_eq!(quietest(&l, &RACE, ANALOG, None), None); // all are free
        let l = heard([-80, -80, -90, -80, -80, -80, -95, -80]);
        assert_eq!(quietest(&l[..7], &RACE, ANALOG, None), None); // the first round is not over
        let mut quick = l.clone();
        quick[3].most = None; // only the quick round, or beside a picture
        assert_eq!(quietest(&quick, &RACE, ANALOG, None), None);
        assert_eq!(quietest(&[], &[], ANALOG, None), None);
    }
}
