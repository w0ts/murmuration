//! The places that were called: who, where to, how much, how often. No contents. The list has an end.

use std::net::IpAddr;

/// The one that was quiet for the longest time goes when it is full.
pub const MOST: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// Stays the same while the service runs.
    pub id: u32,
    pub program: String,
    pub ours: bool,
    pub pid: u32,
    pub user: u32,
    /// A host's name, else the address.
    pub to: String,
    pub address: IpAddr,
    /// 0: none, or only its name was asked for.
    pub port: u16,
    /// Called from outside.
    pub incoming: bool,
    /// Seconds since 1970, on the goggles' clock.
    pub first: u64,
    pub last: u64,
    pub calls: u64,
    pub blocked: u64,
    pub sent: u64,
    pub received: u64,
}

#[derive(Default)]
pub struct Seen {
    pub places: Vec<Place>,
    next: u32,
    /// Something is new since it was saved.
    pub changed: bool,
}

impl Seen {
    pub fn open(places: Vec<Place>) -> Self {
        let mut seen = Seen::default();
        for place in places.into_iter().take(MOST) {
            seen.next += 1;
            seen.places.push(Place {
                id: seen.next,
                ..place
            });
        }
        seen
    }

    pub fn get(&mut self, id: u32) -> Option<&mut Place> {
        self.changed = true;
        self.places.iter_mut().find(|p| p.id == id)
    }

    /// The place `new` is about, with one call more.
    pub fn call(&mut self, new: Place) -> u32 {
        let same = |p: &Place| {
            (&p.program, &p.to, p.incoming) == (&new.program, &new.to, new.incoming)
                // a name that was only asked for, and then called
                && (p.port == new.port || p.port == 0 || new.port == 0)
        };
        self.changed = true;
        if let Some(old) = self.places.iter_mut().find(|p| same(p)) {
            old.last = new.last;
            // asking for the name and then calling is one call
            old.calls += u64::from((new.port == 0) == (old.port == 0));
            (old.pid, old.user, old.address) = (new.pid, new.user, new.address);
            old.port = old.port.max(new.port);
            return old.id;
        }
        if self.places.len() >= MOST {
            let oldest = (0..self.places.len()).min_by_key(|i| self.places[*i].last);
            oldest.map(|i| self.places.swap_remove(i));
        }
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        self.places.push(Place { id, ..new });
        id
    }

    /// Undoes a [`Seen::call`] that turned out to be about another place.
    pub fn uncall(&mut self, id: u32) {
        if let Some(place) = self.get(id) {
            place.calls = place.calls.saturating_sub(1);
        }
        self.places.retain(|p| p.id != id || p.calls > 0);
    }

    pub fn clear(&mut self) {
        self.places.clear();
        self.changed = true;
    }
}

/// One line for each place, for the file.
pub fn write(places: &[Place]) -> String {
    let line = |p: &Place| {
        let (ours, incoming) = (u8::from(p.ours), u8::from(p.incoming));
        format!(
            "{}\t{ours}\t{}\t{}\t{}\t{}\t{incoming}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            p.program,
            p.user,
            p.to,
            p.address,
            p.port,
            p.first,
            p.last,
            p.calls,
            p.blocked,
            p.sent,
            p.received
        )
    };
    places.iter().map(line).collect()
}

pub fn read(text: &str) -> Vec<Place> {
    text.lines().filter_map(place).take(MOST).collect()
}

fn place(line: &str) -> Option<Place> {
    let words: Vec<&str> = line.split('\t').collect();
    let number = |i: usize| words.get(i)?.parse::<u64>().ok();
    Some(Place {
        id: 0,
        program: words.first()?.to_string(),
        ours: number(1)? == 1,
        pid: 0,
        user: number(2)?.try_into().ok()?,
        to: words.get(3)?.to_string(),
        address: words.get(4)?.parse().ok()?,
        port: number(5)?.try_into().ok()?,
        incoming: number(6)? == 1,
        first: number(7)?,
        last: number(8)?,
        calls: number(9)?,
        blocked: number(10)?,
        sent: number(11)?,
        received: number(12)?,
    })
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn made(program: &str, to: &str, port: u16, last: u64) -> Place {
        Place {
            id: 0,
            program: program.into(),
            ours: false,
            pid: 9,
            user: 0,
            to: to.into(),
            address: "203.0.113.9".parse().unwrap(),
            port,
            incoming: false,
            first: last,
            last,
            calls: 1,
            blocked: 0,
            sent: 0,
            received: 0,
        }
    }

    #[test]
    fn the_same_place_is_one_line_and_the_list_has_an_end() {
        let mut seen = Seen::default();
        let a = seen.call(made("a", "x.com", 0, 1));
        assert_eq!(seen.call(made("a", "x.com", 443, 2)), a);
        assert_eq!(seen.call(made("a", "x.com", 443, 3)), a);
        let p = &seen.places[0];
        assert_eq!((p.first, p.last, p.calls, p.port), (1, 3, 2, 443));
        for i in 0..1000 {
            seen.call(made("b", &format!("{i}.com"), 1, 10 + i));
        }
        assert_eq!(seen.places.len(), MOST);
        assert!(seen.places.iter().any(|p| p.to == "999.com"));
        assert!(!seen.places.iter().any(|p| p.to == "x.com"));
    }

    #[test]
    fn the_file_says_the_same_after_reading() {
        let place = Place {
            pid: 0,
            sent: 77,
            ..made("a", "x.com", 443, 5)
        };
        assert_eq!(read(&write(std::slice::from_ref(&place))), [place]);
        assert!(read("rubbish\n\t\t\t\n\u{0}").is_empty());
    }
}
