//! What of a page is not as it was. A page's calls are only noted first, each with its place and all that decides its pixels. Where the
//! calls are the same as the last time, in the same order, the pixels are, too: only what lies elsewhere is drawn. So the canvas has the
//! same pixels as if all of it was drawn anew.

/// Left, top, right, bottom of a part of the canvas. The right and the bottom are the first ones beside it
pub type Box = [i32; 4];

pub const ALL: Box = [0, 0, crate::WIDTH, crate::HEIGHT];

/// Parts this near to each other are drawn as one, unless that is far more to draw: more than so many quarters of the two alone
const NEAR: i32 = 16;
const MOST: i64 = 5;
/// More parts than this are drawn as one, and pages of more calls than this are not compared
const BOXES: usize = 8;
const CALLS: usize = 1000;

/// One call
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    /// A hash of all that decides its pixels, besides those below it
    pub made: u64,
    /// Where it may change them
    pub area: Box,
    /// Nothing of what was there before is left in all of that
    pub hides: bool,
}

pub fn mix(h: u64, v: u64) -> u64 {
    // turned: two small numbers changed over are not the same
    let h = (h.rotate_left(32) ^ v).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    h ^ h >> 29
}

pub fn mix_all(h: u64, all: &[i32]) -> u64 {
    all.iter().fold(h, |h, v| mix(h, u64::from(v.cast_unsigned())))
}

pub fn mix_bytes(h: u64, bytes: &[u8]) -> u64 {
    let (all, rest) = bytes.as_chunks::<8>();
    let mut last = [0; 8];
    last[..rest.len()].copy_from_slice(rest);
    mix(mix(all.iter().fold(h, |h, b| mix(h, u64::from_le_bytes(*b))), u64::from_le_bytes(last)), bytes.len() as u64)
}

pub fn is_empty(a: Box) -> bool {
    a[2] <= a[0] || a[3] <= a[1]
}

pub fn common(a: Box, b: Box) -> Box {
    [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]
}

