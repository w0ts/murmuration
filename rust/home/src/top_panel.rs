//! What Up opens on Home and its pages, from their upper edge: the goggles' own tiles, and there the sharing of their view. Over a
//! receiver's picture the same tiles are behind the recorder's (bar_recorder.rs). Over DJI's, Up is DJI's own.
//!
//! It lies over the page, which stays as it is below.

use home_ui::{Canvas, Font, Key};

use crate::display_tiles;
use crate::dji_set::{DjiSet, NOT_THERE};
use crate::home::Wish;
use crate::kit::{self, area, Area, DIM, TEXT, WARN};
use crate::panel::{self, Focus, Side, Signs, Tile, FOOT, PAD, ROW_H, TILE_H};
use crate::services::{Services, SHARE};
use crate::theme::{over, NIGHT};

/// One tile and the space after it, the same in the recorder's panel
pub const TILE_W: i32 = 232;
const GAP: i32 = 12;
/// Over a page of ours: letters below it would be read as its own
const GROUND: u32 = over(0xf8, NIGHT);
const IDLE_MS: i64 = 15_000;
/// The push that opened it, held on, may repeat itself: the first time after so long, and then again and again
pub const FIRST_AGAIN_MS: i64 = 750;
pub const AGAIN_MS: i64 = 300;

const SHARING: i32 = 1;
/// The setting "Goggles view" of the service
const VIEW: &str = "view";
const OFF: &str = "Off";
/// Everybody in the network may watch: that is only chosen on its own page, never by this tile
const OPEN: &str = "Open";
/// When nobody knows what was used last, or it was "Open"
const USUAL: &str = "With password";

/// How wide a panel with so many tiles is
pub const fn width(tiles: i32) -> i32 {
    tiles * (TILE_W + GAP) - GAP + 2 * PAD
}

/// Who may see the goggles' picture now. `None`: nobody says it
pub fn view(services: &Services) -> Option<&str> {
    let share = services.list.iter().find(|s| s.id == SHARE)?;
    share.fields.iter().find(|f| f.key == VIEW).map(|f| &*f.value)
}

/// What the panel knows
pub struct Sees<'a> {
    pub now: i64,
    pub set: &'a DjiSet,
    /// `None`: not over this page
    pub sharing: Option<Sharing<'a>>,
    pub notice: &'a str,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sharing<'a> {
    pub view: Option<&'a str>,
    /// The last one that was not "Off", if Home has seen one
    pub used: &'a str,
}

