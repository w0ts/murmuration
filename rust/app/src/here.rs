//! Where Home is, and what each button would do there, for the walk through its pages from a computer (tools/live/tour). Only
//! while run/home/tell is fresh, in run/home/here. Of a setting neither the value nor what is typed is in it, only its name.

use std::fs;
use std::time::SystemTime;

use home_pages::home::{Home, Place, Wish};
use home_pages::recordings::Wish as OfClip;
use home_pages::{dji_page, first, gallery, grid, list, notes};
use home_ui::{tg, Key};

use crate::picture::row;
use crate::App;

/// Whoever wants to know touches the file again and again
const FRESH_S: u64 = 10;
const LOOK_MS: i64 = 500;
const KEYS: [(Key, &str); 6] = [(Key::Up, "up"), (Key::Down, "down"), (Key::Left, "left"), (Key::Right, "right"), (Key::Ok, "ok"), (Key::Back, "back")];

#[derive(Default)]
pub(crate) struct Here {
    /// How many buttons were pressed, whoever did it, and when the last one was
    keys: u32,
    key_at: i64,
    key_wall_ms: u128,
    next: i64,
    is_wanted: bool,
    said: String,
}

impl Here {
    /// A computer walks through the pages now
    pub(crate) fn is_wanted(&self) -> bool {
        self.is_wanted
    }
}

fn wall_ms() -> u128 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis())
}

/// The first word of how it is written for people who look for faults: without what is in it
fn first_word(text: &str) -> &str {
    text.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or_default()
}

fn name(wish: &Wish) -> String {
    match wish {
        Wish::Go(to, _) | Wish::Enter(to, _) | Wish::Section(to, _) => format!("Go.{to:?}"),
        Wish::Settings => "Go.Status".into(),
        Wish::OpenPart(_) => "Go.Part".into(),
        Wish::OpenLog { .. } => "Go.Logs".into(),
        Wish::Service(_) => "Go.Service".into(),
        Wish::Start(craft) => format!("Start.{}", craft.source.about().id),
        Wish::Card(OfClip::Delete(_)) => "Card.Delete".into(),
        Wish::Card(what) => format!("Card.{}", first_word(&format!("{what:?}"))),
        other => first_word(&format!("{other:?}")).into(),
    }
}

/// One line for one thing
fn plain(text: &str) -> String {
    text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect()
}

impl App {
    /// A button was pressed, whoever did it
    pub(crate) fn here_key(&mut self) {
        self.here.keys = self.here.keys.wrapping_add(1);
        (self.here.key_at, self.here.key_wall_ms) = (self.now, wall_ms());
    }

    /// What this button would do now. None: this page does not say
    fn would(&mut self, key: Key) -> Option<Vec<Wish>> {
        if self.is_covered_page() {
            return None;
        }
        if key == Key::Up && self.top_would_open() {
            return Some(vec![Wish::TopPanel]);
        }
        let sel = self.sel;
        match self.place {
            Place::Home if key == Key::Back && self.receive.receives() => Some(vec![Wish::Go(Place::Live, 0)]),
            Place::Home if self.focus.lifted.is_some() => None,
            Place::Home => {
                let mut focus = self.focus;
                let open = key == Key::Ok;
                Some(self.with_home(|h| if open { Some(first::open(h, focus)) } else { first::key(h, &mut focus, key) }).into_iter().collect())
            }
            Place::Channel => {
                let mut at = usize::try_from(sel).ok();
                Some(self.with_home(|h| grid::key(h, &mut at, key)))
            }
            Place::Dji => Some(self.with_home(|h| dji_page::key(h, &mut row(sel), key))),
            Place::DjiPair => Some(dji_page::key_pair(&mut row(sel), key)),
            Place::Clips => Some(match key {
                Key::Back => vec![Wish::Leave],
                _ if sel == gallery::SETTING => self.with_home(|h| gallery::setting_key(h, key)),
                Key::Ok if !self.recordings.slot_trouble.is_empty() => vec![Wish::LookAtCard],
                Key::Ok => gallery::open(self.recordings.clips.list.len(), row(sel), false).into_iter().collect(),
                _ => vec![],
            }),
            place if Place::list(place as i32).is_some() => {
                let mut nav = self.nav();
                Some(self.with_home(|h| list::key(h, &mut nav, key)))
            }
            _ => None,
        }
    }

