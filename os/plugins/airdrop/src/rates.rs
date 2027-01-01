//! What each viewer over the Wi-Fi gets when all together are too much for it. Each of DJI's pictures needs the one before it, and there
//! is one encoder for all: less for one viewer is the beginning of each group, the key picture and some behind it, and then a rest.

/// The pictures from one key picture to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Group {
    pub pictures: usize,
    pub bytes: usize,
    /// Of the key picture.
    pub key: usize,
}

impl Group {
    /// Of `rate` bytes a second: what the key pictures alone are.
    pub fn least(&self, rate: usize) -> usize {
        if self.bytes == 0 {
            return 0;
        }
        (rate as u64 * self.key as u64 / self.bytes as u64) as usize
    }

    /// So many of a group fit when only `may` of `rate` bytes a second go. `None`: all.
    pub fn fits(&self, rate: usize, may: usize) -> Option<usize> {
        let others = self.pictures.saturating_sub(1);
        if may >= rate || others == 0 {
            return None;
        }
        let bytes = (self.bytes as u64 * may as u64 / rate as u64) as usize;
        let one = ((self.bytes - self.key) / others).max(1);
        Some(1 + (bytes.saturating_sub(self.key) / one).min(others))
    }
}

/// `all`: what each would get, and its [`Group::least`], bytes a second. The first ones get all of it, those behind them what is left.
/// `None`: not even the least is there for all.
pub fn split(room: usize, all: &[(usize, usize)]) -> Option<Vec<usize>> {
    let least: usize = all.iter().map(|(_, least)| least).sum();
    let mut left = room.checked_sub(least)?;
    let one = |(whole, least): &(usize, usize)| {
        let more = whole.saturating_sub(*least).min(left);
        left -= more;
        least + more
    };
    Some(all.iter().map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_ones_get_all_and_the_others_what_is_left() {
        // as beside Analog's noise, in kB a second: 13.5 Mbit/s of 24
        let one = (1690, 60);
        assert_eq!(split(3000, &[one]), Some(vec![1690]));
        assert_eq!(split(3000, &[one, one]), Some(vec![1690, 1310]));
        assert_eq!(split(3000, &[one, one, one]), Some(vec![1690, 1250, 60]));
        assert_eq!(split(150, &[one, one, one]), None);
        assert_eq!(split(0, &[]), Some(vec![]));
    }

    #[test]
    fn so_many_pictures_of_a_group_fit() {
        let group = Group {
            pictures: 30,
            bytes: 30_000,
            key: 1000,
        };
        assert_eq!(group.least(30_000), 1000);
        assert_eq!(group.fits(30_000, 30_000), None);
        assert_eq!(group.fits(30_000, 15_000), Some(15));
        assert_eq!(group.fits(30_000, 0), Some(1), "the key picture always");
        // nothing is known yet
        assert_eq!(Group::default().fits(0, 0), None);
        assert_eq!(Group::default().least(5), 0);
    }
}