fn both(a: Box, b: Box) -> Box {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

fn size(a: Box) -> i64 {
    i64::from(a[2] - a[0]) * i64::from(a[3] - a[1])
}

/// They never lie over each other: what is half transparent would be drawn there twice
fn add(all: &mut Vec<Box>, new: Box) {
    if is_empty(new) {
        return;
    }
    let mut new = new;
    let is_near = |a: Box, b: Box| !is_empty(common([a[0] - NEAR, a[1] - NEAR, a[2] + NEAR, a[3] + NEAR], b));
    let is_one = |a: Box, b: Box| is_near(a, b) && (!is_empty(common(a, b)) || size(both(a, b)) * 4 <= (size(a) + size(b)) * MOST);
    while let Some(at) = all.iter().position(|b| is_one(*b, new) || all.len() >= BOXES) {
        new = both(all.swap_remove(at), new);
    }
    all.push(new);
}

/// The calls that are in both, in the same order: true in `kept`. As many as there are
fn keep(was: &[Part], now: &[Part], kept: &mut [Vec<bool>; 2]) {
    let first = was.iter().zip(now).take_while(|(a, b)| a == b).count();
    let last = was[first..].iter().rev().zip(now[first..].iter().rev()).take_while(|(a, b)| a == b).count();
    let (was_end, now_end) = (was.len() - last, now.len() - last);
    kept[0].iter_mut().enumerate().for_each(|(i, k)| *k = i < first || i >= was_end);
    kept[1].iter_mut().enumerate().for_each(|(i, k)| *k = i < first || i >= now_end);
    let (a, b) = (&was[first..was_end], &now[first..now_end]);
    if a.is_empty() || b.is_empty() {
        return;
    }
    // how many are in both from here on
    let wide = b.len() + 1;
    let mut most = vec![0u16; (a.len() + 1) * wide];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            let next = if a[i] == b[j] { most[(i + 1) * wide + j + 1] + 1 } else { most[(i + 1) * wide + j].max(most[i * wide + j + 1]) };
            most[i * wide + j] = next;
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i] == b[j] {
            (kept[0][first + i], kept[1][first + j]) = (true, true);
            (i, j) = (i + 1, j + 1);
        } else if most[(i + 1) * wide + j] >= most[i * wide + j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Its first call hides all that was there. One that has none is drawn over the last one, and what is half transparent adds up
fn is_whole(page: &[Part]) -> bool {
    page.first().is_some_and(|first| first.hides && page.iter().all(|p| is_empty(p.area) || common(p.area, first.area) == p.area))
}

/// Where the canvas has to be drawn anew. `was`: the page that is on it; empty: nobody knows
pub fn changed(was: &[Part], now: &[Part]) -> Vec<Box> {
    if was.is_empty() || was.len().max(now.len()) > CALLS || !is_whole(now) {
        return vec![ALL];
    }
    let mut all = vec![];
    let mut kept = [vec![false; was.len()], vec![false; now.len()]];
    keep(was, now, &mut kept);
    for (parts, kept) in [was, now].into_iter().zip(&kept) {
        parts.iter().zip(kept).filter(|(_, kept)| !**kept).for_each(|(p, _)| add(&mut all, p.area));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(what: u64, x: i32, y: i32) -> Part {
        Part { made: what, area: [x, y, x + 50, y + 40], hides: false }
    }

    /// On a ground of their own
    fn page(parts: &[Part]) -> Vec<Part> {
        [Part { made: 0, area: ALL, hides: true }].iter().chain(parts).copied().collect()
    }

    #[test]
    fn only_what_is_not_as_it_was() {
        let was = [part(1, 0, 0), part(2, 100, 0), part(3, 200, 0), part(4, 300, 0)];
        assert_eq!(changed(&page(&was), &page(&was)), Vec::<Box>::new());
        let mut now = was;
        now[2] = part(9, 200, 0);
        assert_eq!(changed(&page(&was), &page(&now)), [[200, 0, 250, 40]]);
        // one more before the others, and one that has gone
        let mut all = changed(&page(&was), &page(&[part(7, 0, 500), was[0], was[1], was[3]]));
        all.sort_unstable();
        assert_eq!(all, [[0, 500, 50, 540], [200, 0, 250, 40]]);
        assert_eq!(changed(&page(&[]), &page(&was[..1])), [[0, 0, 50, 40]]);
        assert_eq!(changed(&page(&was[..1]), &page(&[])), [[0, 0, 50, 40]]);
    }

    #[test]
    fn two_numbers_changed_over_are_not_the_same() {
        assert_ne!(mix(2, 1), mix(1, 2));
        // an icon's number and its colour
        assert_ne!(mix(1, 0xff00_0002), mix(2, 0xff00_0001));
        assert_ne!(mix_all(7, &[1, 2]), mix_all(7, &[2, 1]));
    }

    #[test]
    fn all_of_it_when_nobody_knows() {
        let (one, all) = ([part(1, 0, 0)], [ALL]);
        assert_eq!(changed(&[], &page(&one)), all);
        // nothing hides what was there: at all, or below all of it
        assert_eq!(changed(&one, &one), all);
        let small = Part { made: 5, area: [0, 0, 60, 60], hides: true };
        assert_eq!(changed(&[small, one[0]], &[small, one[0]]), Vec::<Box>::new());
        assert_eq!(changed(&[small, part(1, 20, 0)], &[small, part(1, 20, 0)]), all);
        assert_eq!(changed(&page(&one), &[]), all);
    }

    #[test]
    fn another_order_is_another_picture() {
        let (a, b) = (part(1, 0, 0), part(2, 20, 0));
        let all = changed(&page(&[a, b]), &page(&[b, a]));
        assert!(!all.is_empty() && all.iter().all(|c| !is_empty(common(*c, [20, 0, 50, 40]))));
    }

    #[test]
    fn no_place_is_drawn_twice() {
        let mut seed = 5u32;
        let mut next = |most: i32| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as i32 % most
        };
        for _ in 0..200 {
            let (mut all, mut parts) = (vec![], vec![]);
            for _ in 0..30 {
                let (x, y) = (next(1800), next(1000));
                parts.push([x, y, x + next(120), y + next(80)]);
                add(&mut all, parts[parts.len() - 1]);
            }
            assert!(all.len() <= BOXES);
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| is_empty(common(*a, *b))), "{all:?}");
            }
            assert!(parts.iter().filter(|p| !is_empty(**p)).all(|p| all.iter().any(|a| common(*a, *p) == *p)));
        }
    }

    /// The frame of a recording at the right, and the line at the foot of the page just below it: all recordings lie in what holds both
    #[test]
    fn a_long_line_beside_a_tile_is_a_part_of_its_own() {
        let (tile, line) = ([787, 739, 1133, 991], [89, 1006, 791, 1030]);
        for order in [[tile, line], [line, tile]] {
            let mut all = vec![];
            order.into_iter().for_each(|b| add(&mut all, b));
            assert_eq!(all, order);
        }
        // letters of one line, and two tiles side by side, are one
        let mut all = vec![];
        [[100, 0, 120, 30], [124, 2, 140, 30], [150, 0, 170, 28]].into_iter().for_each(|b| add(&mut all, b));
        assert_eq!(all, [[100, 0, 170, 30]]);
    }

    #[test]
    fn far_too_many_are_one() {
        // with the ground: as many as are compared, and one more
        let many: Vec<_> = (0..1000).map(|i| part(i, i as i32 % 1800, 0)).collect();
        assert_eq!(changed(&page(&many[..999]), &page(&many[..998])), [many[998].area]);
        assert_eq!(changed(&page(&many), &page(&many[..999])), [ALL]);
    }
}
