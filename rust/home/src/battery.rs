//! How long the battery lasts: the time from one percent to another. The first percent seen has no known start, so it counts
//! from the next one.

const LEAST_MS: i64 = 5 * 60_000;
const LEAST_PERCENT: i32 = 2;

#[derive(Clone, Copy, Debug, Default)]
pub struct Course {
    /// The percent now, and whether it charges
    now: Option<(i32, bool)>,
    /// The percent it counts from, and since when
    from: Option<(i32, i64)>,
    /// The last change
    at: i64,
}

impl Course {
    /// Each look at the battery goes in here, also while no page shows it
    pub fn note(&mut self, percent: i32, charging: bool, now: i64) {
        if percent < 0 {
            return;
        }
        let was = match self.now {
            Some((was, before)) if before == charging => was,
            _ => {
                (self.now, self.from) = (Some((percent, charging)), None);
                return;
            }
        };
        if percent == was {
            return;
        }
        let wrong = if charging { percent < was } else { percent > was };
        (self.now, self.at) = (Some((percent, charging)), now);
        if self.from.is_none() || wrong {
            self.from = Some((percent, now));
        }
    }

    /// Until it is empty, or full while it charges
    pub fn minutes(&self) -> Option<i32> {
        let ((now, charging), (from, since)) = (self.now?, self.from?);
        let (moved, left) = if charging { (now - from, 100 - now) } else { (from - now, now) };
        let took = self.at - since;
        if moved < LEAST_PERCENT || took < LEAST_MS {
            return None;
        }
        i32::try_from(took * i64::from(left) / i64::from(moved) / 60_000).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn course(looks: &[(i32, bool, i64)]) -> Option<i32> {
        let mut c = Course::default();
        for (percent, charging, minute) in looks {
            c.note(*percent, *charging, minute * MIN);
        }
        c.minutes()
    }

    #[test]
    fn empties() {
        let looks = [(80, false, 0), (79, false, 1), (78, false, 3), (-1, false, 4), (76, false, 7), (76, false, 60)];
        assert_eq!((course(&[]), course(&looks[..1]), course(&looks[..3])), (None, None, None));
        assert_eq!((course(&looks[..5]), course(&looks)), (Some(152), Some(152)));
    }

    #[test]
    fn charges() {
        let looks = [(79, false, 0), (76, false, 60), (76, true, 61), (77, true, 62), (87, true, 72), (100, true, 85)];
        assert_eq!((course(&looks[..3]), course(&looks[..5]), course(&looks)), (None, Some(13), Some(0)));
    }

    #[test]
    fn a_jump_the_wrong_way_begins_again() {
        assert_eq!(course(&[(50, false, 0), (49, false, 1), (40, false, 20), (60, false, 30)]), None);
    }
}
