//! Our left panel over DJI's picture: Home answers core.display's wish for it, and is otherwise hidden. It has a screen of its
//! own, so nothing of the pages is there while it is.

use home_pages::dji_panel::{self, Asked, Panel, Sees, Then};
use home_pages::home::{Place, Wish};
use home_pages::link::DjiLink;
use home_pages::notes;
use home_pages::repeat::Repeat;
use home_pages::sections;
use home_ui::{tg, Screen};

use crate::App;

/// core.display writes it (EDGE_WISH in edge.h)
const WISH: &str = "/tmp/tinkerglass-panel";
/// And reads this one (EDGE_THEIRS): until then Left is DJI's, too
const DJIS_TURN: &str = "/tmp/tinkerglass-panel-dji";
pub(crate) const DJIS_TURN_MS: i64 = 5000;
const FILE: u64 = 95;
const LINK: u64 = 1023;
const TICK_MS: i32 = 50;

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
    fn dji_says(&self) -> String {
        notes::read(&self.places.root.join("run/radio/dji"), LINK).unwrap_or_default()
    }

    /// DJI's part does what it is asked for now
    pub(crate) fn dji_answers(&self) -> bool {
        self.radio.as_ref().is_some_and(|r| DjiLink::answers(&self.dji_says(), r.boot(), tg::since_power_on()))
    }

    fn dji_link(&self) -> DjiLink {
        let text = self.dji_says();
        self.radio.as_ref().map(|r| DjiLink::parse(&text, r.boot(), Some(tg::since_power_on()))).unwrap_or_default()
    }

    fn with_sees<T>(&mut self, then: impl FnOnce(&Sees) -> T) -> T {
        let sections = self.with_home(sections::of);
        then(&Sees {
            now: self.now,
            link: self.dji_link(),
            answered: self.receive.answered(),
            unsure: self.receive.unsure(),
            lost_for: self.lost_for(),
            low: self.low_battery(),
            sections,
            tint: self.tint(),
        })
    }

    fn open_dji_panel(&mut self) {
        let Some(asked) = wish().filter(|a| a.seq != self.over_dji.last) else { return };
        self.over_dji.last = asked.seq;
        if !self.dji_is_ours() || !asked.is_wanted || self.now >= asked.until {
            return;
        }
        let mut panel = Panel::open(self.bar.recorder.clone(), self.now);
        self.with_sees(|s| panel.tick(s));
        let b = dji_panel::place();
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
        if wish().is_none_or(|a| (a.seq, a.is_wanted) != (o.asked.seq, true)) {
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
                o.repeat = if o.panel.goes_on(key) { Repeat::begin(key, self.now) } else { Repeat::default() };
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

    /// To DJI legacy at any time: its picture is there already, and nothing is started. To the rest only without an aircraft, and where
    /// nobody knows after a question
    pub(crate) fn after_dji_panel(&mut self, wish: Wish) {
        if wish == Wish::DjiLegacy {
            return self.choose_dji(false);
        }
        if let Wish::Section(place, at) = wish {
            // one can have come since the panel looked
            if !self.no_settings() {
                self.settings_over(Place::Out, Some((place, at)));
            }
        } else {
            self.grant(wish);
        }
        self.next.screen = 0;
    }
}