    /// title, what is in focus, its number, how many there are, how many are seen at once
    fn focus_lines(&mut self) -> String {
        let (title, label, id, rows, seen) = match self.place {
            Place::Home => {
                let focus = self.focus;
                let (label, n) = self.with_home(|h| first::tells(h, focus));
                (format!("Home, {:?}", focus.line), label, focus.at as i32, n, n)
            }
            Place::Clips => ("Recordings".into(), self.setting_in_focus(), self.sel, self.recordings.clips.list.len(), self.recordings.shown.seen.len()),
            place if Place::list(place as i32).is_some() => {
                let nav = self.nav();
                self.with_home(|h| list::tells(h, &nav))
            }
            place => (format!("{place:?}"), String::new(), self.sel, 0, 0),
        };
        format!("title={}\nlabel={}\nid={id}\nrows={rows}\nseen={seen}\n", plain(&title), plain(&label))
    }

    fn setting_in_focus(&mut self) -> String {
        let label = |h: &Home| gallery::setting(h).label.unwrap_or_default().into_owned();
        if self.sel == gallery::SETTING {
            self.with_home(label)
        } else {
            String::new()
        }
    }

    pub(crate) fn here_text(&mut self) -> String {
        let nav = self.nav();
        let sel = if self.place == Place::Home { self.focus.at as i32 } else { self.sel };
        let runs = if self.is_running() || self.receive.receives() { self.receive.running.source.about().id } else { "" };
        let last = self.fleet.last.as_ref().map_or("", |c| c.source.about().id);
        let mut text = format!(
            "boot={}\npid={}\nbeat={}\nplace={:?}\nat={}\nsel={sel}\nrail={}\ndepth={}\nshown={}\nasks={}\nother={}\n",
            self.radio.as_ref().map_or("", |r| r.boot()),
            std::process::id(),
            self.now / 1000,
            self.place,
            self.at,
            u8::from(self.rail && self.is_section()),
            nav.depth,
            u8::from(self.screen.is_some()),
            u8::from(self.search.is_open()),
            u8::from(self.program.is_some() || self.cover.away || self.cover.over.is_some()),
        );
        text += &format!(
            "keys={}\nkey_at={}\nkey_wall={}\ndoing={}\nruns={runs}\nlast={last}\nhold={}\nbar={}\nplayer={:?}\nplayer_at={}\nnotice={}\n",
            self.here.keys,
            self.here.key_at,
            self.here.key_wall_ms,
            first_word(&format!("{:?}", self.receive.doing)),
            self.fleet.hold,
            match self.top.panel {
                Some(_) => "Top".into(),
                None if self.place == Place::Bar => format!("{:?}", self.bar.kind),
                None => String::new(),
            },
            self.play.player.is,
            self.play.player.at / 1000,
            plain(&self.notice),
        );
        text += &self.focus_lines();
        for (key, word) in KEYS {
            if let Some(wishes) = self.would(key) {
                text += &format!("does_{word}={}\n", wishes.iter().map(name).collect::<Vec<_>>().join(" "));
            }
        }
        text
    }

    /// Every round
    pub(crate) fn here_step(&mut self) {
        let (tell, file) = (self.places.root.join("run/home/tell"), self.places.root.join("run/home/here"));
        if self.now >= self.here.next {
            self.here.next = self.now + LOOK_MS;
            let age = fs::metadata(&tell).and_then(|m| m.modified()).ok().and_then(|at| SystemTime::now().duration_since(at).ok());
            let is_wanted = age.is_some_and(|age| age.as_secs() < FRESH_S);
            if self.here.is_wanted && !is_wanted {
                self.here.said.clear();
                // whoever wanted it may have taken it away
                let _ = fs::remove_file(&file);
            }
            self.here.is_wanted = is_wanted;
        }
        if !self.here.is_wanted {
            return;
        }
        let text = self.here_text();
        if text == self.here.said {
            return;
        }
        if let Err(why) = notes::store(&file, &text) {
            tg::log('W', &format!("run/home/here: {why}"));
            self.here.next = self.now + 10_000;
            self.here.is_wanted = false;
            return;
        }
        self.here.said = text;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use home_pages::home::Typed;

    #[test]
    fn a_name_has_nothing_of_the_user_in_it() {
        let secret = || "Attic".to_string();
        let typing = Wish::Type { title: secret(), text: secret(), key: secret(), most: 9, typed: Typed::Part(0) };
        let set = Wish::Set(3, vec![(secret(), secret())]);
        let ask = Wish::Ask { what: "set", a: secret(), b: secret() };
        assert_eq!([typing, set, ask, Wish::Say(secret())].map(|w| name(&w)), ["Type", "Set", "Ask", "Say"]);
        assert_eq!([Wish::Go(Place::Delete, 0), Wish::OpenPart(2), Wish::Card(OfClip::Play(1))].map(|w| name(&w)), ["Go.Delete", "Go.Part", "Card.Play"]);
        assert_eq!(plain("a\nplace=Home"), "a place=Home");
    }
}
