//! Who gets a place when all are taken. Without the login nobody keeps anybody out: whoever is not in goes for the next one, whatever it
//! does. Who is in stays, and so do visitors: they are few, and the user has allowed them. The USB cable has places of its own.

use std::cmp::Reverse;

use super::*;

/// Somebody who is not in.
struct Stranger {
    place: usize,
    peer: IpAddr,
    last: Instant,
    /// This device had the right login once.
    is_known: bool,
}

impl Serving {
    /// For a new browser. `None`: it waits.
    pub(super) fn place(&self, over_cable: bool) -> Option<usize> {
        let places = if over_cable {
            PLACES..ALL_PLACES
        } else {
            0..PLACES
        };
        if let Some(free) = places.clone().find(|i| self.clients[*i].is_none()) {
            return Some(free);
        }
        let stranger = |place: usize| {
            let client = self.clients[place].as_ref()?;
            let stays =
                client.comes.is_in() || matches!(client.does, Does::Visit(_) | Does::Watch(_));
            (!stays).then(|| Stranger {
                place,
                peer: client.peer,
                last: client.last,
                is_known: self.door.knows(client.peer),
            })
        };
        first_to_go(&places.filter_map(stranger).collect::<Vec<_>>())
    }
}

/// First who never had the login, of them the device with the most connections, and of its own the oldest: so one device with many
/// does not push out the one of somebody who is about to log in.
fn first_to_go(all: &[Stranger]) -> Option<usize> {
    let of_it = |peer| all.iter().filter(|s| s.peer == peer).count();
    let first = all
        .iter()
        .min_by_key(|s| (s.is_known, Reverse(of_it(s.peer)), s.last));
    first.map(|s| s.place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_with_many_goes_before_one_with_few_and_before_who_is_known() {
        let begun = Instant::now();
        let goes = |all: &[(u8, u64, bool)]| {
            let stranger = |(place, (peer, at, is_known)): (usize, &(u8, u64, bool))| Stranger {
                place,
                peer: Ipv4Addr::new(192, 168, 1, *peer).into(),
                last: begun + Duration::from_secs(*at),
                is_known: *is_known,
            };
            first_to_go(&all.iter().enumerate().map(stranger).collect::<Vec<_>>())
        };
        assert_eq!(goes(&[]), None);
        assert_eq!(
            goes(&[(7, 0, false), (8, 2, false), (8, 1, false)]),
            Some(2)
        );
        assert_eq!(goes(&[(7, 0, true), (7, 1, true), (8, 2, false)]), Some(2));
        assert_eq!(goes(&[(7, 1, false), (8, 0, false)]), Some(1));
        assert_eq!(goes(&[(7, 1, true), (7, 0, true)]), Some(1));
    }
}
