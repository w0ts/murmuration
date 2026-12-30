//! Our panels over DJI's picture: Home answers core.display's wish for one, and is otherwise hidden. They have a screen of their
//! own, so nothing of the pages is there while they are.

use home_pages::dji_panel::{Asked, Panel, Sees, Then};
use home_pages::dji_set::SWITCHES;
use home_pages::field::Field;
use home_pages::home::{Place, Wish};
use home_pages::link::DjiLink;
use home_pages::notes;
use home_pages::recorder::card_free;
use home_pages::repeat::Repeat;
use home_pages::settings::has_drone;
use home_ui::{tg, Screen};

use crate::App;

/// core.display writes it (EDGE_WISH in edge.h)
const WISH: &str = "/tmp/tinkerglass-panel";
/// And reads this one (EDGE_THEIRS): until then the directions are DJI's
const DJIS_TURN: &str = "/tmp/tinkerglass-panel-dji";
pub(crate) const DJIS_TURN_MS: i64 = 5000;
const FILE: u64 = 95;
const LINK: u64 = 1023;
const TICK_MS: i32 = 50;
/// Home as a part
const HOME: &str = "home";

/// The one that is open
struct Open {
    screen: Screen,
    panel: Panel,
    asked: Asked,
    repeat: Repeat,
    dirty: bool,
}

#[derive(Default)]
pub(crate) struct OverDji {
    open: Option<Open>,
    /// Answered, or too late
    last: u32,
}

fn wish() -> Option<Asked> {
    Asked::parse(&notes::read(&tg::path(WISH), FILE)?)
}

impl OverDji {
    pub(crate) fn is_open(&self) -> bool {
        self.open.is_some()
    }
}

impl App {
    fn dji_link(&self) -> DjiLink {
        let text = notes::read(&self.places.root.join("run/radio/dji"), LINK).unwrap_or_default();
        self.radio.as_ref().map(|r| DjiLink::parse(&text, r.boot(), Some(tg::since_power_on()))).unwrap_or_default()
    }

    fn with_sees<T>(&self, then: impl FnOnce(&Sees) -> T) -> T {
        then(&Sees {
            now: self.now,
            link: self.dji_link(),
            lost_for: self.lost_for(),
            crafts: &self.fleet.crafts,
            battery: self.battery.percent,
            low: self.low_battery(),
            card: card_free(&self.places.card).is_some(),
            cannot_write: self.recordings.slot.cannot_write(),
            on: SWITCHES.map(|key| self.parts.find(HOME).and_then(|p| p.field(key)).is_some_and(Field::is_on)),
            drone: has_drone(&self.parts, &self.core.now),
            tint: self.tint(),
        })
    }

    fn open_dji_panel(&mut self) {
        let Some(asked) = wish().filter(|a| a.seq != self.over_dji.last) else { return };
        self.over_dji.last = asked.seq;
        if !self.dji_is_ours() {
            return;
        }
        self.slot_now();
        let Some(side) = asked.side.filter(|_| self.now < asked.until) else { return };
        // the switches as they are now: nobody may have been in Settings since Home began
        if let Some(own) = self.parts.place(HOME).and_then(|i| self.parts.list.get_mut(i)) {
            own.look_at_settings();
        }
        let mut panel = Panel::open(side, self.bar.recorder.clone(), self.now);
        self.with_sees(|s| panel.tick(s));
        let b = panel.place();
        let Some(screen) = Screen::answer(c"home", (b.x, b.y, b.w, b.h), asked.seq) else { return };
        self.over_dji.open = Some(Open { screen, panel, asked, repeat: Repeat::default(), dirty: true });
    }

    /// Whether a panel is there, or was until now: then this was the round
    pub(crate) fn dji_panel_round(&mut self) -> bool {
        if self.over_dji.open.is_none() && self.screen.is_none() && self.program.is_none() {
            self.open_dji_panel();
        }
        let Some(mut o) = self.over_dji.open.take() else { return false };
        // taken back, or another one is wanted
        if wish().is_none_or(|a| (a.seq, a.side) != (o.asked.seq, o.asked.side)) {
            return true;
        }
        if std::mem::take(&mut o.dirty) {
            self.with_sees(|s| o.panel.draw(o.screen.canvas(), s));
            o.screen.present();
        }
        let pressed = o.screen.key(TICK_MS);
        if pressed.is_some() {
            self.remote.yields();
        }
        self.now = tg::now();
        let key = match pressed {
            Some(key) => {
                self.lets_go[0].pressed(key);
                o.repeat = if self.with_sees(|s| o.panel.goes_on(s, key)) { Repeat::begin(key, self.now) } else { Repeat::default() };
                Some(key)
            }
            None => {
                let held = o.screen.held();
                self.lets_go[0].look(held);
                // a value must not run on where nobody tells that the button was let go
                let told = self.lets_go[0].is_told();
                o.repeat.due(held, self.now).filter(|_| told).inspect(|_| {
                    o.repeat.steps(self.now, false, 1);
                })
            }
        };
        let then = self.with_sees(|s| match key {
            Some(key) => {
                o.dirty = true;
                o.panel.key(s, key)
            }
            None => {
                let (changed, then) = o.panel.tick(s);
                o.dirty = changed;
                then
            }
        });
        if then == Then::Stay {
            self.over_dji.open = Some(o);
            return true;
        }
        self.quit |= o.screen.is_told_to_end();
        self.bar.recorder = o.panel.recorder;
        drop(o.screen);
        match then {
            Then::Stay | Then::Close => {}
            Then::Dji => self.give_dji_the_directions(self.now + DJIS_TURN_MS),
            Then::CloseAnd(wish) => self.after_dji_panel(wish),
        }
        true
    }

    /// Until then
    pub(crate) fn give_dji_the_directions(&self, until: i64) {
        let file = tg::path(DJIS_TURN);
        if let Err(why) = notes::store(&file, &format!("until={until}\n")) {
            tg::log('E', &format!("{}: {why}", file.display()));
        }
    }

    /// To DJI legacy at any time: its picture is there already, and nothing is started. To the rest only without an aircraft
    fn after_dji_panel(&mut self, wish: Wish) {
        if wish == Wish::DjiLegacy {
            return self.choose_dji(false);
        }
        if let Wish::Section(..) = wish {
            self.settings_from(Place::Out);
        }
        self.grant(wish);
        self.next.screen = 0;
    }
}