impl Sharing<'_> {
    fn tile(self) -> Tile {
        let tile = Tile { id: SHARING, label: "Sharing".into(), ..Tile::default() };
        match self.view {
            None => Tile { value: NOT_THERE.into(), locked: true, ..tile },
            Some(view) => Tile { value: view.into(), color: (view == OFF).then_some(DIM), steps: true, ..tile },
        }
    }

    fn other(self) -> Wish {
        let on = if self.used.is_empty() || self.used == OPEN { USUAL } else { self.used };
        Wish::View(if self.view == Some(OFF) { on } else { OFF }.into())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TopPanel {
    at: usize,
    idle_at: i64,
    /// Until then Up is the push that opened it
    held_until: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Then {
    Stay,
    Close,
    Wish(Wish),
}

fn tiles(s: &Sees) -> Vec<Tile> {
    display_tiles::tiles(s.set).into_iter().chain(s.sharing.map(Sharing::tile)).collect()
}

fn frame(tiles: &[Tile]) -> Area {
    panel::place(Side::Top, width(tiles.len() as i32), ROW_H, FOOT)
}

impl TopPanel {
    pub fn open(now: i64) -> Self {
        Self { at: 0, idle_at: now + IDLE_MS, held_until: now + FIRST_AGAIN_MS }
    }

    /// The mouse in a browser
    pub fn point(&mut self, at: usize) {
        self.at = at;
    }

    fn is_the_same_push(&mut self, key: Key, now: i64) -> bool {
        let is = key == Key::Up && now < self.held_until;
        self.held_until = if is { now + AGAIN_MS } else { 0 };
        is
    }

    pub fn key(&mut self, s: &Sees, key: Key) -> Then {
        if self.is_the_same_push(key, s.now) {
            return Then::Stay;
        }
        self.idle_at = s.now + IDLE_MS;
        let all = tiles(s);
        let t = &all[self.at.min(all.len() - 1)];
        let sharing = s.sharing.filter(|_| t.id == SHARING && t.steps);
        let wish = match key {
            Key::Back | Key::Exit => return Then::Close,
            Key::Left => {
                self.at = self.at.saturating_sub(1);
                None
            }
            Key::Right => {
                self.at = (self.at + 1).min(all.len() - 1);
                None
            }
            Key::Up | Key::Down | Key::Ok if sharing.is_some() => sharing.map(Sharing::other),
            Key::Ok => display_tiles::ok(t),
            Key::Up | Key::Down => display_tiles::step(t, key == Key::Up),
        };
        wish.map_or(Then::Stay, Then::Wish)
    }

    /// Whether this direction goes on by itself while it is held
    pub fn goes_on(&self, s: &Sees, key: Key) -> bool {
        matches!(key, Key::Left | Key::Right) || tiles(s).get(self.at).is_some_and(display_tiles::goes_on)
    }

    pub fn is_over(&self, now: i64) -> bool {
        now >= self.idle_at
    }

    pub fn draw(&self, c: &mut impl Canvas, s: &Sees) {
        let tiles = tiles(s);
        let all = frame(&tiles);
        panel::ground(c, all, false, GROUND);
        for (i, t) in tiles.iter().enumerate() {
            let b = area(all.x + PAD + i as i32 * (TILE_W + GAP), all.y + PAD, TILE_W, TILE_H);
            panel::tile(c, b, t, if i == self.at { Focus::Yes } else { Focus::No }, Font::Strong);
            kit::spot(c, b, 0, i, &t.label);
        }
        let steps = tiles.get(self.at).is_some_and(|t| t.steps);
        let keys = if steps { "Up, Down: change. Back: close" } else { "Left, Right: choose. Back: close" };
        let foot = area(all.x + PAD, all.y + PAD + TILE_H + 5, all.w - 2 * PAD, panel::foot_h(2));
        let color = if s.notice.is_empty() { TEXT } else { WARN };
        panel::foot(c, foot, 2, (s.notice, color), keys, Signs::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::display_tiles::tests::set;
    use crate::field::Field;
    use crate::services::Service;
    use crate::testing::Folder;
    use home_ui::WIDTH;

    fn sees<'a>(set: &'a DjiSet, view: Option<&'a str>, used: &'a str) -> Sees<'a> {
        Sees { now: 10_000, set, sharing: Some(Sharing { view, used }), notice: "" }
    }

    fn ready(name: &str) -> (DjiSet, TopPanel) {
        (set(&Folder::new(name), "brightness=4\nenhanced=1\ndefog=0\n"), TopPanel::open(0))
    }

    #[test]
    fn its_tiles() {
        let (set, _) = ready("top-tiles");
        let labels = |s: &Sees| tiles(s).into_iter().map(|t| t.label).collect::<Vec<_>>();
        assert_eq!(labels(&sees(&set, Some("Off"), "")), ["Brightness", "Enhanced display", "Defog", "Sharing"]);
        // over a receiver's picture, below Settings
        assert_eq!(labels(&Sees { sharing: None, ..sees(&set, None, "") }), ["Brightness", "Enhanced display", "Defog"]);
        for n in [3, 4, 5, 6] {
            assert!(width(n) <= WIDTH - 2 * panel::MARGIN);
        }
    }

    #[test]
    fn sharing_never_opens_by_itself() {
        let (set, _) = ready("top-sharing");
        let press = |view, used, key| {
            let mut p = TopPanel { at: 3, ..TopPanel::open(0) };
            p.key(&sees(&set, view, used), key)
        };
        let to = |view: &str| Then::Wish(Wish::View(view.into()));
        for key in [Key::Up, Key::Down, Key::Ok] {
            assert_eq!(press(Some("Off"), "", key), to("With password"));
            assert_eq!(press(Some("Off"), "Open", key), to("With password"), "also when it was open before");
            assert_eq!((press(Some("Open"), "Open", key), press(Some("With password"), "With password", key)), (to("Off"), to("Off")));
            assert_eq!(press(None, "", key), Then::Stay, "nobody says it");
        }
        let fields = vec![Field { key: "view".into(), value: "Open".into(), ..Field::default() }];
        let services = Services { list: vec![Service { id: SHARE.into(), fields, ..Service::default() }], ..Services::default() };
        assert_eq!((view(&services), view(&Services::default())), (Some("Open"), None));
    }

    #[test]
    fn the_push_that_opened_it_changes_nothing() {
        let (set, mut p) = ready("top-push");
        let at = |now| Sees { now, ..sees(&set, None, "") };
        for now in [500, 700, 900, 1100] {
            assert_eq!(p.key(&at(now), Key::Up), Then::Stay, "{now}");
        }
        assert_eq!(p.key(&at(1500), Key::Up), Then::Wish(Wish::Display(0, true)));
        let mut p = TopPanel::open(0);
        assert_eq!(p.key(&at(100), Key::Down), Then::Wish(Wish::Display(0, false)), "another button is another push");
        assert_eq!(p.key(&at(200), Key::Up), Then::Wish(Wish::Display(0, true)));
    }

    #[test]
    fn along_it_and_out() {
        let (set, mut p) = ready("top-along");
        let s = sees(&set, Some("Off"), "");
        assert_eq!((p.key(&s, Key::Left), p.at), (Then::Stay, 0));
        assert_eq!((p.key(&s, Key::Ok), p.goes_on(&s, Key::Up)), (Then::Stay, true));
        p.key(&s, Key::Right);
        assert_eq!((p.key(&s, Key::Ok), p.goes_on(&s, Key::Up)), (Then::Wish(Wish::Display(1, true)), false));
        (0..9).for_each(|_| _ = p.key(&s, Key::Right));
        assert_eq!((p.at, p.key(&s, Key::Back)), (3, Then::Close));
        assert_eq!((p.is_over(10_000 + IDLE_MS - 1), p.is_over(10_000 + IDLE_MS)), (false, true));
    }
}
